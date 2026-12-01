use std::ffi::c_void;
use std::mem::size_of;

use windows_sys::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessorPerformanceInformation,
};

use super::types::{compact_cpu_name, TelemetrySnapshot};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Spi {
    idle_time: i64,
    kernel_time: i64,
    user_time: i64,
    dpc_time: i64,
    interrupt_time: i64,
    interrupt_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPowerInfo {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle_state: u32,
    current_idle_state: u32,
}

/// Native Windows CPU usage/clock/name and physical RAM reader (no admin required).
pub struct WinNativeReader {
    cpu_count: usize,
    cpu_name: String,
    prev_spi: Option<Vec<Spi>>,
}

impl WinNativeReader {
    pub fn new() -> Self {
        let cpu_count = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let cpu_name = read_cpu_brand();
        Self {
            cpu_count,
            cpu_name,
            prev_spi: sample_spi(cpu_count),
        }
    }

    /// Populates missing CPU usage, CPU clock, CPU name, and RAM fields.
    pub fn fill(&mut self, snap: &mut TelemetrySnapshot) {
        if snap.cpu_name.is_none() && !self.cpu_name.is_empty() {
            snap.cpu_name = Some(self.cpu_name.clone());
        }

        if snap.ram_used_gb.is_none() || snap.ram_total_gb.is_none() {
            let mut mem = MEMORYSTATUSEX {
                dwLength: size_of::<MEMORYSTATUSEX>() as u32,
                ..unsafe { std::mem::zeroed() }
            };
            if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 {
                let total = mem.ullTotalPhys as f64 / GIB;
                let used = (mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys)) as f64 / GIB;
                if snap.ram_total_gb.is_none() {
                    snap.ram_total_gb = Some(total);
                }
                if snap.ram_used_gb.is_none() {
                    snap.ram_used_gb = Some(used);
                }
            }
        }

        if snap.cpu_clock_mhz.is_none() {
            snap.cpu_clock_mhz = read_power_clock_mhz(self.cpu_count);
        }

        if let Some(current) = sample_spi(self.cpu_count) {
            if let Some(ref prev) = self.prev_spi {
                if prev.len() == current.len() && !current.is_empty() {
                    let mut sum = 0.0;
                    let mut max_core = 0.0;
                    for (a, b) in prev.iter().zip(current.iter()) {
                        let idle = (b.idle_time - a.idle_time) as f64;
                        let total = ((b.kernel_time - a.kernel_time)
                            + (b.user_time - a.user_time)) as f64;
                        let busy = if total > 0.0 {
                            ((1.0 - idle / total) * 100.0).clamp(0.0, 100.0)
                        } else {
                            0.0
                        };
                        sum += busy;
                        if busy > max_core {
                            max_core = busy;
                        }
                    }
                    if snap.cpu_usage_pct.is_none() {
                        snap.cpu_usage_pct = Some(sum / current.len() as f64);
                    }
                    if snap.cpu_max_thread_pct.is_none() {
                        snap.cpu_max_thread_pct = Some(max_core);
                    }
                }
            }
            self.prev_spi = Some(current);
        }
    }
}

fn sample_spi(cpu_count: usize) -> Option<Vec<Spi>> {
    let mut buf = vec![Spi::default(); cpu_count];
    let mut ret_len: u32 = 0;
    let status = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            buf.as_mut_ptr() as *mut c_void,
            (cpu_count * size_of::<Spi>()) as u32,
            &mut ret_len,
        )
    };
    if status == 0 {
        let count = (ret_len as usize) / size_of::<Spi>();
        buf.truncate(count);
        Some(buf)
    } else {
        None
    }
}

fn read_power_clock_mhz(cpu_count: usize) -> Option<f64> {
    let mut buf = vec![ProcessorPowerInfo::default(); cpu_count];
    let status = unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            std::ptr::null(),
            0,
            buf.as_mut_ptr() as *mut c_void,
            (cpu_count * size_of::<ProcessorPowerInfo>()) as u32,
        )
    };
    if status == 0 && !buf.is_empty() {
        let mhz = if buf[0].current_mhz > 0 {
            buf[0].current_mhz
        } else {
            buf[0].max_mhz
        };
        if mhz > 0 {
            return Some(mhz as f64);
        }
    }
    None
}

fn read_cpu_brand() -> String {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        let max_ext = __cpuid(0x80000000).eax;
        if max_ext >= 0x80000004 {
            let mut bytes = Vec::with_capacity(48);
            for leaf in 0x80000002..=0x80000004 {
                let res = __cpuid(leaf);
                bytes.extend_from_slice(&res.eax.to_le_bytes());
                bytes.extend_from_slice(&res.ebx.to_le_bytes());
                bytes.extend_from_slice(&res.ecx.to_le_bytes());
                bytes.extend_from_slice(&res.edx.to_le_bytes());
            }
            let raw = String::from_utf8_lossy(&bytes)
                .trim_end_matches('\0')
                .to_string();
            return compact_cpu_name(&raw);
        }
    }
    "CPU".to_string()
}
