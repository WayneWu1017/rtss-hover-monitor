use pawnio_core::pipe::PawnIoPipeClient;
use pawnio_core::{CpuTelemetrySample, PawnIoEngine};

use super::types::TelemetrySnapshot;

/// Where the PawnIO telemetry came from: helper-service pipe or in-process direct access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PawnIoSource {
    Service,
    Direct,
}

/// Copies temperature / power / clock from a decoded sample into the snapshot,
/// only filling fields that are still `None`. Returns `true` when the sample
/// carried at least one of temperature or package power.
fn apply_sample(sample: &CpuTelemetrySample, snap: &mut TelemetrySnapshot) -> bool {
    if snap.cpu_temp_c.is_none() {
        snap.cpu_temp_c = sample.cpu_temp_c;
    }
    if snap.cpu_power_w.is_none() {
        snap.cpu_power_w = sample.cpu_power_w;
    }
    if snap.cpu_clock_mhz.is_none() {
        snap.cpu_clock_mhz = sample.cpu_clock_mhz;
    }

    sample.cpu_temp_c.is_some() || sample.cpu_power_w.is_some()
}

/// Tier-1 AMD Ryzen / Intel telemetry reader via PawnIO. Prefers the
/// elevated helper-service named pipe and falls back to in-process
/// PawnIOLib.dll + vendor module blob access.
pub struct PawnIoReader {
    pipe: PawnIoPipeClient,
    direct: Option<PawnIoEngine>,
    direct_unavailable: bool,
}

impl PawnIoReader {
    pub fn new() -> Self {
        Self {
            pipe: PawnIoPipeClient::new(),
            direct: None,
            direct_unavailable: false,
        }
    }

    /// Reads CPU temperature, package power, and boost clock if PawnIO + AMDFamily17.bin are active.
    pub fn fill(&mut self, snap: &mut TelemetrySnapshot) -> Option<PawnIoSource> {
        if let Some(sample) = self.pipe.fetch() {
            if apply_sample(&sample, snap) {
                return Some(PawnIoSource::Service);
            }
        }

        if !self.direct_unavailable {
            let engine = self.direct.get_or_insert_with(PawnIoEngine::new);
            if let Some(sample) = engine.read_sample() {
                if apply_sample(&sample, snap) {
                    return Some(PawnIoSource::Direct);
                }
            } else if !engine.is_driver_ready() {
                self.direct_unavailable = true;
                self.direct = None;
            }
        }

        None
    }
}

impl Default for PawnIoReader {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pawnio_core::{CpuTelemetrySample, CpuVendor};

    fn sample(temp: Option<f64>, power: Option<f64>, clock: Option<f64>) -> CpuTelemetrySample {
        CpuTelemetrySample {
            cpu_temp_c: temp,
            cpu_power_w: power,
            cpu_clock_mhz: clock,
            vendor: CpuVendor::Amd,
        }
    }

    #[test]
    fn test_apply_sample_populates_missing_fields_without_overwriting() {
        // Empty snapshot: all three fields get filled from the sample.
        let mut snap = TelemetrySnapshot::default();
        let ok = apply_sample(&sample(Some(65.0), Some(88.5), Some(5100.0)), &mut snap);
        assert!(ok, "sample with temp+power should count as useful");
        assert_eq!(snap.cpu_temp_c, Some(65.0));
        assert_eq!(snap.cpu_power_w, Some(88.5));
        assert_eq!(snap.cpu_clock_mhz, Some(5100.0));

        // Populated snapshot: existing values are preserved, only the gap is filled.
        let mut snap = TelemetrySnapshot {
            cpu_temp_c: Some(70.0),
            cpu_power_w: None,
            cpu_clock_mhz: Some(5200.0),
            ..Default::default()
        };
        let ok = apply_sample(&sample(Some(65.0), Some(45.0), Some(5100.0)), &mut snap);
        assert!(ok, "sample with power should count as useful");
        assert_eq!(snap.cpu_temp_c, Some(70.0));
        assert_eq!(snap.cpu_power_w, Some(45.0));
        assert_eq!(snap.cpu_clock_mhz, Some(5200.0));

        // No temp and no power: still fills the clock, but the sample is not useful.
        let mut snap = TelemetrySnapshot::default();
        let ok = apply_sample(&sample(None, None, Some(4500.0)), &mut snap);
        assert!(!ok, "clock-only sample must not count as a PawnIO hit");
        assert_eq!(snap.cpu_temp_c, None);
        assert_eq!(snap.cpu_power_w, None);
        assert_eq!(snap.cpu_clock_mhz, Some(4500.0));
    }
}
