use std::ffi::CString;
use std::path::PathBuf;
use std::time::Instant;

use windows_sys::Win32::Foundation::{CloseHandle, FreeLibrary, HANDLE, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use super::types::TelemetrySnapshot;

type FnPawnioOpen = unsafe extern "system" fn(*mut HANDLE) -> i32;
type FnPawnioLoad = unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32;
type FnPawnioExecute =
    unsafe extern "system" fn(HANDLE, *const i8, *const u64, usize, *mut u64, usize, *mut usize) -> i32;
type FnPawnioClose = unsafe extern "system" fn(HANDLE) -> i32;

const AMD_SMN_THM_TCTL: u64 = 0x59800;
const AMD_MSR_RAPL_UNIT: u64 = 0xC001_0299;
const AMD_MSR_PKG_ENERGY: u64 = 0xC001_029B;
const AMD_MSR_PSTATE_0: u64 = 0xC001_0293;

/// Tier-1 AMD Ryzen telemetry reader via PawnIO (PawnIOLib.dll + AMDFamily17.bin).
pub struct PawnIoReader {
    dll: HMODULE,
    handle: HANDLE,
    exec_fn: FnPawnioExecute,
    close_fn: FnPawnioClose,
    energy_unit: Option<f64>,
    prev_energy: Option<(u32, Instant)>,
    last_power_w: Option<f64>,
    is_zen5: bool,
    unavailable: bool,
}

unsafe impl Send for PawnIoReader {}

impl PawnIoReader {
    pub fn new() -> Self {
        Self {
            dll: std::ptr::null_mut(),
            handle: std::ptr::null_mut(),
            exec_fn: dummy_exec,
            close_fn: dummy_close,
            energy_unit: None,
            prev_energy: None,
            last_power_w: None,
            is_zen5: detect_amd_zen5(),
            unavailable: false,
        }
    }

    /// Reads CPU temperature, package power, and boost clock if PawnIO + AMDFamily17.bin are active.
    pub fn fill(&mut self, snap: &mut TelemetrySnapshot) -> bool {
        if self.unavailable {
            return false;
        }
        if self.handle.is_null() && !self.try_init() {
            self.unavailable = true;
            return false;
        }

        let mut got_any = false;

        if let Some(raw_smn) = self.read_smn(AMD_SMN_THM_TCTL) {
            let val = raw_smn as u32;
            let mut temp = ((val >> 21) & 0x7FF) as f64 / 8.0;
            if (val & 0x80000) != 0 {
                temp -= 49.0;
            }
            if temp > 0.0 && temp < 130.0 {
                snap.cpu_temp_c = Some(temp);
                got_any = true;
            }
        }

        if let Some(unit) = self.energy_unit {
            if let Some(raw_energy) = self.read_msr(AMD_MSR_PKG_ENERGY) {
                let raw32 = (raw_energy & 0xFFFF_FFFF) as u32;
                let now = Instant::now();
                if let Some((prev_raw, prev_time)) = self.prev_energy {
                    let dt = now.duration_since(prev_time).as_secs_f64();
                    if dt > 0.1 {
                        let delta = raw32.wrapping_sub(prev_raw) as f64;
                        let watts = unit * delta / dt;
                        if (0.0..=500.0).contains(&watts) {
                            self.last_power_w = Some(watts);
                        }
                        self.prev_energy = Some((raw32, now));
                    }
                } else {
                    self.prev_energy = Some((raw32, now));
                }
                if let Some(w) = self.last_power_w {
                    snap.cpu_power_w = Some(w);
                    got_any = true;
                }
            }
        }

        if let Some(pstate) = self.read_msr(AMD_MSR_PSTATE_0) {
            let low = (pstate & 0xFFFF_FFFF) as u32;
            let mhz = if self.is_zen5 {
                5.0 * (low & 0xFFF) as f64
            } else {
                let did = (low >> 8) & 0x3F;
                if did > 0 {
                    200.0 * (low & 0xFF) as f64 / did as f64
                } else {
                    0.0
                }
            };
            if mhz > 100.0 && mhz < 10_000.0 {
                snap.cpu_clock_mhz = Some(mhz);
            }
        }

        got_any
    }

    fn try_init(&mut self) -> bool {
        let Some(dll_path) = find_pawnio_dll() else {
            return false;
        };
        let Some(blob) = find_amd_module_blob() else {
            return false;
        };

        let wide: Vec<u16> = dll_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let dll = unsafe { LoadLibraryW(wide.as_ptr()) };
        if dll.is_null() {
            return false;
        }

        unsafe {
            let open_ptr = GetProcAddress(dll, b"pawnio_open\0".as_ptr());
            let load_ptr = GetProcAddress(dll, b"pawnio_load\0".as_ptr());
            let exec_ptr = GetProcAddress(dll, b"pawnio_execute\0".as_ptr());
            let close_ptr = GetProcAddress(dll, b"pawnio_close\0".as_ptr());

            let (Some(o), Some(l), Some(e), Some(c)) = (open_ptr, load_ptr, exec_ptr, close_ptr)
            else {
                FreeLibrary(dll);
                return false;
            };

            let open_fn: FnPawnioOpen = std::mem::transmute(o);
            let load_fn: FnPawnioLoad = std::mem::transmute(l);
            let exec_fn: FnPawnioExecute = std::mem::transmute(e);
            let close_fn: FnPawnioClose = std::mem::transmute(c);

            let mut handle: HANDLE = std::ptr::null_mut();
            if open_fn(&mut handle) < 0 || handle.is_null() {
                FreeLibrary(dll);
                return false;
            }
            if load_fn(handle, blob.as_ptr(), blob.len()) < 0 {
                close_fn(handle);
                FreeLibrary(dll);
                return false;
            }

            self.dll = dll;
            self.handle = handle;
            self.exec_fn = exec_fn;
            self.close_fn = close_fn;
        }

        if let Some(raw_unit) = self.read_msr(AMD_MSR_RAPL_UNIT) {
            let shift = ((raw_unit >> 8) & 0x1F) as u32;
            self.energy_unit = Some(1.0 / (1u64 << shift) as f64);
        }

        true
    }

    fn read_smn(&self, addr: u64) -> Option<u64> {
        self.exec_one("ioctl_read_smn", addr)
    }

    fn read_msr(&self, msr: u64) -> Option<u64> {
        self.exec_one("ioctl_read_msr", msr)
    }

    fn exec_one(&self, fn_name: &str, arg: u64) -> Option<u64> {
        let c_name = CString::new(fn_name).ok()?;
        let input = [arg];
        let mut out = [0u64; 1];
        let mut ret_size: usize = 0;
        let hr = unsafe {
            (self.exec_fn)(
                self.handle,
                c_name.as_ptr(),
                input.as_ptr(),
                input.len(),
                out.as_mut_ptr(),
                out.len(),
                &mut ret_size,
            )
        };
        if hr >= 0 && ret_size >= 1 {
            Some(out[0])
        } else {
            None
        }
    }
}

impl Drop for PawnIoReader {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.is_null() {
                (self.close_fn)(self.handle);
                CloseHandle(self.handle);
                self.handle = std::ptr::null_mut();
            }
            if !self.dll.is_null() {
                FreeLibrary(self.dll);
                self.dll = std::ptr::null_mut();
            }
        }
    }
}

fn find_pawnio_dll() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("PawnIOLib.dll"));
        }
    }
    candidates.push(PathBuf::from(r"C:\Program Files\PawnIO\PawnIOLib.dll"));
    candidates.into_iter().find(|p| p.is_file())
}

fn find_amd_module_blob() -> Option<Vec<u8>> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("modules").join("AMDFamily17.bin"));
            candidates.push(dir.join("AMDFamily17.bin"));
        }
    }
    candidates.push(PathBuf::from(r"modules\AMDFamily17.bin"));
    candidates.push(PathBuf::from(r"C:\Program Files\PawnIO\modules\AMDFamily17.bin"));
    for path in candidates {
        if let Ok(bytes) = std::fs::read(&path) {
            if !bytes.is_empty() {
                return Some(bytes);
            }
        }
    }
    None
}

fn detect_amd_zen5() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        let res = std::arch::x86_64::__cpuid(1);
        let base_family = (res.eax >> 8) & 0xF;
        let ext_family = (res.eax >> 20) & 0xFF;
        let family = if base_family == 0xF {
            base_family + ext_family
        } else {
            base_family
        };
        return family == 0x1A;
    }
    #[allow(unreachable_code)]
    false
}

unsafe extern "system" fn dummy_exec(
    _: HANDLE,
    _: *const i8,
    _: *const u64,
    _: usize,
    _: *mut u64,
    _: usize,
    _: *mut usize,
) -> i32 {
    -1
}

unsafe extern "system" fn dummy_close(_: HANDLE) -> i32 {
    0
}
