use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use super::types::{compact_cpu_name, TelemetrySnapshot};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

#[derive(Clone, Copy)]
struct CpuTicks {
    idle: u64,
    total: u64,
}

/// Native Linux hardware reader (/proc/stat, /proc/meminfo, hwmon, powercap).
pub struct LinuxReader {
    cpu_name: String,
    prev_ticks: Option<Vec<CpuTicks>>,
    prev_energy_uj: Option<(u64, Instant)>,
    last_cpu_power_w: Option<f64>,
}

impl LinuxReader {
    pub fn new() -> Self {
        Self {
            cpu_name: read_cpu_name(),
            prev_ticks: read_proc_stat(),
            prev_energy_uj: None,
            last_cpu_power_w: None,
        }
    }

    pub fn fill(&mut self, snap: &mut TelemetrySnapshot) {
        snap.provider = "linux".to_string();
        snap.provider_detail = "Linux (hwmon + NVML)".to_string();
        snap.cpu_name = Some(self.cpu_name.clone());

        read_meminfo(snap);
        self.read_cpu_usage(snap);
        snap.cpu_clock_mhz = read_cpu_freq_mhz();
        snap.cpu_temp_c = read_cpu_temp_hwmon();
        snap.cpu_power_w = self.read_cpu_power();
    }

    fn read_cpu_usage(&mut self, snap: &mut TelemetrySnapshot) {
        let Some(curr) = read_proc_stat() else {
            return;
        };
        if let Some(ref prev) = self.prev_ticks {
            if prev.len() == curr.len() && !curr.is_empty() {
                let mut sum = 0.0;
                let mut max_core = 0.0;
                for (a, b) in prev.iter().zip(curr.iter()) {
                    let dt = b.total.saturating_sub(a.total) as f64;
                    let di = b.idle.saturating_sub(a.idle) as f64;
                    let busy = if dt > 0.0 {
                        ((1.0 - di / dt) * 100.0).clamp(0.0, 100.0)
                    } else {
                        0.0
                    };
                    sum += busy;
                    if busy > max_core {
                        max_core = busy;
                    }
                }
                snap.cpu_usage_pct = Some(sum / curr.len() as f64);
                snap.cpu_max_thread_pct = Some(max_core);
            }
        }
        self.prev_ticks = Some(curr);
    }

    fn read_cpu_power(&mut self) -> Option<f64> {
        if let Some(w) = read_hwmon_power_w() {
            return Some(w);
        }
        let uj = read_rapl_energy_uj()?;
        let now = Instant::now();
        if let Some((prev_uj, prev_t)) = self.prev_energy_uj {
            let dt = now.duration_since(prev_t).as_secs_f64();
            if dt > 0.1 && uj >= prev_uj {
                self.last_cpu_power_w = Some((uj - prev_uj) as f64 / 1_000_000.0 / dt);
                self.prev_energy_uj = Some((uj, now));
            }
        } else {
            self.prev_energy_uj = Some((uj, now));
        }
        self.last_cpu_power_w
    }
}

fn read_cpu_name() -> String {
    if let Ok(content) = fs::read_to_string("/proc/cpuinfo") {
        for line in content.lines() {
            if let Some(val) = line.strip_prefix("model name") {
                if let Some((_, name)) = val.split_once(':') {
                    return compact_cpu_name(name.trim());
                }
            }
        }
    }
    "CPU".to_string()
}

fn read_meminfo(snap: &mut TelemetrySnapshot) {
    let Ok(content) = fs::read_to_string("/proc/meminfo") else {
        return;
    };
    let mut total_kb: Option<u64> = None;
    let mut avail_kb: Option<u64> = None;
    for line in content.lines() {
        if line.starts_with("MemTotal:") {
            total_kb = line.split_whitespace().nth(1).and_then(|v| v.parse().ok());
        } else if line.starts_with("MemAvailable:") {
            avail_kb = line.split_whitespace().nth(1).and_then(|v| v.parse().ok());
        }
    }
    if let Some(t) = total_kb {
        snap.ram_total_gb = Some((t as f64 * 1024.0) / GIB);
        if let Some(a) = avail_kb {
            snap.ram_used_gb = Some((t.saturating_sub(a) as f64 * 1024.0) / GIB);
        }
    }
}

fn read_proc_stat() -> Option<Vec<CpuTicks>> {
    let content = fs::read_to_string("/proc/stat").ok()?;
    let mut cores = Vec::new();
    for line in content.lines() {
        if !line.starts_with("cpu") || line.starts_with("cpu ") {
            continue;
        }
        let nums: Vec<u64> = line
            .split_whitespace()
            .skip(1)
            .filter_map(|v| v.parse::<u64>().ok())
            .collect();
        if nums.len() >= 4 {
            let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
            let total: u64 = nums.iter().sum();
            cores.push(CpuTicks { idle, total });
        }
    }
    Some(cores)
}

fn read_cpu_freq_mhz() -> Option<f64> {
    let khz: f64 = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
        .ok()?
        .trim()
        .parse()
        .ok()?;
    Some(khz / 1000.0)
}

fn read_cpu_temp_hwmon() -> Option<f64> {
    let entries = fs::read_dir("/sys/class/hwmon").ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        let name = fs::read_to_string(dir.join("name")).unwrap_or_default();
        let name = name.trim();
        if matches!(name, "k10temp" | "zenpower" | "coretemp") {
            if let Ok(raw) = fs::read_to_string(dir.join("temp1_input")) {
                if let Ok(millideg) = raw.trim().parse::<f64>() {
                    return Some(millideg / 1000.0);
                }
            }
        }
    }
    None
}

fn read_hwmon_power_w() -> Option<f64> {
    let entries = fs::read_dir("/sys/class/hwmon").ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        let name = fs::read_to_string(dir.join("name")).unwrap_or_default();
        if matches!(name.trim(), "amd_energy" | "zenpower" | "zenergy") {
            for idx in 1..=8 {
                let p = dir.join(format!("power{idx}_input"));
                if let Ok(raw) = fs::read_to_string(p) {
                    if let Ok(microwatts) = raw.trim().parse::<f64>() {
                        return Some(microwatts / 1_000_000.0);
                    }
                }
            }
        }
    }
    None
}

fn read_rapl_energy_uj() -> Option<u64> {
    let path = PathBuf::from("/sys/class/powercap/intel-rapl/intel-rapl:0/energy_uj");
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}
