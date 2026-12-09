use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ,
};

use super::types::{FanReading, TelemetrySnapshot};

const HWINFO_SIGNATURE: u32 = 0x5369_5748; // 'HWSi' (HWiNFO SM2)
const SENSOR_TYPE_FAN: u32 = 3;
const SM2_HEADER_SIZE: usize = 44;
const SM2_MIN_READING_SIZE: u32 = 292;
const SM2_MAX_READING_SIZE: u32 = 4096;
const SM2_MAX_READINGS: u32 = 4096;
const SM2_MAX_VIEW: usize = 16 * 1024 * 1024;

const LHM_HOST: &str = "127.0.0.1:8085";
const LHM_REQUEST: &str =
    "GET /data.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
const LHM_CONNECT_TIMEOUT: Duration = Duration::from_millis(40);
const LHM_READ_TIMEOUT: Duration = Duration::from_millis(50);
const LHM_RETRY_AFTER: Duration = Duration::from_secs(5);
const LHM_MAX_BODY: usize = 1 << 20;
/// Maximum number of non-GPU fans surfaced in the UI.
const MAX_UI_FANS: usize = 8;

/// Optional fan source: HWiNFO shared memory (SM2) first, then LibreHardwareMonitor HTTP JSON.
pub struct WinSensorReader {
    last_lhm_miss: Option<Instant>,
}

impl WinSensorReader {
    pub fn new() -> Self {
        Self {
            last_lhm_miss: None,
        }
    }

    /// Fills `snap.fans`, `snap.fan_source`, and `snap.gpu_fan_rpm` when a source is running.
    pub fn fill(&mut self, snap: &mut TelemetrySnapshot) {
        if let Some((fans, gpu_fan_rpm)) = read_hwinfo_sm2() {
            if !fans.is_empty() || gpu_fan_rpm.is_some() {
                snap.fans = fans.into_iter().take(MAX_UI_FANS).collect();
                snap.fan_source = Some("HWiNFO".to_string());
                if snap.gpu_fan_rpm.is_none() {
                    snap.gpu_fan_rpm = gpu_fan_rpm;
                }
                return;
            }
        }

        if let Some(last) = self.last_lhm_miss {
            if last.elapsed() < LHM_RETRY_AFTER {
                return;
            }
        }

        match read_lhm_json() {
            Some((fans, gpu_fan_rpm)) => {
                if !fans.is_empty() || gpu_fan_rpm.is_some() {
                    snap.fans = fans.into_iter().take(MAX_UI_FANS).collect();
                    snap.fan_source = Some("LHM".to_string());
                    if snap.gpu_fan_rpm.is_none() {
                        snap.gpu_fan_rpm = gpu_fan_rpm;
                    }
                    self.last_lhm_miss = None;
                    return;
                }
            }
            None => self.last_lhm_miss = Some(Instant::now()),
        }
    }
}

fn open_hwinfo_mapping() -> Option<HANDLE> {
    for name in ["Global\\HWiNFO_SENS_SM2\0", "HWiNFO_SENS_SM2\0"] {
        let wide: Vec<u16> = name.encode_utf16().collect();
        let handle = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr()) };
        if !handle.is_null() {
            return Some(handle);
        }
    }
    None
}

fn read_hwinfo_sm2() -> Option<(Vec<FanReading>, Option<f64>)> {
    let handle = open_hwinfo_mapping()?;

    let view = unsafe { MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0) };
    if view.Value.is_null() {
        unsafe { CloseHandle(handle) };
        return None;
    }

    let base = view.Value as *const u8;
    let result = unsafe {
        let signature = read_u32(base, 0);
        if signature != HWINFO_SIGNATURE {
            None
        } else {
            let reading_offset = read_u32(base, 32) as usize;
            let reading_size = read_u32(base, 36);
            let reading_count = read_u32(base, 40);
            if !(SM2_MIN_READING_SIZE..=SM2_MAX_READING_SIZE).contains(&reading_size)
                || reading_count > SM2_MAX_READINGS
            {
                None
            } else {
                let total = reading_offset.checked_add(
                    (reading_size as usize).saturating_mul(reading_count as usize),
                );
                match total {
                    Some(len) if len <= SM2_MAX_VIEW => {
                        let bytes = std::slice::from_raw_parts(base, len);
                        parse_hwinfo_sm2(bytes)
                    }
                    _ => None,
                }
            }
        }
    };

    unsafe {
        UnmapViewOfFile(view);
        CloseHandle(handle);
    }
    result
}

unsafe fn read_u32(ptr: *const u8, offset: usize) -> u32 {
    std::ptr::read_unaligned(ptr.add(offset) as *const u32)
}

/// Pure HWiNFO SM2 shared-memory parser (testable without a live HWiNFO instance).
pub(crate) fn parse_hwinfo_sm2(bytes: &[u8]) -> Option<(Vec<FanReading>, Option<f64>)> {
    if bytes.len() < SM2_HEADER_SIZE {
        return None;
    }
    let le_u32 = |off: usize| -> u32 {
        u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    };
    let le_f64 = |off: usize| -> f64 {
        let mut buf = [0u8; 8];
        buf.copy_from_slice(&bytes[off..off + 8]);
        f64::from_le_bytes(buf)
    };

    if le_u32(0) != HWINFO_SIGNATURE {
        return None;
    }

    let reading_offset = le_u32(32) as usize;
    let reading_size = le_u32(36);
    let reading_count = le_u32(40);

    if reading_size < SM2_MIN_READING_SIZE || reading_size > SM2_MAX_READING_SIZE {
        return None;
    }
    if reading_count > SM2_MAX_READINGS {
        return None;
    }

    let total = reading_offset.checked_add(
        (reading_size as usize)
            .checked_mul(reading_count as usize)
            .unwrap_or(usize::MAX),
    )?;
    if total > bytes.len() {
        return None;
    }

    let reading_size = reading_size as usize;
    let mut fans: Vec<FanReading> = Vec::new();
    let mut gpu_fan_rpm: Option<f64> = None;

    for i in 0..reading_count as usize {
        let base = reading_offset + i * reading_size;
        let t_reading = le_u32(base);
        if t_reading != SENSOR_TYPE_FAN {
            continue;
        }

        let value = le_f64(base + 284);
        if !value.is_finite() || value <= 0.0 || value >= 20_000.0 {
            continue;
        }

        let label_orig = read_cstr_lossy(&bytes[base + 12..base + 140]);
        let label_user = read_cstr_lossy(&bytes[base + 140..base + 268]);
        let label = if label_user.is_empty() {
            label_orig
        } else {
            label_user
        };

        if label.to_lowercase().contains("gpu") {
            if gpu_fan_rpm.is_none() {
                gpu_fan_rpm = Some(value);
            }
            continue;
        }

        fans.push(FanReading {
            label: normalize_fan_label(&label),
            rpm: value,
        });
    }

    Some((fans, gpu_fan_rpm))
}

fn read_cstr_lossy(slice: &[u8]) -> String {
    let len = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..len]).trim().to_string()
}

/// Compacts a raw fan label: "CPU Fan" -> "CPU", "CPU_OPT" -> "CPU2",
/// "System Fan 1"/"Chassis 1"/"CHA_FAN1" -> "Sys1", "Pump" -> "Pump".
fn normalize_fan_label(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    let digits: String = lower
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let num: u32 = digits.parse().unwrap_or(0);

    if lower.contains("pump") || lower.contains("aio") {
        return "Pump".to_string();
    }
    if lower.contains("cpu") {
        if lower.contains("opt") {
            return format!("CPU{}", num.max(1) + 1);
        }
        if num >= 2 {
            return format!("CPU{}", num);
        }
        return "CPU".to_string();
    }
    if lower.contains("sys")
        || lower.contains("chassis")
        || lower.contains("cha")
        || lower.contains("case")
        || lower.contains("exhaust")
    {
        return format!("Sys{}", num.max(1));
    }

    trimmed.chars().take(8).collect()
}

fn read_lhm_json() -> Option<(Vec<FanReading>, Option<f64>)> {
    let addr = LHM_HOST.parse::<std::net::SocketAddr>().ok()?;
    let mut stream = TcpStream::connect_timeout(&addr, LHM_CONNECT_TIMEOUT).ok()?;
    stream.set_read_timeout(Some(LHM_READ_TIMEOUT)).ok()?;
    stream
        .set_write_timeout(Some(LHM_CONNECT_TIMEOUT))
        .ok()?;
    stream.write_all(LHM_REQUEST.as_bytes()).ok()?;

    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() >= LHM_MAX_BODY {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    if buf.is_empty() {
        return None;
    }

    let body = match std::str::from_utf8(&buf) {
        Ok(s) => s.to_string(),
        Err(_) => String::from_utf8_lossy(&buf).into_owned(),
    };
    let json = match body.find("\r\n\r\n") {
        Some(idx) => &body[idx + 4..],
        None => &body,
    };
    Some(parse_lhm_json(json))
}

/// Pure LibreHardwareMonitor `/data.json` parser (testable without a live LHM instance).
pub(crate) fn parse_lhm_json(json_str: &str) -> (Vec<FanReading>, Option<f64>) {
    let value: serde_json::Value = match serde_json::from_str(json_str) {
        Ok(v) => v,
        Err(_) => return (Vec::new(), None),
    };

    let mut fans: Vec<FanReading> = Vec::new();
    let mut gpu_fan_rpm: Option<f64> = None;
    walk_lhm(&value, false, &mut fans, &mut gpu_fan_rpm);
    fans.truncate(MAX_UI_FANS);
    (fans, gpu_fan_rpm)
}

fn is_gpu_title(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("gpu") || lower.contains("nvidia") || lower.contains("geforce")
        || lower.contains("radeon")
}

fn parse_rpm(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if !trimmed.ends_with("RPM") {
        return None;
    }
    let cleaned = trimmed.replace(',', "").replace("RPM", "").trim().to_string();
    let rpm: f64 = cleaned.parse().ok()?;
    if rpm.is_finite() && rpm > 0.0 && rpm < 20_000.0 {
        Some(rpm)
    } else {
        None
    }
}

fn node_title(obj: &serde_json::Map<String, serde_json::Value>) -> String {
    for key in ["Name", "Text", "Title"] {
        if let Some(serde_json::Value::String(s)) = obj.get(key) {
            if !s.trim().is_empty() {
                return s.clone();
            }
        }
    }
    String::new()
}

fn walk_lhm(
    value: &serde_json::Value,
    in_gpu: bool,
    fans: &mut Vec<FanReading>,
    gpu_fan_rpm: &mut Option<f64>,
) {
    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                walk_lhm(item, in_gpu, fans, gpu_fan_rpm);
            }
        }
        serde_json::Value::Object(obj) => {
            let title = node_title(obj);
            let gpu_ctx = in_gpu || is_gpu_title(&title);

            let type_is_fan = obj
                .get("Type")
                .and_then(|t| t.as_str())
                .map(|t| t.eq_ignore_ascii_case("fan"))
                .unwrap_or(false);
            let has_text = obj.contains_key("Text");

            if let Some(serde_json::Value::String(raw)) = obj.get("Value") {
                if has_text || type_is_fan {
                    if let Some(rpm) = parse_rpm(raw) {
                        if gpu_ctx {
                            if gpu_fan_rpm.is_none() {
                                *gpu_fan_rpm = Some(rpm);
                            }
                        } else if fans.len() < MAX_UI_FANS {
                            let label = if title.is_empty() {
                                "Fan".to_string()
                            } else {
                                normalize_fan_label(&title)
                            };
                            fans.push(FanReading { label, rpm });
                        }
                    }
                }
            }

            for child in obj.values() {
                walk_lhm(child, gpu_ctx, fans, gpu_fan_rpm);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READING_SIZE: usize = 292;

    fn build_sm2(entries: &[(u32, &str, &str, f64)]) -> Vec<u8> {
        let mut buf = vec![0u8; SM2_HEADER_SIZE + READING_SIZE * entries.len()];
        buf[0..4].copy_from_slice(&HWINFO_SIGNATURE.to_le_bytes());
        buf[32..36].copy_from_slice(&(SM2_HEADER_SIZE as u32).to_le_bytes());
        buf[36..40].copy_from_slice(&(READING_SIZE as u32).to_le_bytes());
        buf[40..44].copy_from_slice(&(entries.len() as u32).to_le_bytes());
        for (i, (t, orig, user, value)) in entries.iter().enumerate() {
            let base = SM2_HEADER_SIZE + i * READING_SIZE;
            buf[base..base + 4].copy_from_slice(&t.to_le_bytes());
            buf[base + 12..base + 12 + orig.len()].copy_from_slice(orig.as_bytes());
            if !user.is_empty() {
                buf[base + 140..base + 140 + user.len()].copy_from_slice(user.as_bytes());
            }
            buf[base + 284..base + 292].copy_from_slice(&value.to_le_bytes());
        }
        buf
    }

    #[test]
    fn test_parse_hwinfo_sm2_rejects_invalid_and_truncated() {
        assert!(parse_hwinfo_sm2(&[]).is_none());
        assert!(parse_hwinfo_sm2(&[0u8; 4]).is_none());

        let valid = build_sm2(&[(3, "CPU Fan", "", 850.0)]);
        assert!(parse_hwinfo_sm2(&valid).is_some());

        // Wrong signature.
        let mut bad_sig = valid.clone();
        bad_sig[0..4].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        assert!(parse_hwinfo_sm2(&bad_sig).is_none());

        // Truncated reading area.
        let truncated = valid[..valid.len() - 8].to_vec();
        assert!(parse_hwinfo_sm2(&truncated).is_none());

        // Reading size out of range.
        let mut bad_size = valid.clone();
        bad_size[36..40].copy_from_slice(&100u32.to_le_bytes());
        assert!(parse_hwinfo_sm2(&bad_size).is_none());

        // Reading count way too large.
        let mut bad_count = valid.clone();
        bad_count[40..44].copy_from_slice(&100_000u32.to_le_bytes());
        assert!(parse_hwinfo_sm2(&bad_count).is_none());
    }

    #[test]
    fn test_parse_hwinfo_sm2_extracts_cpu_chassis_and_gpu_rpm() {
        let bytes = build_sm2(&[
            (3, "CPU Fan", "", 850.0),
            (3, "Chassis 1", "", 1200.5),
            (3, "GPU Fan", "", 2100.0),
            (1, "CPU Package", "", 55.0),
            (3, "CPU_OPT", "", 0.0),
            (3, "CHA_FAN1", "", 950.0),
        ]);

        let (fans, gpu) = parse_hwinfo_sm2(&bytes).expect("valid sm2");
        assert_eq!(fans.len(), 3);
        assert_eq!(fans[0].label, "CPU");
        assert_eq!(fans[0].rpm, 850.0);
        assert_eq!(fans[1].label, "Sys1");
        assert_eq!(fans[1].rpm, 1200.5);
        assert_eq!(fans[2].label, "Sys1");
        assert_eq!(fans[2].rpm, 950.0);
        assert_eq!(gpu, Some(2100.0));
    }

    #[test]
    fn test_parse_lhm_json_extracts_fans_and_ignores_non_fans() {
        let json = r#"[
            {"Type":"computer","Text":"Computer","Value":"PC"},
            {"Type":"sensor","Parent":0,"Name":"CPU Fan","Text":"CPU Fan","Value":"1,180 RPM"},
            {"Type":"sensor","Parent":0,"Name":"CPU Core #1","Text":"CPU Core #1","Value":"45.5 \u00b0C"},
            {"Type":"sensor","Parent":0,"Name":"Case Fan","Text":"Case Fan","Value":"890 RPM"},
            {"Type":"sensor","Parent":0,"Name":"Water Flow","Text":"Water Flow","Value":"1.2 L/h"},
            {"Type":"gpu","Text":"NVIDIA GeForce RTX 5060 Ti","Value":"GPU"},
            {"Type":"sensor","Parent":5,"Name":"GPU Fan","Text":"GPU Fan","Value":"1450 RPM"},
            {"Type":"sensor","Parent":5,"Name":"GPU Core","Text":"GPU Core","Value":"61 \u00b0C"}
        ]"#;

        let (fans, gpu) = parse_lhm_json(json);
        assert_eq!(fans.len(), 2);
        assert_eq!(fans[0].label, "CPU");
        assert_eq!(fans[0].rpm, 1180.0);
        assert_eq!(fans[1].label, "Sys1");
        assert_eq!(fans[1].rpm, 890.0);
        assert_eq!(gpu, Some(1450.0));
    }

    #[test]
    fn test_parse_lhm_json_extracts_up_to_8_fans() {
        let json = r#"[
            {"Type":"sensor","Name":"Fan #1","Text":"Fan #1","Value":"800 RPM"},
            {"Type":"sensor","Name":"Fan #2","Text":"Fan #2","Value":"850 RPM"},
            {"Type":"sensor","Name":"Fan #3","Text":"Fan #3","Value":"900 RPM"},
            {"Type":"sensor","Name":"Fan #4","Text":"Fan #4","Value":"950 RPM"},
            {"Type":"sensor","Name":"Fan #5","Text":"Fan #5","Value":"1000 RPM"},
            {"Type":"sensor","Name":"Fan #6","Text":"Fan #6","Value":"1050 RPM"},
            {"Type":"sensor","Name":"Fan #7","Text":"Fan #7","Value":"1100 RPM"},
            {"Type":"sensor","Name":"Fan #8","Text":"Fan #8","Value":"1150 RPM"},
            {"Type":"sensor","Name":"Fan #9","Text":"Fan #9","Value":"1200 RPM"}
        ]"#;
        let (fans, _) = parse_lhm_json(json);
        assert_eq!(fans.len(), 8);
    }
}
