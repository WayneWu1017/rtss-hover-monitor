//! Reading and writing the three JSON files of the write monitor
//! (`write-monitor.json`, `write-monitor-state.json`,
//! `write-monitor-history.json`). Writes go to a unique temp file and are
//! renamed into place so two writers never leave a corrupt file; a missing or
//! corrupt file always falls back to the defaults.

use std::path::Path;

use crate::write_monitor::accounting::{DayRecord, MonitorState};
use crate::write_monitor::rules::{default_settings, sanitize_settings, MonitorSettings};

const SETTINGS_FILE: &str = "write-monitor.json";
const STATE_FILE: &str = "write-monitor-state.json";
const HISTORY_FILE: &str = "write-monitor-history.json";
const KEEP_DAYS: i64 = 30;

/// Writes `text` to a uniquely named temp file in the same directory and
/// renames it into place, so a concurrent writer either sees the old file or
/// the new one, never a half-written file. The temp file name is
/// `<name>.<pid>.<in-process counter>.tmp`.
fn save_text(path: &Path, text: &str) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "write-monitor".to_string());
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!("{name}.{}.{}.tmp", std::process::id(), seq));
    let result = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(|e| e.to_string())
}

/// Serialises `value` with [`save_text`].
fn save_json<T: serde::Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    save_text(path, &text)
}

/// Reads and deserialises `file` in `dir`, or returns the fallback.
fn load_or<T, F>(dir: &Path, file: &str, fallback: F) -> T
where
    T: serde::de::DeserializeOwned,
    F: FnOnce() -> T,
{
    match std::fs::read(dir.join(file)) {
        Ok(bytes) => serde_json::from_slice::<T>(&bytes).unwrap_or_else(|_| fallback()),
        Err(_) => fallback(),
    }
}

pub fn load_settings(dir: &Path) -> MonitorSettings {
    let loaded: MonitorSettings = load_or(dir, SETTINGS_FILE, default_settings);
    sanitize_settings(loaded)
}

pub fn save_settings(dir: &Path, s: &MonitorSettings) -> Result<(), String> {
    save_json(&dir.join(SETTINGS_FILE), s)
}

pub fn load_state(dir: &Path) -> MonitorState {
    load_or(dir, STATE_FILE, Default::default)
}

pub fn save_state(dir: &Path, s: &MonitorState) -> Result<(), String> {
    save_json(&dir.join(STATE_FILE), s)
}

pub fn load_history(dir: &Path) -> Vec<DayRecord> {
    load_or(dir, HISTORY_FILE, Vec::new)
}

pub fn save_history(dir: &Path, h: &[DayRecord]) -> Result<(), String> {
    save_json(&dir.join(HISTORY_FILE), h)
}

/// Merges `new` into `history`: on the same `(date, rule_id)` the byte
/// totals take the larger value and the flags are OR-ed, so archiving the
/// same finished day twice (for example after a clock that jumped back)
/// never shrinks or loses an existing record.
pub fn archive(history: &mut Vec<DayRecord>, new: Vec<DayRecord>) {
    for d in new {
        match history.iter_mut().find(|h| h.date == d.date && h.rule_id == d.rule_id) {
            Some(existing) => {
                existing.own_bytes = existing.own_bytes.max(d.own_bytes);
                existing.child_bytes = existing.child_bytes.max(d.child_bytes);
                existing.own_exceeded |= d.own_exceeded;
                existing.child_exceeded |= d.child_exceeded;
            }
            None => history.push(d),
        }
    }
}

/// Drops records older than `today - 29 days`. Returns whether anything
/// was removed.
pub fn prune(history: &mut Vec<DayRecord>, today: &str) -> bool {
    let Some(cutoff) = civil_to_days(today).map(|d| d.saturating_sub(KEEP_DAYS - 1)) else {
        return false;
    };
    let before = history.len();
    history.retain(|r| {
        civil_to_days(&r.date)
            .map(|d| d >= cutoff)
            .unwrap_or(true)
    });
    history.len() != before
}

/// "YYYY-MM-DD" to days since the epoch (Howard Hinnant's days_from_civil).
fn civil_to_days(s: &str) -> Option<i64> {
    let (y, rest) = s.split_once('-')?;
    let (m, d) = rest.split_once('-')?;
    let (y, m, d) = (y.parse::<i64>().ok()?, m.parse::<i64>().ok()?, d.parse::<i64>().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write_monitor::accounting::MonitorState;
    use crate::write_monitor::rules::default_settings;
    use crate::write_monitor::testutil::{rec, temp};

    #[test]
    fn archiving_the_same_day_twice_keeps_the_larger_values() {
        let mut h = vec![rec("2026-12-15", 90, true)];
        archive(&mut h, vec![rec("2026-12-15", 3, false)]);
        assert_eq!(h, vec![rec("2026-12-15", 90, true)]);
    }

    #[test]
    fn prune_keeps_30_days_including_today() {
        let mut h = vec![rec("2026-11-15", 1, false), rec("2026-11-16", 1, false)];
        assert!(prune(&mut h, "2026-12-15"));
        assert_eq!(h, vec![rec("2026-11-16", 1, false)]);
        let mut h = vec![rec("2026-12-11", 1, false), rec("2026-12-12", 1, false)];
        prune(&mut h, "2027-01-10");
        assert_eq!(h.len(), 1);
    }

    #[test]
    fn corrupt_files_fall_back_to_defaults() {
        let dir = temp("corrupt");
        for f in ["write-monitor.json", "write-monitor-state.json", "write-monitor-history.json"] {
            std::fs::write(dir.join(f), "{not json").unwrap();
        }
        assert_eq!(load_settings(&dir), default_settings());
        assert_eq!(load_state(&dir), MonitorState::default());
        assert!(load_history(&dir).is_empty());
    }

    #[test]
    fn saving_creates_the_config_directory_on_a_fresh_install() {
        let dir = temp("fresh").join("not").join("there");
        save_settings(&dir, &default_settings()).unwrap();
        assert_eq!(load_settings(&dir), default_settings());
    }

    #[test]
    fn two_writers_never_leave_a_corrupt_file() {
        let dir = temp("race");
        let threads: Vec<_> = (0..2).map(|_| { let d = dir.clone(); std::thread::spawn(move || {
            for _ in 0..200 { let _ = save_settings(&d, &default_settings()); }
        })}).collect();
        threads.into_iter().for_each(|t| t.join().unwrap());
        let raw = std::fs::read_to_string(dir.join("write-monitor.json")).unwrap();
        assert!(serde_json::from_str::<MonitorSettings>(&raw).is_ok());
    }
}