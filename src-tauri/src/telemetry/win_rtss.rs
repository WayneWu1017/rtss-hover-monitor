use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ,
};

use super::types::TelemetrySnapshot;

const RTSS_SIGNATURE: u32 = 0x5254_5353; // 'RTSS'
const EX2_OFFSET: usize = 256 + 256 + 4096 + 262_144;

fn layer_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<L(\d+)>").unwrap())
}

fn tag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<[^>]*>").unwrap())
}

fn number_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"-?\d+(?:\.\d+)?").unwrap())
}

/// Attempts to read telemetry from RTSSSharedMemoryV2 (OverlayEditor slot).
pub fn read() -> Option<TelemetrySnapshot> {
    let name: Vec<u16> = "RTSSSharedMemoryV2\0".encode_utf16().collect();
    let handle = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr()) };
    if handle.is_null() {
        return None;
    }

    let view = unsafe { MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0) };
    if view.Value.is_null() {
        unsafe { CloseHandle(handle) };
        return None;
    }

    let base = view.Value as *const u8;
    let result = unsafe { parse_shared_memory(base) };

    unsafe {
        UnmapViewOfFile(view);
        CloseHandle(handle);
    }
    result
}

unsafe fn read_u32(ptr: *const u8, offset: usize) -> u32 {
    std::ptr::read_unaligned(ptr.add(offset) as *const u32)
}

unsafe fn read_cstr_lossy(ptr: *const u8, max_len: usize) -> String {
    let slice = std::slice::from_raw_parts(ptr, max_len);
    let len = slice.iter().position(|&b| b == 0).unwrap_or(max_len);
    String::from_utf8_lossy(&slice[..len]).into_owned()
}

unsafe fn parse_shared_memory(base: *const u8) -> Option<TelemetrySnapshot> {
    if read_u32(base, 0) != RTSS_SIGNATURE {
        return None;
    }

    let osd_entry_size = read_u32(base, 20) as usize;
    let osd_arr_offset = read_u32(base, 24) as usize;
    let osd_arr_size = read_u32(base, 28) as usize;

    if osd_entry_size < 512 || osd_arr_size == 0 || osd_arr_size > 64 {
        return None;
    }

    for i in 0..osd_arr_size {
        let slot = base.add(osd_arr_offset + i * osd_entry_size);
        let owner = read_cstr_lossy(slot.add(256), 256);
        if !owner.eq_ignore_ascii_case("RTSSOverlayEditor") {
            continue;
        }

        let text = if osd_entry_size >= EX2_OFFSET + 32_768 {
            let ex2 = read_cstr_lossy(slot.add(EX2_OFFSET), 32_768);
            if !ex2.is_empty() {
                ex2
            } else {
                read_fallback_text(slot)
            }
        } else {
            read_fallback_text(slot)
        };

        if !text.trim().is_empty() {
            return parse_overlay_editor(&text);
        }
    }

    None
}

unsafe fn read_fallback_text(slot: *const u8) -> String {
    let ex = read_cstr_lossy(slot.add(512), 4096);
    if !ex.is_empty() {
        ex
    } else {
        read_cstr_lossy(slot, 256)
    }
}

fn parse_overlay_editor(raw: &str) -> Option<TelemetrySnapshot> {
    let mut layers: HashMap<i32, String> = HashMap::new();
    let matches: Vec<_> = layer_regex().captures_iter(raw).collect();
    for (idx, cap) in matches.iter().enumerate() {
        let Some(m) = cap.get(0) else { continue };
        let Ok(id) = cap[1].parse::<i32>() else { continue };
        let start = m.end();
        let end = matches
            .get(idx + 1)
            .and_then(|next| next.get(0))
            .map(|nm| nm.start())
            .unwrap_or(raw.len());
        let segment = &raw[start..end];
        let segment = segment.split("<P=").next().unwrap_or(segment);
        let clean = tag_regex().replace_all(segment, "").trim().to_string();
        layers.insert(id, clean);
    }

    // Compact 37-layer LLM_Monitor.ovl: GPU name in L2, CPU name in L3, no L37.
    if !layers.contains_key(&37) {
        if let (Some(gpu), Some(cpu)) = (layers.get(&2), layers.get(&3)) {
            if !gpu.is_empty()
                && !cpu.is_empty()
                && !gpu.starts_with("Direct3D")
                && !gpu.starts_with("OpenGL")
                && !gpu.starts_with("Vulkan")
            {
                return Some(map_layers(
                    &layers, 1, 2, 3, 5, 7, 10, 12, 15, 17, 20, 22, 24, 27, 28, 29, 30, 32, 34,
                ));
            }
        }
    }

    // Legacy 40-layer LLM_Monitor.ovl or RTSS mini.ovl: GPU name in L25, CPU name in L26.
    if let (Some(gpu), Some(cpu)) = (layers.get(&25), layers.get(&26)) {
        if !gpu.is_empty() && !cpu.is_empty() {
            return Some(map_layers(
                &layers, 3, 25, 26, 6, 8, 13, 19, 14, 20, 15, 21, 32, 28, 29, 30, 31, 35, 37,
            ));
        }
    }

    None
}

#[allow(clippy::too_many_arguments)]
fn map_layers(
    layers: &HashMap<i32, String>,
    fps: i32,
    gpu_name: i32,
    cpu_name: i32,
    gpu_clock: i32,
    cpu_clock: i32,
    gpu_temp: i32,
    cpu_temp: i32,
    gpu_power: i32,
    cpu_power: i32,
    gpu_usage: i32,
    cpu_usage: i32,
    cpu_max: i32,
    vram_used: i32,
    vram_total: i32,
    ram_used: i32,
    ram_total: i32,
    mc: i32,
    total_power: i32,
) -> TelemetrySnapshot {
    let gp = parse_num(layers.get(&gpu_power));
    let cp = parse_num(layers.get(&cpu_power));
    let tp = parse_num(layers.get(&total_power)).or_else(|| gp.zip(cp).map(|(g, c)| g + c));

    TelemetrySnapshot {
        provider: "rtss".to_string(),
        provider_detail: "RTSS OverlayEditor".to_string(),
        fps_text: layers.get(&fps).filter(|s| !s.is_empty()).cloned(),
        gpu_name: layers.get(&gpu_name).cloned(),
        cpu_name: layers.get(&cpu_name).cloned(),
        gpu_clock_mhz: parse_num(layers.get(&gpu_clock)),
        cpu_clock_mhz: parse_num(layers.get(&cpu_clock)),
        gpu_temp_c: parse_num(layers.get(&gpu_temp)),
        cpu_temp_c: parse_num(layers.get(&cpu_temp)),
        gpu_power_w: gp,
        cpu_power_w: cp,
        total_power_w: tp,
        gpu_usage_pct: parse_num(layers.get(&gpu_usage)),
        cpu_usage_pct: parse_num(layers.get(&cpu_usage)),
        cpu_max_thread_pct: parse_num(layers.get(&cpu_max)),
        vram_used_gb: parse_num(layers.get(&vram_used)),
        vram_total_gb: parse_num(layers.get(&vram_total)),
        ram_used_gb: parse_num(layers.get(&ram_used)),
        ram_total_gb: parse_num(layers.get(&ram_total)),
        gpu_memory_ctrl_pct: parse_num(layers.get(&mc)),
        ..Default::default()
    }
}

fn parse_num(text: Option<&String>) -> Option<f64> {
    let t = text?;
    let m = number_regex().find(t)?;
    m.as_str().parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_37_layer_layout() {
        let sample = "<P=0,0><L0> <P=0,0><L1><FR> FPS<P=-6,0><L2>RTX 5060 Ti<P=-16,0><L3>R7 9700X<P=-6,-1><L5>495<P=-16,-1><L7>5440<P=-6,-2><L10>30<P=-16,-2><L12>61<P=-6,-3><L15>8.3<P=-16,-3><L17>53.2<P=-6,-4><L20>6<P=-16,-4><L22>14<P=-23,-4><L24>62<P=-6,-5><L27>14.8<P=-11,-5><L28> /16G<P=-16,-5><L29>80.9<P=-21,-5><L30> /96G<P=-6,-6><L32>13<P=-16,-6><L34>62<P=0,-7><L36> ";
        let snap = parse_overlay_editor(sample).expect("37-layer should parse");
        assert_eq!(snap.gpu_name.as_deref(), Some("RTX 5060 Ti"));
        assert_eq!(snap.cpu_name.as_deref(), Some("R7 9700X"));
        assert_eq!(snap.gpu_temp_c, Some(30.0));
        assert_eq!(snap.cpu_temp_c, Some(61.0));
        assert_eq!(snap.gpu_power_w, Some(8.3));
        assert_eq!(snap.cpu_power_w, Some(53.2));
        assert_eq!(snap.total_power_w, Some(62.0));
    }
}
