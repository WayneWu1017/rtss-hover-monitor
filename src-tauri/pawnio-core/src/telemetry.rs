//! Vendor-specific raw register decoders (AMD SMN / P-state / RAPL MSRs and
//! Intel temperature / RAPL MSRs). Kept side-effect free so they can be
//! unit-tested against known register dumps.

/// Decodes AMD Tctl temperature from the raw SMN `THM_TCTL` register value.
/// Bits 31:21 hold an 8-bit-scaled temperature (value / 8.0); bit 19
/// (`0x8_0000`) subtracts 49.0C. Returns `None` for implausible readings.
pub fn decode_amd_tctl_temp(raw_smn: u64) -> Option<f64> {
    let val = raw_smn as u32;
    let mut temp = ((val >> 21) & 0x7FF) as f64 / 8.0;
    if (val & 0x8_0000) != 0 {
        temp -= 49.0;
    }
    if temp > 0.0 && temp < 130.0 {
        Some(temp)
    } else {
        None
    }
}

/// Decodes the current core clock in MHz from AMD P-state MSR 0xC001_0293.
/// Zen 5 uses `5 MHz * (low[11:0])`; earlier parts use
/// `200 MHz * low[7:0] / CID(low[13:8])`. Returns `None` for implausible
/// divisors or out-of-range clocks.
pub fn decode_amd_pstate_mhz(pstate: u64, is_zen5: bool) -> Option<f64> {
    let low = pstate as u32;
    let mhz = if is_zen5 {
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
        Some(mhz)
    } else {
        None
    }
}

/// Extracts Intel TjMax (Celsius) from `MSR_TEMPERATURE_TARGET` (`0x1A2`, bits 23:16).
/// Falls back to 100.0C when the field is 0 or outside `50.0..=125.0`.
pub fn decode_intel_tjmax(msr_temp_target: u64) -> f64 {
    let tj = ((msr_temp_target >> 16) & 0xFF) as f64;
    if (50.0..=125.0).contains(&tj) {
        tj
    } else {
        100.0
    }
}

/// Decodes the Intel package temperature from `IA32_PACKAGE_THERM_STATUS` (`0x1B1`)
/// (bits 22:16 hold the digital readout as an offset *below* TjMax).
/// Returns `None` for implausible readings (`<= 0.0` or `>= 130.0`).
pub fn decode_intel_pkg_temp(msr_pkg_therm_status: u64, tjmax_c: f64) -> Option<f64> {
    let dts = ((msr_pkg_therm_status >> 16) & 0x7F) as f64;
    let temp = tjmax_c - dts;
    if temp > 0.0 && temp < 130.0 {
        Some(temp)
    } else {
        None
    }
}

/// Decodes the RAPL energy unit (Joules per raw tick) from `MSR_RAPL_POWER_UNIT`
/// (`0x606`, bits 12:8 encode `esu` -> `1.0 / (1u64 << esu) as f64`).
/// Returns `None` when `esu` is 0 or out of range.
pub fn decode_rapl_energy_unit(msr_rapl_unit: u64) -> Option<f64> {
    let esu = ((msr_rapl_unit >> 8) & 0x1F) as u32;
    if esu == 0 {
        None
    } else {
        Some(1.0 / (1u64 << esu) as f64)
    }
}

/// Computes average package power in watts from two consecutive 32-bit RAPL
/// energy-counter readings, handling u32 wrap-around via wrapping subtraction.
/// Returns `None` for non-positive `dt_secs` or results outside plausible
/// bounds.
pub fn compute_rapl_watts(prev_raw: u32, curr_raw: u32, dt_secs: f64, energy_unit: f64) -> Option<f64> {
    if !(dt_secs.is_finite() && dt_secs > 0.1 && energy_unit.is_finite() && energy_unit > 0.0) {
        return None;
    }
    let delta = curr_raw.wrapping_sub(prev_raw) as f64;
    let watts = energy_unit * delta / dt_secs;
    if (0.0..=500.0).contains(&watts) {
        Some(watts)
    } else {
        None
    }
}

#[cfg(windows)]
pub const AMD_SMN_THM_TCTL: u64 = 0x59800;
#[cfg(windows)]
pub const AMD_MSR_RAPL_UNIT: u64 = 0xC001_0299;
#[cfg(windows)]
pub const AMD_MSR_PKG_ENERGY: u64 = 0xC001_029B;
#[cfg(windows)]
pub const AMD_MSR_PSTATE_0: u64 = 0xC001_0293;

#[cfg(windows)]
pub const INTEL_MSR_TEMP_TARGET: u64 = 0x1A2;
#[cfg(windows)]
pub const INTEL_MSR_PKG_THERM_STATUS: u64 = 0x1B1;
#[cfg(windows)]
pub const INTEL_MSR_RAPL_UNIT: u64 = 0x606;
#[cfg(windows)]
pub const INTEL_MSR_PKG_ENERGY: u64 = 0x611;

#[cfg(windows)]
mod win {
    use std::ffi::CString;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{FreeLibrary, HANDLE, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    use super::{
        AMD_MSR_PSTATE_0, AMD_MSR_PKG_ENERGY, AMD_MSR_RAPL_UNIT, AMD_SMN_THM_TCTL, INTEL_MSR_PKG_ENERGY,
        INTEL_MSR_PKG_THERM_STATUS, INTEL_MSR_RAPL_UNIT, INTEL_MSR_TEMP_TARGET,
    };
    use crate::cpuid::{detect_amd_zen5, detect_cpu_vendor, CpuVendor};
    use crate::CpuTelemetrySample;

    const INIT_RETRY_DELAY: Duration = Duration::from_secs(5);

    type FnPawnioOpen = unsafe extern "system" fn(*mut HANDLE) -> i32;
    type FnPawnioLoad = unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32;
    type FnPawnioExecute =
        unsafe extern "system" fn(HANDLE, *const i8, *const u64, usize, *mut u64, usize, *mut usize) -> i32;
    type FnPawnioClose = unsafe extern "system" fn(HANDLE) -> i32;

    /// Windows-only PawnIO engine: owns driver readiness state and produces
    /// telemetry samples through the PawnIO worker.
    pub struct PawnIoEngine {
        dll: HMODULE,
        handle: HANDLE,
        exec_fn: FnPawnioExecute,
        close_fn: FnPawnioClose,
        vendor: CpuVendor,
        is_zen5: bool,
        tjmax_c: f64,
        energy_unit: Option<f64>,
        prev_energy: Option<(u32, Instant)>,
        last_power_w: Option<f64>,
        retry_after: Option<Instant>,
    }

    // The PawnIO driver handle is a raw kernel object handle; the engine is
    // driven from a single worker thread.
    unsafe impl Send for PawnIoEngine {}

    impl PawnIoEngine {
        pub fn new() -> Self {
            Self {
                dll: std::ptr::null_mut(),
                handle: std::ptr::null_mut(),
                exec_fn: dummy_exec,
                close_fn: dummy_close,
                vendor: detect_cpu_vendor(),
                is_zen5: detect_amd_zen5(),
                tjmax_c: 100.0,
                energy_unit: None,
                prev_energy: None,
                last_power_w: None,
                retry_after: None,
            }
        }

        pub fn is_driver_ready(&self) -> bool {
            !self.handle.is_null()
        }

        /// Loads PawnIOLib.dll + the vendor module blob and caches the
        /// vendor-specific calibration registers. Returns `false` (with a
        /// short retry backoff) when anything is missing or fails.
        pub fn try_init(&mut self) -> bool {
            if self.vendor == CpuVendor::Other {
                return false;
            }
            if self.retry_after.is_some_and(|at| Instant::now() < at) {
                return false;
            }

            let blob_name = match self.vendor {
                CpuVendor::Amd => "AMDFamily17.bin",
                CpuVendor::Intel => "IntelMSR.bin",
                CpuVendor::Other => return false,
            };

            let failed = |engine: &mut PawnIoEngine| {
                engine.cleanup();
                engine.retry_after = Some(Instant::now() + INIT_RETRY_DELAY);
                false
            };

            let Some(dll_path) = find_pawnio_dll() else {
                return failed(self);
            };
            let Some(blob) = find_module_blob(blob_name) else {
                return failed(self);
            };

            let wide: Vec<u16> = dll_path
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let dll = unsafe { LoadLibraryW(wide.as_ptr()) };
            if dll.is_null() {
                return failed(self);
            }

            unsafe {
                let open_ptr = GetProcAddress(dll, b"pawnio_open\0".as_ptr());
                let load_ptr = GetProcAddress(dll, b"pawnio_load\0".as_ptr());
                let exec_ptr = GetProcAddress(dll, b"pawnio_execute\0".as_ptr());
                let close_ptr = GetProcAddress(dll, b"pawnio_close\0".as_ptr());

                let (Some(o), Some(l), Some(e), Some(c)) = (open_ptr, load_ptr, exec_ptr, close_ptr)
                else {
                    FreeLibrary(dll);
                    return failed(self);
                };

                let open_fn: FnPawnioOpen = std::mem::transmute(o);
                let load_fn: FnPawnioLoad = std::mem::transmute(l);
                self.exec_fn = std::mem::transmute(e);
                self.close_fn = std::mem::transmute(c);

                let mut handle: HANDLE = std::ptr::null_mut();
                if open_fn(&mut handle) < 0 || handle.is_null() {
                    FreeLibrary(dll);
                    return failed(self);
                }
                if load_fn(handle, blob.as_ptr(), blob.len()) < 0 {
                    (self.close_fn)(handle);
                    FreeLibrary(dll);
                    return failed(self);
                }

                self.dll = dll;
                self.handle = handle;
            }

            match self.vendor {
                CpuVendor::Amd => {
                    self.energy_unit = self
                        .read_msr(AMD_MSR_RAPL_UNIT)
                        .and_then(super::decode_rapl_energy_unit);
                }
                CpuVendor::Intel => {
                    self.tjmax_c = self
                        .read_msr(INTEL_MSR_TEMP_TARGET)
                        .map(super::decode_intel_tjmax)
                        .unwrap_or(100.0);
                    self.energy_unit = self
                        .read_msr(INTEL_MSR_RAPL_UNIT)
                        .and_then(super::decode_rapl_energy_unit);
                }
                CpuVendor::Other => {}
            }

            self.retry_after = None;
            true
        }

        /// Reads one telemetry sample (temperature / package power / clock)
        /// straight from the PawnIO driver registers.
        pub fn read_sample(&mut self) -> Option<CpuTelemetrySample> {
            if self.handle.is_null() && !self.try_init() {
                return None;
            }

            let mut sample = CpuTelemetrySample {
                vendor: self.vendor,
                ..Default::default()
            };
            let mut got_any = false;

            match self.vendor {
                CpuVendor::Amd => {
                    if let Some(raw_smn) = self.read_smn(AMD_SMN_THM_TCTL) {
                        sample.cpu_temp_c = super::decode_amd_tctl_temp(raw_smn);
                        got_any |= sample.cpu_temp_c.is_some();
                    }

                    if self.energy_unit.is_some() {
                        if let Some(raw_energy) = self.read_msr(AMD_MSR_PKG_ENERGY) {
                            sample.cpu_power_w = self.update_power(raw_energy);
                            got_any |= sample.cpu_power_w.is_some();
                        }
                    }

                    if let Some(pstate) = self.read_msr(AMD_MSR_PSTATE_0) {
                        sample.cpu_clock_mhz = super::decode_amd_pstate_mhz(pstate, self.is_zen5);
                        got_any |= sample.cpu_clock_mhz.is_some();
                    }
                }
                CpuVendor::Intel => {
                    if let Some(status) = self.read_msr(INTEL_MSR_PKG_THERM_STATUS) {
                        sample.cpu_temp_c = super::decode_intel_pkg_temp(status, self.tjmax_c);
                        got_any |= sample.cpu_temp_c.is_some();
                    }

                    if self.energy_unit.is_some() {
                        if let Some(raw_energy) = self.read_msr(INTEL_MSR_PKG_ENERGY) {
                            sample.cpu_power_w = self.update_power(raw_energy);
                            got_any |= sample.cpu_power_w.is_some();
                        }
                    }
                }
                CpuVendor::Other => return None,
            }

            if got_any {
                Some(sample)
            } else {
                None
            }
        }

        /// Rolling average package power from consecutive RAPL counters.
        fn update_power(&mut self, raw_energy: u64) -> Option<f64> {
            let unit = self.energy_unit?;
            let raw32 = (raw_energy & 0xFFFF_FFFF) as u32;
            let now = Instant::now();

            match self.prev_energy {
                None => {
                    self.prev_energy = Some((raw32, now));
                }
                Some((prev_raw, prev_time)) => {
                    let dt = now.duration_since(prev_time).as_secs_f64();
                    if dt > 0.1 {
                        self.prev_energy = Some((raw32, now));
                        if let Some(watts) = super::compute_rapl_watts(prev_raw, raw32, dt, unit) {
                            self.last_power_w = Some(watts);
                        }
                    }
                }
            }

            self.last_power_w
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

        fn cleanup(&mut self) {
            unsafe {
                if !self.handle.is_null() {
                    (self.close_fn)(self.handle);
                    self.handle = std::ptr::null_mut();
                }
                if !self.dll.is_null() {
                    FreeLibrary(self.dll);
                    self.dll = std::ptr::null_mut();
                }
            }
            self.exec_fn = dummy_exec;
            self.close_fn = dummy_close;
            self.energy_unit = None;
            self.prev_energy = None;
            self.last_power_w = None;
        }
    }

    impl Drop for PawnIoEngine {
        fn drop(&mut self) {
            self.cleanup();
        }
    }

    impl Default for PawnIoEngine {
        fn default() -> Self {
            Self::new()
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

    fn find_module_blob(file: &str) -> Option<Vec<u8>> {
        let mut candidates = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("modules").join(file));
                candidates.push(dir.join(file));
            }
        }
        candidates.push(PathBuf::from(format!("modules\\{file}")));
        candidates.push(PathBuf::from(format!(r"C:\Program Files\PawnIO\modules\{file}")));
        for path in candidates {
            if let Ok(bytes) = std::fs::read(&path) {
                if !bytes.is_empty() {
                    return Some(bytes);
                }
            }
        }
        None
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

    #[cfg(test)]
    mod tests {
        use super::*;

        /// `cleanup()` must hand the driver handle back to PawnIOLib.dll only:
        /// the DLL owns that handle's lifetime, so calling Win32 `CloseHandle`
        /// on it is a double-close. A real event handle stays valid for the
        /// whole test because the injected `close_fn` is a no-op.
        #[cfg(windows)]
        #[test]
        fn test_cleanup_does_not_call_win32_close_handle_directly() {
            let ev =
                unsafe { windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
            assert!(!ev.is_null(), "CreateEventW must hand back a real handle");

            // Stands in for the driver DLL's close function: it does not close
            // the handle here (its internal handle lifetime is tracked
            // separately by this test).
            unsafe extern "system" fn noop_close(_: windows_sys::Win32::Foundation::HANDLE) -> i32 {
                0
            }

            let mut engine = PawnIoEngine::new();
            engine.handle = ev;
            engine.close_fn = noop_close;

            engine.cleanup();
            assert!(engine.handle.is_null(), "cleanup() must clear the handle");

            // The event handle must still be owned by us: a successful
            // CloseHandle proves cleanup() never closed it behind our back.
            let closed = unsafe { windows_sys::Win32::Foundation::CloseHandle(ev) };
            assert_ne!(closed, 0, "cleanup() must not call Win32 CloseHandle on the driver handle");
        }
    }
}

#[cfg(windows)]
pub use win::PawnIoEngine;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_amd_tctl_and_pstate() {
        // SMN THM_TCTL: bits 29:21 = raw temp; 62.5C -> raw field 500.
        let raw = 500u64 << 21;
        assert_eq!(decode_amd_tctl_temp(raw), Some(62.5));

        // Offset bit (0x8_0000, bit 19) shifts the reading down by 49.0C: 13.5C.
        let raw_offset = (500u64 << 21) | 0x0008_0000;
        assert_eq!(decode_amd_tctl_temp(raw_offset), Some(13.5));

        // Implausible readings must be rejected.
        assert_eq!(decode_amd_tctl_temp(0), None);

        // Zen 5 P-state: 5 MHz * low[11:0]; 1030 steps -> 5150 MHz.
        assert_eq!(decode_amd_pstate_mhz(1030, true), Some(5150.0));

        // Pre-Zen5 P-state: 200 MHz * mult(low[7:0]) / did(low[13:8]).
        // did = 8, mult = 136 -> 200 * 136 / 8 = 3400 MHz.
        let legacy = (8u64 << 8) | 136;
        assert_eq!(decode_amd_pstate_mhz(legacy, false), Some(3400.0));

        // did = 0 is an invalid divisor; absurd clocks get rejected too.
        assert_eq!(decode_amd_pstate_mhz(0xFF, false), None);
        assert_eq!(decode_amd_pstate_mhz(0xFFF, true), None);
    }

    #[test]
    fn test_decode_intel_temp_tjmax_fallback() {
        // MSR_TEMPERATURE_TARGET (0x1A2) bits 23:16 = 100 (0x0064_0000) -> TjMax = 100C.
        assert_eq!(decode_intel_tjmax(0x0064_0000), 100.0);
        assert_eq!(decode_intel_tjmax(95 << 16), 95.0);

        // Missing/zero or out-of-range (<50 or >125) falls back to 100.0C.
        assert_eq!(decode_intel_tjmax(0), 100.0);
        assert_eq!(decode_intel_tjmax(40 << 16), 100.0);
        assert_eq!(decode_intel_tjmax(130 << 16), 100.0);

        // IA32_PACKAGE_THERM_STATUS (0x1B1) bits 22:16 = margin below TjMax: 35 below 100C -> 65C.
        assert_eq!(decode_intel_pkg_temp(0x0023_0000, 100.0), Some(65.0));

        // Out-of-range readings (<= 0.0 or >= 130.0) must be rejected.
        assert_eq!(decode_intel_pkg_temp(120u64 << 16, 100.0), None);
        assert_eq!(decode_intel_pkg_temp(0u64 << 16, 130.0), None);
    }

    #[test]
    fn test_rapl_power_wrapping_and_bounds() {
        // MSR_RAPL_POWER_UNIT (0x606) bits 12:8: esu = 16 -> 1 / 2^16 J per tick.
        assert_eq!(decode_rapl_energy_unit(16 << 8), Some(1.0 / 65536.0));
        assert_eq!(decode_rapl_energy_unit(14 << 8), Some(1.0 / 16384.0));
        assert_eq!(decode_rapl_energy_unit(0), None);

        let unit = 1.0 / 65536.0;

        // Normal (non-wrapping) delta: 65 * 65536 ticks over 1s -> 65 W.
        let prev = 1_000_000u32;
        let curr = prev + 65 * 65536;
        assert_eq!(compute_rapl_watts(prev, curr, 1.0, unit), Some(65.0));

        // 32-bit counter wrap-around: 0xFFFF_F000 -> 0x0000_1000 is 8192 ticks -> 0.125 W over 1s.
        assert_eq!(
            compute_rapl_watts(0xFFFF_F000, 0x0000_1000, 1.0, unit),
            Some(8192.0 / 65536.0)
        );

        // dt <= 0.1s is ignored even if resulting watts would look plausible.
        assert_eq!(compute_rapl_watts(0, 3 * 65536, 0.05, unit), None);
        assert_eq!(compute_rapl_watts(prev, curr, 0.0, unit), None);
        assert_eq!(compute_rapl_watts(prev, curr, -1.0, unit), None);

        // Implausible power > 500.0 W (e.g. 900 W over 1s) gets rejected.
        assert_eq!(compute_rapl_watts(0, 900 * 65536, 1.0, unit), None);
    }
}
