use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::Nvml;

use super::types::{compact_gpu_name, TelemetrySnapshot};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Cross-platform NVIDIA GPU reader backed by NVML (nvml.dll / libnvidia-ml.so.1).
pub struct NvmlReader {
    nvml: Option<Nvml>,
    cached_name: Option<String>,
}

impl NvmlReader {
    pub fn new() -> Self {
        let nvml = Nvml::init().ok();
        let cached_name = nvml.as_ref().and_then(|n| {
            n.device_by_index(0)
                .ok()
                .and_then(|d| d.name().ok())
                .map(|s| compact_gpu_name(&s))
        });
        Self { nvml, cached_name }
    }

    /// Populates GPU fields on `snap` when available.
    pub fn fill(&mut self, snap: &mut TelemetrySnapshot) {
        if self.nvml.is_none() {
            self.nvml = Nvml::init().ok();
            if let Some(ref nvml) = self.nvml {
                self.cached_name = nvml
                    .device_by_index(0)
                    .ok()
                    .and_then(|d| d.name().ok())
                    .map(|s| compact_gpu_name(&s));
            }
        }

        let Some(ref nvml) = self.nvml else {
            return;
        };
        let Ok(dev) = nvml.device_by_index(0) else {
            return;
        };

        if snap.gpu_name.is_none() {
            snap.gpu_name = self.cached_name.clone();
        }
        if snap.gpu_clock_mhz.is_none() {
            snap.gpu_clock_mhz = dev.clock_info(Clock::Graphics).ok().map(|v| v as f64);
        }
        if snap.gpu_temp_c.is_none() {
            snap.gpu_temp_c = dev
                .temperature(TemperatureSensor::Gpu)
                .ok()
                .map(|v| v as f64);
        }
        if snap.gpu_power_w.is_none() {
            snap.gpu_power_w = dev.power_usage().ok().map(|mw| mw as f64 / 1000.0);
        }
        if snap.gpu_fan_pct.is_none() {
            snap.gpu_fan_pct = dev.fan_speed(0).ok().map(|v| v as f64);
        }
        if snap.gpu_enc_pct.is_none() {
            snap.gpu_enc_pct = dev.encoder_utilization().ok().map(|u| u.utilization as f64);
        }
        if snap.gpu_dec_pct.is_none() {
            snap.gpu_dec_pct = dev.decoder_utilization().ok().map(|u| u.utilization as f64);
        }
        if let Ok(util) = dev.utilization_rates() {
            if snap.gpu_usage_pct.is_none() {
                snap.gpu_usage_pct = Some(util.gpu as f64);
            }
            if snap.gpu_memory_ctrl_pct.is_none() {
                snap.gpu_memory_ctrl_pct = Some(util.memory as f64);
            }
        }
        if let Ok(mem) = dev.memory_info() {
            if snap.vram_used_gb.is_none() {
                snap.vram_used_gb = Some(mem.used as f64 / GIB);
            }
            if snap.vram_total_gb.is_none() {
                snap.vram_total_gb = Some(mem.total as f64 / GIB);
            }
        }
    }
}
