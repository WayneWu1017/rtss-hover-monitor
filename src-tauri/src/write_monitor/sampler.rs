//! Windows process sampling: enumerates every process with
//! `CreateToolhelp32Snapshot`, keeps one handle per PID to read the image
//! path, creation time and IO counters, and closes handles for processes
//! that disappeared. No admin rights required.

use std::collections::HashMap;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{
    GetProcessIoCounters, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::write_monitor::accounting::ProcSample;

/// FILETIME ticks between 1601-01-01 (Windows epoch) and 1970-01-01 (Unix epoch).
const FILETIME_TO_UNIX_EPOCH: u64 = 116_444_736_000_000_000;

/// One map entry per PID. `handle` is `None` when the process could not be
/// opened; such a PID is not retried while the same exe_name and parent_pid
/// keep showing up.
struct Held {
    handle: Option<HANDLE>,
    /// Full file name with extension, e.g. `Cursor.exe`.
    exe_name: String,
    parent_pid: u32,
    path: Option<String>,
    created_ms: Option<u64>,
    /// Last successfully read `WriteTransferCount`.
    last_write: Option<u64>,
}

/// Reads process write counters on Windows. Create the sampler inside the
/// thread that samples (handles are not `Send`).
pub struct Sampler {
    held: HashMap<u32, Held>,
}

impl Sampler {
    pub fn new() -> Self {
        Self {
            held: HashMap::new(),
        }
    }

    /// One snapshot of every running process (PID 0 skipped). Processes that
    /// vanished since the last call are still emitted once, using the handle
    /// kept from before. Fields that could not be read are `None`.
    pub fn sample(&mut self) -> Vec<ProcSample> {
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = unsafe { Process32FirstW(snap, &mut entry) } != 0;
        let mut out: Vec<ProcSample> = Vec::new();
        let mut seen: Vec<u32> = Vec::new();
        while ok {
            let pid = entry.th32ProcessID;
            if pid != 0 {
                seen.push(pid);
                out.extend(self.sample_one(pid, &mut entry));
            }
            ok = unsafe { Process32NextW(snap, &mut entry) } != 0;
        }
        unsafe { CloseHandle(snap) };

        // PIDs that vanished: final read through the held handle, emit once,
        // close. Without a handle the entry is just dropped.
        let gone: Vec<u32> = self.held.keys().copied().filter(|pid| !seen.contains(pid)).collect();
        for pid in gone {
            let h = self.held.remove(&pid).unwrap();
            if let Some(handle) = h.handle {
                let write_bytes = read_write_bytes(handle).or(h.last_write);
                out.push(ProcSample {
                    pid,
                    parent_pid: h.parent_pid,
                    exe_name: h.exe_name,
                    path: h.path,
                    created_ms: h.created_ms,
                    write_bytes,
                });
                unsafe { CloseHandle(handle) };
            }
        }
        out
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        for h in self.held.values() {
            if let Some(handle) = h.handle {
                unsafe { CloseHandle(handle) };
            }
        }
    }
}

impl Sampler {
    /// Samples one snapshot entry. A PID that now shows a different exe_name
    /// or parent_pid is a reused PID: the old entry gets its final read and
    /// its handle closed, and the old sample is emitted before the new one.
    fn sample_one(&mut self, pid: u32, entry: &PROCESSENTRY32W) -> Vec<ProcSample> {
        let exe_name = wide_to_string(&entry.szExeFile);
        let parent_pid = entry.th32ParentProcessID;
        if let Some(h) = self.held.get(&pid) {
            if h.exe_name == exe_name && h.parent_pid == parent_pid {
                let mut h = self.held.remove(&pid).unwrap();
                let sample = self.read_sample(pid, &mut h);
                self.held.insert(pid, h);
                return vec![sample];
            }
        }
        // New process, or a reused PID: finish the old entry first.
        let old_sample = self.held.remove(&pid).and_then(|old| {
            let handle = old.handle?;
            let write_bytes = read_write_bytes(handle).or(old.last_write);
            unsafe { CloseHandle(handle) };
            Some(ProcSample {
                pid,
                parent_pid: old.parent_pid,
                exe_name: old.exe_name,
                path: old.path,
                created_ms: old.created_ms,
                write_bytes,
            })
        });
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        let handle = if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(handle)
        };
        let mut h = Held {
            handle,
            exe_name,
            parent_pid,
            path: None,
            created_ms: None,
            last_write: None,
        };
        if let Some(handle) = h.handle {
            h.path = read_image_path(handle);
            h.created_ms = read_created_ms(handle);
            h.last_write = read_write_bytes(handle);
        }
        let sample = self.read_sample(pid, &mut h);
        self.held.insert(pid, h);
        let mut out = Vec::with_capacity(2);
        out.extend(old_sample);
        out.push(sample);
        out
    }

    /// Refreshes the write counter through the held handle and returns the sample.
    fn read_sample(&mut self, pid: u32, h: &mut Held) -> ProcSample {
        if let Some(handle) = h.handle {
            if let Some(w) = read_write_bytes(handle) {
                h.last_write = Some(w);
            }
        }
        ProcSample {
            pid,
            parent_pid: h.parent_pid,
            exe_name: h.exe_name.clone(),
            path: h.path.clone(),
            created_ms: h.created_ms,
            write_bytes: h.last_write,
        }
    }
}

fn wide_to_string(wide: &[u16]) -> String {
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

fn read_image_path(handle: HANDLE) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) } != 0;
    if ok && len > 0 {
        let s = wide_to_string(&buf[..len as usize]);
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

fn read_created_ms(handle: HANDLE) -> Option<u64> {
    let mut creation = unsafe { std::mem::zeroed::<FILETIME>() };
    let mut exit = unsafe { std::mem::zeroed::<FILETIME>() };
    let mut kernel = unsafe { std::mem::zeroed::<FILETIME>() };
    let mut user = unsafe { std::mem::zeroed::<FILETIME>() };
    let ok = unsafe {
        GetProcessTimes(
            handle,
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    } != 0;
    if ok {
        let ft = ((creation.dwHighDateTime as u64) << 32) | creation.dwLowDateTime as u64;
        if ft != 0 {
            return Some(ft.saturating_sub(FILETIME_TO_UNIX_EPOCH) / 10_000);
        }
    }
    None
}

fn read_write_bytes(handle: HANDLE) -> Option<u64> {
    let mut counters = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetProcessIoCounters(handle, &mut counters) } != 0;
    if ok {
        return Some(counters.WriteTransferCount);
    }
    None
}

/// Unix time in milliseconds.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Local date as "YYYY-MM-DD", from `GetLocalTime`.
pub fn local_date() -> String {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

#[cfg(test)]
mod tests {
    use super::Sampler;

    #[test]
    fn sees_own_writes() {
        let mut s = Sampler::new();
        let me = std::process::id();
        let read = |s: &mut Sampler| s.sample().into_iter().find(|p| p.pid == me).unwrap().write_bytes.unwrap();
        let before = read(&mut s);
        let file = std::env::temp_dir().join(format!("hm-sampler-{me}.bin"));
        std::fs::write(&file, vec![1u8; 8 << 20]).unwrap();
        let after = read(&mut s);
        let _ = std::fs::remove_file(&file);
        assert!(after - before >= 8 << 20);
    }

    #[test]
    fn names_are_full_file_names_so_default_rules_can_match() {
        let samples = Sampler::new().sample();
        let me = samples.iter().find(|p| p.pid == std::process::id()).unwrap();
        assert!(me.exe_name.to_ascii_lowercase().ends_with(".exe"), "{}", me.exe_name);
        assert!(me.path.as_deref().unwrap().ends_with(&me.exe_name));
    }

    #[test]
    fn processes_that_cannot_be_opened_still_have_a_name() {
        let samples = Sampler::new().sample();
        assert!(samples.iter().all(|p| !p.exe_name.is_empty()));
    }

    #[test]
    fn a_child_reports_its_parent() {
        let mut child = std::process::Command::new("cmd").args(["/c", "ping -n 2 127.0.0.1 >nul"]).spawn().unwrap();
        let samples = Sampler::new().sample();
        let found = samples.iter().find(|p| p.pid == child.id()).unwrap();
        assert_eq!(found.parent_pid, std::process::id());
        child.wait().unwrap();
    }

    #[test]
    fn an_exited_process_is_read_one_last_time() {
        let mut s = Sampler::new();
        let mut child = std::process::Command::new("cmd").args(["/c", "ping -n 3 127.0.0.1 >nul"]).spawn().unwrap();
        let pid = child.id();
        assert!(s.sample().iter().any(|p| p.pid == pid));
        child.wait().unwrap();
        assert!(s.sample().iter().any(|p| p.pid == pid && p.write_bytes.is_some()));
        assert!(!s.sample().iter().any(|p| p.pid == pid));
    }
}