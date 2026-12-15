pub mod accounting;
pub mod engine;
pub mod rules;
#[cfg(windows)]
pub mod sampler;
pub mod runtime;
pub mod store;

/// 1 GB expressed in bytes (1024³).
pub const GIB: u64 = 1 << 30;

/// Shared test helpers reused by later write_monitor tasks.
#[cfg(test)]
pub mod testutil {
    use super::GIB;
    use crate::write_monitor::accounting::{Clock, DayRecord, ProcSample};
    use std::path::PathBuf;

    pub const MIN: u64 = 60_000;
    pub const T0: u64 = 29_000_000 * 60_000;

    pub fn clk(min: u64) -> Clock {
        Clock {
            unix_ms: T0 + min * MIN,
            today: "2026-12-15".into(),
        }
    }

    pub fn p(pid: u32, ppid: u32, name: &str, created: u64, gib: u64) -> ProcSample {
        ProcSample {
            pid,
            parent_pid: ppid,
            exe_name: name.into(),
            path: None,
            created_ms: Some(created),
            write_bytes: Some(gib * GIB),
        }
    }

    pub fn rec(date: &str, own: u64, exceeded: bool) -> DayRecord {
        DayRecord { date: date.into(), rule_id: "agy".into(), label: "agy".into(), own_bytes: own,
                    child_bytes: 0, own_exceeded: exceeded, child_exceeded: false }
    }

    /// Fresh, empty temp directory for one test.
    pub fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hm-wm-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}