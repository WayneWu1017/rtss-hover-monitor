use serde::Serialize;

/// A single fan/tachometer reading.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FanReading {
    pub label: String,
    pub rpm: f64,
}

/// Per-drive activity and capacity statistics.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskDriveStat {
    pub letter: String,
    pub active_pct: Option<f64>,
    pub read_mb_s: Option<f64>,
    pub write_mb_s: Option<f64>,
    pub free_gb: Option<f64>,
    pub total_gb: Option<f64>,
}

/// Unified hardware telemetry snapshot emitted to the frontend.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySnapshot {
    pub provider: String,
    pub provider_detail: String,
    pub gpu_name: Option<String>,
    pub cpu_name: Option<String>,
    pub fps_text: Option<String>,

    pub gpu_clock_mhz: Option<f64>,
    pub cpu_clock_mhz: Option<f64>,
    pub gpu_temp_c: Option<f64>,
    pub cpu_temp_c: Option<f64>,
    pub gpu_power_w: Option<f64>,
    pub cpu_power_w: Option<f64>,
    pub total_power_w: Option<f64>,

    pub gpu_usage_pct: Option<f64>,
    pub cpu_usage_pct: Option<f64>,
    pub cpu_max_thread_pct: Option<f64>,
    pub gpu_memory_ctrl_pct: Option<f64>,

    pub vram_used_gb: Option<f64>,
    pub vram_total_gb: Option<f64>,
    pub ram_used_gb: Option<f64>,
    pub ram_total_gb: Option<f64>,

    pub gpu_fan_pct: Option<f64>,
    pub gpu_fan_rpm: Option<f64>,
    pub gpu_enc_pct: Option<f64>,
    pub gpu_dec_pct: Option<f64>,
    pub fan_source: Option<String>,
    pub fans: Vec<FanReading>,
    pub disks: Vec<DiskDriveStat>,
    pub net_down_mb_s: Option<f64>,
    pub net_up_mb_s: Option<f64>,
    pub uptime_secs: Option<u64>,
}

/// Compacts a verbose CPU brand string (e.g. "AMD Ryzen 7 9700X 8-Core Processor" -> "R7 9700X").
pub fn compact_cpu_name(raw: &str) -> String {
    let mut s = raw
        .replace("AMD ", "")
        .replace("Intel(R) Core(TM) ", "")
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("Processor", "")
        .trim()
        .to_string();

    if let Some(idx) = s.find("-Core") {
        let prefix = s[..idx].trim();
        let trimmed = prefix
            .rsplit_once(' ')
            .filter(|(_, tail)| tail.chars().all(|c| c.is_ascii_digit()))
            .map(|(head, _)| head)
            .unwrap_or(prefix);
        s = trimmed.to_string();
    }

    s = s.replace("Ryzen ", "R");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Compacts an NVIDIA GPU name (e.g. "NVIDIA GeForce RTX 5060 Ti" -> "RTX 5060 Ti").
pub fn compact_gpu_name(raw: &str) -> String {
    raw.replace("NVIDIA GeForce ", "")
        .replace("NVIDIA ", "")
        .trim()
        .to_string()
}
