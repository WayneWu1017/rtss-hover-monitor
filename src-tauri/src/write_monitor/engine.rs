//! Ties [`Monitor`](crate::write_monitor::accounting::Monitor) to the
//! persisted files: decides when history and state are written and what
//! happens when the settings change.

use std::path::PathBuf;

use crate::write_monitor::accounting::{
    Alert, Clock, DayRecord, Monitor, MonitorState, MonitorView, ProcSample, TickOutcome,
};
use crate::write_monitor::rules::{sanitize_settings, MonitorSettings};
use crate::write_monitor::store;

/// State is persisted at most this often (ms) when nothing else forces a write.
const SAVE_INTERVAL_MS: u64 = 300_000;

pub struct Engine {
    dir: PathBuf,
    settings: MonitorSettings,
    monitor: Monitor,
    history: Vec<DayRecord>,
    /// Last state written to disk; the next write happens only when the
    /// state differs from it.
    saved_state: Option<MonitorState>,
    /// Time of the last successful state write; `None` forces one.
    last_save_ms: Option<u64>,
    /// The history in memory is newer than the file. While set, the state
    /// file is not written, so a restart archives the finished day again.
    history_dirty: bool,
    /// The 30-day prune runs once per engine; the first step is the earliest
    /// point where the local date is known.
    pruned: bool,
}

impl Engine {
    /// Loads settings, state and history from `dir`.
    pub fn load(dir: PathBuf, started_ms: u64) -> Self {
        let settings = store::load_settings(&dir);
        let state = store::load_state(&dir);
        let history = store::load_history(&dir);
        Self {
            dir,
            monitor: Monitor::new(settings.clone(), state, started_ms),
            settings,
            history,
            saved_state: None,
            last_save_ms: None,
            history_dirty: false,
            pruned: false,
        }
    }

    pub fn settings(&self) -> &MonitorSettings {
        &self.settings
    }

    /// Ticks, persists as needed and returns the alerts of this tick.
    /// Samples are ignored while the monitor is off.
    pub fn step(&mut self, samples: &[ProcSample], clock: &Clock) -> Vec<Alert> {
        let (alerts, finished_day) = if self.settings.enabled {
            let TickOutcome { alerts, finished_day } = self.monitor.tick(samples, clock);
            (alerts, finished_day)
        } else {
            (Vec::new(), self.monitor.roll_over(clock))
        };
        let rolled_over = !finished_day.is_empty();
        if rolled_over {
            store::archive(&mut self.history, finished_day);
            self.history_dirty = true;
        }
        if rolled_over || !self.pruned {
            self.pruned = true;
            self.history_dirty |= store::prune(&mut self.history, &clock.today);
        }
        self.persist_history();
        self.save_state(clock.unix_ms, rolled_over || !alerts.is_empty());
        alerts
    }

    /// Sanitises, saves and applies `s`. Rules deleted from the list are
    /// removed from the history as well. Switching from off to on resets the
    /// tracking baseline. `now_ms` is the baseline for the reset and the
    /// reference time for the immediate state write.
    pub fn apply_settings(&mut self, s: MonitorSettings, now_ms: u64) -> Result<MonitorSettings, String> {
        let cleaned = sanitize_settings(s);

        store::save_settings(&self.dir, &cleaned)?;

        let removed: Vec<String> = self
            .settings
            .rules
            .iter()
            .map(|r| r.id.clone())
            .filter(|id| !cleaned.rules.iter().any(|r| &r.id == id))
            .collect();
        let was_enabled = self.settings.enabled;
        self.settings = cleaned.clone();
        self.monitor.set_settings(cleaned.clone());
        if !was_enabled && cleaned.enabled {
            self.monitor.reset_tracking(now_ms);
        }

        if !removed.is_empty() {
            let before = self.history.len();
            self.history.retain(|r| !removed.contains(&r.rule_id));
            if self.history.len() != before {
                self.history_dirty = true;
                self.persist_history();
            }
        }

        self.save_state(now_ms, true);
        Ok(cleaned)
    }

    pub fn view(&self, now_ms: u64) -> MonitorView {
        self.monitor.view(now_ms)
    }

    /// Past dates only, newest first.
    pub fn history(&self) -> Vec<DayRecord> {
        let today = self.monitor.state().date.clone();
        let mut past: Vec<DayRecord> = self
            .history
            .iter()
            .filter(|r| r.date != today)
            .cloned()
            .collect();
        past.sort_by(|a, b| b.date.cmp(&a.date));
        past
    }

    /// Writes whatever has not reached the disk yet, ignoring the interval.
    pub fn flush(&mut self) {
        self.persist_history();
        let last = self.last_save_ms.unwrap_or(0);
        self.save_state(last, true);
    }

    fn persist_history(&mut self) {
        if !self.history_dirty {
            return;
        }
        match store::save_history(&self.dir, &self.history) {
            Ok(()) => self.history_dirty = false,
            Err(e) => eprintln!("[write-monitor] saving history failed: {e}"),
        }
    }

    /// Writes the state file when it changed and either `force` is set or the
    /// save interval has passed.
    fn save_state(&mut self, now_ms: u64, force: bool) {
        if self.history_dirty || self.saved_state.as_ref() == Some(self.monitor.state()) {
            return;
        }
        let due = self
            .last_save_ms
            .is_none_or(|last| now_ms >= last.saturating_add(SAVE_INTERVAL_MS));
        if !force && !due {
            return;
        }
        let state = self.monitor.state().clone();
        if let Err(e) = store::save_state(&self.dir, &state) {
            eprintln!("[write-monitor] saving state failed: {e}");
            return;
        }
        self.saved_state = Some(state);
        self.last_save_ms = Some(now_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write_monitor::accounting::Clock;
    use crate::write_monitor::store::{load_history, load_state, save_history};
    use crate::write_monitor::testutil::{clk, p, rec, temp, MIN, T0};
    use crate::write_monitor::GIB;

    #[test]
    fn state_is_saved_at_most_every_five_minutes_and_history_on_rollover() {
        let dir = temp("engine");
        let mut e = Engine::load(dir.clone(), T0);
        let agy = |gib| [p(1, 0, "agy.exe", T0 + 1, gib)];
        e.step(&agy(1), &clk(0));
        let first = std::fs::read_to_string(dir.join("write-monitor-state.json")).unwrap();
        e.step(&agy(2), &clk(4));
        assert_eq!(std::fs::read_to_string(dir.join("write-monitor-state.json")).unwrap(), first);
        e.step(&agy(3), &clk(5));
        assert_ne!(std::fs::read_to_string(dir.join("write-monitor-state.json")).unwrap(), first);
        assert!(!dir.join("write-monitor-history.json").exists());
        e.step(&agy(3), &Clock { unix_ms: T0 + 6 * MIN, today: "2026-12-16".into() });
        assert_eq!(load_history(&dir).len(), 5);
        assert_eq!(load_state(&dir).date, "2026-12-16");
    }

    fn agy(gib: u64) -> [ProcSample; 1] {
        [p(1, 0, "agy.exe", T0 + 1, gib)]
    }

    fn next_day(min: u64) -> Clock {
        Clock { unix_ms: T0 + min * MIN, today: "2026-12-16".into() }
    }

    fn set_enabled(e: &mut Engine, enabled: bool, now_ms: u64) {
        let mut s = e.settings().clone();
        s.enabled = enabled;
        e.apply_settings(s, now_ms).unwrap();
    }

    #[test]
    fn an_alert_is_saved_at_once_so_a_crash_cannot_repeat_it() {
        let dir = temp("alert-save");
        let mut e = Engine::load(dir.clone(), T0);
        e.step(&agy(1), &clk(0));
        assert_eq!(e.step(&agy(9), &clk(1)).len(), 1);
        assert_eq!(load_state(&dir).tools["agy"].last_alert_ms, Some(T0 + MIN));
    }

    #[test]
    fn periodic_saving_continues_after_a_forced_save() {
        let dir = temp("forced");
        let mut e = Engine::load(dir.clone(), T0);
        e.step(&agy(1), &clk(0));
        e.step(&agy(2), &clk(1));
        e.flush();
        e.step(&agy(3), &clk(10));
        assert_eq!(load_state(&dir).tools["agy"].today_own, 3 * GIB);
    }

    #[test]
    fn writes_made_while_switched_off_are_not_counted() {
        let mut e = Engine::load(temp("off-on"), T0);
        e.step(&agy(1), &clk(0));
        set_enabled(&mut e, false, T0 + MIN);
        set_enabled(&mut e, true, T0 + 2 * MIN);
        e.step(&agy(5), &clk(2));
        assert_eq!(e.view(T0 + 2 * MIN).rows[0].own_today, GIB);
    }

    #[test]
    fn a_failed_history_write_loses_nothing() {
        let dir = temp("blocked");
        let blocker = dir.join("write-monitor-history.json");
        std::fs::create_dir(&blocker).unwrap();
        let mut e = Engine::load(dir.clone(), T0);
        e.step(&agy(1), &clk(0));
        e.step(&agy(1), &next_day(6));
        e.step(&agy(1), &next_day(20));
        assert_eq!(e.history().len(), 5);
        assert_eq!(load_state(&dir).date, "2026-12-15");
        std::fs::remove_dir(&blocker).unwrap();
        e.step(&agy(1), &next_day(21));
        assert_eq!(load_history(&dir).len(), 5);
        assert_eq!(load_state(&dir).date, "2026-12-16");
    }

    #[test]
    fn a_switched_off_monitor_still_archives_the_finished_day() {
        let dir = temp("off-rollover");
        let mut e = Engine::load(dir.clone(), T0);
        e.step(&agy(6), &clk(0));
        set_enabled(&mut e, false, T0 + MIN);
        e.step(&[], &next_day(6));
        assert!(load_history(&dir).iter().any(|r| r.rule_id == "agy" && r.own_bytes == 6 * GIB));
    }

    /// Real processes, real counters: runs scripts/write-test.ps1 with a 1 GB
    /// limit, once as the watched tool and once spawned by it.
    #[cfg(windows)]
    #[test]
    #[ignore = "writes about 2.4 GB to the temp folder; run by hand"]
    fn real_writes_alert_for_the_tool_and_only_mark_spawned_programs() {
        use crate::write_monitor::rules::Rule;
        use crate::write_monitor::sampler::{local_date, now_ms, Sampler};

        let script = concat!(env!("CARGO_MANIFEST_DIR"), r"\..\scripts\write-test.ps1");
        let run = |watched: &str, program: &str, args: &[&str]| {
            let mut e = Engine::load(temp(watched), now_ms());
            let mut s = e.settings().clone();
            s.threshold_gb = 1;
            s.rules = vec![Rule { id: "t".into(), label: "t".into(), enabled: true,
                process_name: watched.into(), path_contains: String::new() }];
            e.apply_settings(s, now_ms()).unwrap();
            let mut sampler = Sampler::new();
            let mut child = std::process::Command::new(program)
                .args(args).arg(script).stdout(std::process::Stdio::piped()).spawn().unwrap();
            let mut alerts = Vec::new();
            loop {
                let done = child.try_wait().unwrap().is_some();
                let clock = Clock { unix_ms: now_ms(), today: local_date() };
                alerts.extend(e.step(&sampler.sample(), &clock));
                if done {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            let out = String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).into_owned();
            let row = e.view(now_ms()).rows.into_iter().next().expect("row");
            let gb = |b: u64| b as f64 / GIB as f64;
            println!("{watched}: own {:.3} GB, spawned {:.3} GB, alerts {}, script says: {}",
                gb(row.own_1h), gb(row.child_1h), alerts.len(), out.trim());
            (row, alerts)
        };

        let (row, alerts) = run("powershell.exe", "powershell", &["-NoProfile", "-File"]);
        assert_eq!(alerts.len(), 1);
        assert!(row.own_over && !row.child_over);

        let (row, alerts) = run("cmd.exe", "cmd", &["/c", "powershell", "-NoProfile", "-File"]);
        assert!(alerts.is_empty());
        assert!(row.child_over && !row.own_over);
    }

    #[test]
    fn deleting_a_rule_drops_its_history_and_disabling_stops_counting() {
        let dir = temp("rules");
        save_history(&dir, &[rec("2026-12-14", 1, false)]).unwrap();
        let mut e = Engine::load(dir, T0);
        let mut s = e.settings().clone();
        s.rules.retain(|r| r.id != "agy");
        s.enabled = false;
        e.apply_settings(s, T0).unwrap();
        assert!(e.history().is_empty());
        assert!(e.step(&[p(1, 0, "claude.exe", T0 + 1, 9)], &clk(0)).is_empty());
        assert!(!e.view(T0).enabled && e.view(T0).rows.is_empty());
    }
}
