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
