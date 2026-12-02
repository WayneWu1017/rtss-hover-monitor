use std::mem::size_of;
use std::time::Instant;

use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

use super::types::{DiskDriveStat, TelemetrySnapshot};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const MB: f64 = 1_048_576.0;
/// PDH returns this status when the caller asks for the required buffer size first.
const PDH_MORE_DATA: u32 = 0x8000_07D2;
/// Maximum number of drives surfaced in the UI.
const MAX_UI_DRIVES: usize = 2;
/// Safety cap while walking the interface table.
const MAX_INTERFACES: usize = 256;
/// MediaConnectStateConnected.
const MEDIA_CONNECTED: u32 = 1;
/// IF_TYPE_SOFTWARE_LOOPBACK.
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
/// InterfaceAndOperStatusFlags bit 0: HardwareInterface.
const HARDWARE_INTERFACE_BIT: u8 = 0x01;

const COUNTER_PATHS: [&str; 3] = [
    "\\LogicalDisk(*)\\% Disk Time",
    "\\LogicalDisk(*)\\Disk Read Bytes/sec",
    "\\LogicalDisk(*)\\Disk Write Bytes/sec",
];

/// One PDH counter handle plus its formatted value array buffer.
struct PdhCounter {
    handle: isize,
    buf: Vec<u64>,
    item_count: usize,
}

impl PdhCounter {
    fn new() -> Self {
        Self {
            handle: 0,
            buf: Vec::new(),
            item_count: 0,
        }
    }

    /// Formats the counter into `buf`, clearing the buffer when the counter is unavailable.
    unsafe fn collect(&mut self) {
        let mut buf_size: u32 = 0;
        let mut item_count: u32 = 0;
        let status = PdhGetFormattedCounterArrayW(
            self.handle,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut item_count,
            std::ptr::null_mut(),
        );
        if status != PDH_MORE_DATA || buf_size == 0 {
            self.buf.clear();
            self.item_count = 0;
            return;
        }

        self.buf = vec![0u64; (buf_size as usize).div_ceil(size_of::<u64>())];
        let status = PdhGetFormattedCounterArrayW(
            self.handle,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut item_count,
            self.buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W,
        );
        if status != 0 {
            self.buf.clear();
            self.item_count = 0;
        } else {
            self.item_count = item_count as usize;
        }
    }

    fn items(&self) -> &[PDH_FMT_COUNTERVALUE_ITEM_W] {
        let max_items =
            (self.buf.len() * size_of::<u64>()) / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let count = self.item_count.min(max_items);
        if count == 0 {
            return &[];
        }
        // SAFETY: `buf` is 8-byte aligned and holds `count` formatted PDH items at the front.
        unsafe {
            std::slice::from_raw_parts(
                self.buf.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W,
                count,
            )
        }
    }

    /// Counter value for `letter`, divided by `divisor`; `clamp_100` caps percentages at 100.
    fn value_for(&self, letter: &str, divisor: f64, clamp_100: bool) -> Option<f64> {
        let target = letter.to_ascii_uppercase();
        for item in self.items() {
            if instance_name(item).to_ascii_uppercase() != target {
                continue;
            }
            if item.FmtValue.CStatus != 0 {
                return None;
            }
            // SAFETY: PDH_FMT_DOUBLE was requested, so the double arm is the active one.
            let raw = unsafe { item.FmtValue.Anonymous.doubleValue };
            if !raw.is_finite() {
                return None;
            }
            let value = raw / divisor;
            return Some(if clamp_100 {
                value.clamp(0.0, 100.0)
            } else {
                value.max(0.0)
            });
        }
        None
    }

    fn instances(&self) -> Vec<String> {
        self.items().iter().map(instance_name).collect()
    }
}

/// Windows disk I/O (PDH), free space, network throughput and uptime reader (no admin required).
pub struct WinIoReader {
    query: isize,
    counters: [PdhCounter; 3],
    prev_net: Option<(u64, u64, Instant)>,
}

unsafe impl Send for WinIoReader {}

impl WinIoReader {
    pub fn new() -> Self {
        Self {
            query: 0,
            counters: [PdhCounter::new(), PdhCounter::new(), PdhCounter::new()],
            prev_net: None,
        }
    }

    /// Populates disk activity / free space, network up-down throughput and uptime fields.
    pub fn fill(&mut self, snap: &mut TelemetrySnapshot) {
        if snap.uptime_secs.is_none() {
            snap.uptime_secs = Some(unsafe { GetTickCount64() / 1000 });
        }

        self.read_network(snap);

        if snap.disks.is_empty() {
            snap.disks = self.read_disks();
        }
    }

    fn read_network(&mut self, snap: &mut TelemetrySnapshot) {
        let Some((in_octets, out_octets)) = sample_net_octets() else {
            return;
        };
        let now = Instant::now();
        if let Some((prev_in, prev_out, prev_time)) = self.prev_net {
            let dt = now.duration_since(prev_time).as_secs_f64();
            if let Some(down) = compute_rate_mb_s(prev_in, in_octets, dt) {
                snap.net_down_mb_s = Some(down);
            }
            if let Some(up) = compute_rate_mb_s(prev_out, out_octets, dt) {
                snap.net_up_mb_s = Some(up);
            }
        }
        self.prev_net = Some((in_octets, out_octets, now));
    }

    /// Queries the three `\LogicalDisk(*)` counters, then fills free/total capacity per drive.
    fn read_disks(&mut self) -> Vec<DiskDriveStat> {
        if !self.ensure_query() {
            return Vec::new();
        }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return Vec::new();
            }
            for counter in self.counters.iter_mut() {
                counter.collect();
            }
        }

        // Drive letters come from the counter instances (_Total / HarddiskVolume* are skipped).
        let mut raw_names = self.counters[0].instances();
        if raw_names
            .iter()
            .all(|name| normalize_drive_letter(name).is_none())
        {
            for counter in self.counters.iter().skip(1) {
                raw_names.extend(counter.instances());
            }
        }
        let mut letters: Vec<String> = raw_names
            .iter()
            .filter_map(|name| normalize_drive_letter(name))
            .collect();
        if letters.is_empty() {
            return Vec::new();
        }
        letters.sort();
        letters.dedup();
        // System drive first, then the remaining letters alphabetically, capped for the UI.
        letters.sort_by_key(|letter| if letter == "C:" { 0 } else { 1 });
        letters.truncate(MAX_UI_DRIVES);

        letters
            .into_iter()
            .map(|letter| {
                let mut disk = DiskDriveStat {
                    letter: letter.clone(),
                    active_pct: self.counters[0].value_for(&letter, 1.0, true),
                    read_mb_s: self.counters[1].value_for(&letter, MB, false),
                    write_mb_s: self.counters[2].value_for(&letter, MB, false),
                    ..Default::default()
                };
                if let Some((free_gb, total_gb)) = read_disk_space(&letter) {
                    disk.free_gb = Some(free_gb);
                    disk.total_gb = Some(total_gb);
                }
                disk
            })
            .collect()
    }

    fn ensure_query(&mut self) -> bool {
        if self.query != 0 {
            return true;
        }

        let mut query: isize = 0;
        let mut ok = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) == 0 };
        if ok {
            for (idx, path) in COUNTER_PATHS.iter().enumerate() {
                let wide = to_wide(path);
                let mut handle: isize = 0;
                if unsafe { PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut handle) } != 0 {
                    ok = false;
                    break;
                }
                self.counters[idx].handle = handle;
            }
        }
        if !ok {
            unsafe { PdhCloseQuery(query) };
            query = 0;
        }

        self.query = query;
        ok
    }
}

impl Drop for WinIoReader {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe { PdhCloseQuery(self.query) };
            self.query = 0;
        }
    }
}

fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Reads the null-terminated UTF-16 instance name pointer returned by PDH.
fn instance_name(item: &PDH_FMT_COUNTERVALUE_ITEM_W) -> String {
    if item.szName.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: PDH stores the null-terminated instance name inside the counter array buffer.
    unsafe {
        while len < 260 && *item.szName.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len))
    }
}

/// Keeps `C:` / `C:\` style instances and drops `_Total`, `HarddiskVolume*` and other noise.
pub(crate) fn normalize_drive_letter(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("_total") {
        return None;
    }
    if raw.len() < 2 || raw.as_bytes()[1] != b':' {
        return None;
    }
    let letter = raw.as_bytes()[0];
    if !letter.is_ascii_alphabetic() {
        return None;
    }
    let rest = &raw[2..];
    if !rest.is_empty() && rest != "\\" {
        return None;
    }
    let mut out = String::with_capacity(2);
    out.push((letter as char).to_ascii_uppercase());
    out.push(':');
    Some(out)
}

/// Converts a byte counter delta into MB/s, guarding tiny intervals and counter resets.
pub(crate) fn compute_rate_mb_s(prev: u64, curr: u64, dt_secs: f64) -> Option<f64> {
    if dt_secs <= 0.05 || curr < prev {
        return None;
    }
    Some((curr - prev) as f64 / dt_secs / MB)
}

/// Freespace/total capacity of a drive letter such as `C:` (in GiB).
fn read_disk_space(letter: &str) -> Option<(f64, f64)> {
    let path = to_wide(&format!("{}\\", letter));
    let mut free_available: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut free_bytes: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free_available,
            &mut total_bytes,
            &mut free_bytes,
        )
    };
    if ok != 0 && total_bytes > 0 {
        Some((free_bytes as f64 / GIB, total_bytes as f64 / GIB))
    } else {
        None
    }
}

/// windows-sys models some MIB members as opaque enum wrappers; read the raw little-endian value.
fn scalar_u32<T>(value: &T) -> u32 {
    // SAFETY: these members are plain integers no wider than 4 bytes.
    let len = size_of::<T>().min(4);
    let bytes = unsafe { std::slice::from_raw_parts(value as *const T as *const u8, len) };
    let mut out = 0u32;
    for (idx, byte) in bytes.iter().enumerate() {
        out |= (*byte as u32) << (8 * idx);
    }
    out
}

/// Sums In/Out octets over connected physical interfaces (never the loopback adapter).
fn sample_net_octets() -> Option<(u64, u64)> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() {
        return None;
    }

    let (mut hw_in, mut hw_out) = (0u64, 0u64);
    let (mut all_in, mut all_out) = (0u64, 0u64);
    let mut saw_connected = false;

    unsafe {
        let count = ((*table).NumEntries as usize).min(MAX_INTERFACES);
        let base = (*table).Table.as_ptr();
        for idx in 0..count {
            let row = &*base.add(idx);
            if scalar_u32(&row.MediaConnectState) != MEDIA_CONNECTED {
                continue;
            }
            if scalar_u32(&row.Type) == IF_TYPE_SOFTWARE_LOOPBACK
                || scalar_u32(&row.TunnelType) != 0
            {
                continue;
            }
            saw_connected = true;
            all_in = all_in.saturating_add(row.InOctets);
            all_out = all_out.saturating_add(row.OutOctets);
            if row.InterfaceAndOperStatusFlags._bitfield & HARDWARE_INTERFACE_BIT != 0 {
                hw_in = hw_in.saturating_add(row.InOctets);
                hw_out = hw_out.saturating_add(row.OutOctets);
            }
        }
        FreeMibTable(table.cast());
    }

    if !saw_connected {
        return None;
    }
    // Prefer hardware interfaces, falling back when the hardware bit is never set.
    if hw_in > 0 || hw_out > 0 {
        Some((hw_in, hw_out))
    } else {
        Some((all_in, all_out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn test_normalize_drive_letter() {
        assert_eq!(normalize_drive_letter("C:").as_deref(), Some("C:"));
        assert_eq!(normalize_drive_letter("C:\\").as_deref(), Some("C:"));
        assert_eq!(normalize_drive_letter("d:").as_deref(), Some("D:"));
        assert_eq!(normalize_drive_letter("_Total"), None);
        assert_eq!(normalize_drive_letter("HarddiskVolume1"), None);
        assert_eq!(normalize_drive_letter("0 C:"), None);
        assert_eq!(normalize_drive_letter(""), None);
    }

    #[test]
    fn test_compute_rate_mb_s_normal_and_reset() {
        // 2 MiB in 1 s => 2 MB/s.
        let rate = compute_rate_mb_s(0, 2 * 1_048_576, 1.0).expect("rate");
        assert!((rate - 2.0).abs() < 1e-9);
        // Counter reset / wrap must not spike.
        assert_eq!(compute_rate_mb_s(10_000, 100, 1.0), None);
        // Interval too short.
        assert_eq!(compute_rate_mb_s(0, 1_048_576, 0.01), None);
        assert_eq!(compute_rate_mb_s(0, 1_048_576, 0.0), None);
    }

    #[test]
    fn test_win_io_reader_collects_uptime_and_disks() {
        let mut reader = WinIoReader::new();
        let mut snap = TelemetrySnapshot::default();
        reader.fill(&mut snap);
        thread::sleep(Duration::from_millis(150));
        let mut snap = TelemetrySnapshot::default();
        reader.fill(&mut snap);
        assert!(snap.uptime_secs.is_some());
        assert!(!snap.disks.is_empty());
    }
}
