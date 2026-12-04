pub mod nvml_reader;
pub mod types;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(windows)]
pub mod win_io;
#[cfg(windows)]
pub mod win_native;
#[cfg(windows)]
pub mod win_pawnio;
#[cfg(windows)]
pub mod win_rtss;
#[cfg(windows)]
pub mod win_sensors;

use nvml_reader::NvmlReader;
use types::TelemetrySnapshot;

/// Cross-platform telemetry orchestrator with 3-tier auto-detection on Windows:
/// PawnIO -> RTSS Shared Memory -> Standalone NVML + Win32.
pub struct TelemetryCollector {
    nvml: NvmlReader,
    #[cfg(windows)]
    win_io: win_io::WinIoReader,
    #[cfg(windows)]
    win_native: win_native::WinNativeReader,
    #[cfg(windows)]
    pawnio: win_pawnio::PawnIoReader,
    #[cfg(windows)]
    win_sensors: win_sensors::WinSensorReader,
    #[cfg(target_os = "linux")]
    linux: linux::LinuxReader,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        Self {
            nvml: NvmlReader::new(),
            #[cfg(windows)]
            win_io: win_io::WinIoReader::new(),
            #[cfg(windows)]
            win_native: win_native::WinNativeReader::new(),
            #[cfg(windows)]
            pawnio: win_pawnio::PawnIoReader::new(),
            #[cfg(windows)]
            win_sensors: win_sensors::WinSensorReader::new(),
            #[cfg(target_os = "linux")]
            linux: linux::LinuxReader::new(),
        }
    }

    pub fn collect(&mut self) -> TelemetrySnapshot {
        #[cfg(windows)]
        {
            self.collect_windows()
        }
        #[cfg(target_os = "linux")]
        {
            self.collect_linux()
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let mut snap = TelemetrySnapshot {
                provider: "nvml".to_string(),
                provider_detail: "NVML".to_string(),
                ..Default::default()
            };
            self.nvml.fill(&mut snap);
            snap
        }
    }

    #[cfg(windows)]
    fn collect_windows(&mut self) -> TelemetrySnapshot {
        let mut snap = TelemetrySnapshot::default();

        // Tier 1: PawnIO direct kernel access (no RTSS required).
        if let Some(source) = self.pawnio.fill(&mut snap) {
            snap.provider = "pawnio".to_string();
            snap.provider_detail = match source {
                win_pawnio::PawnIoSource::Service => "PawnIO Service + NVML".to_string(),
                win_pawnio::PawnIoSource::Direct => "PawnIO + NVML".to_string(),
            };
            self.nvml.fill(&mut snap);
            self.win_native.fill(&mut snap);
            self.win_io.fill(&mut snap);
            self.win_sensors.fill(&mut snap);
            if let Some(rtss) = win_rtss::read() {
                snap.fps_text = rtss.fps_text;
            }
            if snap.total_power_w.is_none() {
                snap.total_power_w = snap
                    .gpu_power_w
                    .zip(snap.cpu_power_w)
                    .map(|(g, c)| g + c);
            }
            return snap;
        }

        // Tier 2: RTSS Shared Memory (OverlayEditor slot).
        if let Some(mut rtss_snap) = win_rtss::read() {
            self.nvml.fill(&mut rtss_snap);
            self.win_native.fill(&mut rtss_snap);
            self.win_io.fill(&mut rtss_snap);
            self.win_sensors.fill(&mut rtss_snap);
            if rtss_snap.total_power_w.is_none() {
                rtss_snap.total_power_w = rtss_snap
                    .gpu_power_w
                    .zip(rtss_snap.cpu_power_w)
                    .map(|(g, c)| g + c);
            }
            return rtss_snap;
        }

        // Tier 3: Standalone fallback (NVML + Win32, no driver or RTSS required).
        snap.provider = "nvml".to_string();
        snap.provider_detail = "Standalone (NVML)".to_string();
        self.nvml.fill(&mut snap);
        self.win_native.fill(&mut snap);
        self.win_io.fill(&mut snap);
        self.win_sensors.fill(&mut snap);
        snap
    }

    #[cfg(target_os = "linux")]
    fn collect_linux(&mut self) -> TelemetrySnapshot {
        let mut snap = TelemetrySnapshot::default();
        self.linux.fill(&mut snap);
        self.nvml.fill(&mut snap);
        snap.total_power_w = snap
            .gpu_power_w
            .zip(snap.cpu_power_w)
            .map(|(g, c)| g + c);
        snap
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn test_compact_names() {
        assert_eq!(
            types::compact_cpu_name("AMD Ryzen 7 9700X 8-Core Processor"),
            "R7 9700X"
        );
        assert_eq!(
            types::compact_gpu_name("NVIDIA GeForce RTX 5060 Ti"),
            "RTX 5060 Ti"
        );
    }

    #[test]
    fn test_snapshot_serialization_defaults() {
        let snap = TelemetrySnapshot::default();
        assert!(snap.fans.is_empty());
        assert!(snap.disks.is_empty());

        let json = serde_json::to_string(&snap).expect("serialize snapshot");
        assert!(json.contains("\"gpuFanPct\""));
        assert!(json.contains("\"netDownMbS\""));
        assert!(json.contains("\"fans\""));
        assert!(json.contains("\"disks\""));
    }

    #[test]
    fn test_live_collector() {
        let mut c = TelemetryCollector::new();
        let _ = c.collect();
        thread::sleep(Duration::from_millis(250));
        let snap = c.collect();
        println!("LIVE SNAPSHOT: {:?}", snap);
        assert!(!snap.provider.is_empty());
        assert!(snap.ram_total_gb.unwrap_or(0.0) > 1.0);
    }
}
