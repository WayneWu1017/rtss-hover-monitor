//! Attribution of process writes to AI tools, the rolling 1-hour window,
//! alert decisions and day rollover. Pure logic: no OS calls, no clock reads.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::write_monitor::rules::{match_rule, MonitorSettings};
use crate::write_monitor::GIB;

const MINUTE_MS: u64 = 60_000;
const COOLDOWN_MS: u64 = 3_600_000;
const WINDOW_MINUTES: u64 = 60;

/// One snapshot of a process as seen by the sampler. `None` means "could not read".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcSample {
    pub pid: u32,
    pub parent_pid: u32,
    pub exe_name: String,
    pub path: Option<String>,
    pub created_ms: Option<u64>,
    pub write_bytes: Option<u64>,
}

/// The clock handed in by the caller; `today` is the local "YYYY-MM-DD".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    pub unix_ms: u64,
    pub today: String,
}

/// Emitted when a tool exceeds the threshold and its cooldown has passed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub rule_id: String,
    pub label: String,
    pub bytes_1h: u64,
    pub threshold_gb: u32,
}

/// What a single [`Monitor::tick`] produced.
pub struct TickOutcome {
    pub alerts: Vec<Alert>,
    pub finished_day: Vec<DayRecord>,
}

/// Where one process's writes go: a rule plus whether they are the tool's own
/// writes (`is_child == false`) or a descendant's.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Owner {
    rule_id: String,
    is_child: bool,
}

/// Per-tool state that survives restarts (stored in write-monitor-state.json).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolState {
    /// minute -> (own bytes, child bytes)
    pub buckets: BTreeMap<u64, (u64, u64)>,
    pub today_own: u64,
    pub today_child: u64,
    pub own_exceeded: bool,
    pub child_exceeded: bool,
    pub last_alert_ms: Option<u64>,
}

/// Persisted state of the monitor.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorState {
    pub date: String,
    pub tools: BTreeMap<String, ToolState>,
}

/// One tool's totals for a finished day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayRecord {
    pub date: String,
    pub rule_id: String,
    pub label: String,
    pub own_bytes: u64,
    pub child_bytes: u64,
    pub own_exceeded: bool,
    pub child_exceeded: bool,
}

/// One tool's numbers for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRow {
    pub rule_id: String,
    pub label: String,
    pub own_1h: u64,
    pub child_1h: u64,
    pub own_today: u64,
    pub child_today: u64,
    pub own_over: bool,
    pub child_over: bool,
    pub own_exceeded_today: bool,
    pub child_exceeded_today: bool,
    pub running: bool,
}

/// Everything the UI needs for the writes page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorView {
    pub supported: bool,
    pub enabled: bool,
    pub threshold_gb: u32,
    pub today: String,
    pub rows: Vec<ToolRow>,
    pub unreadable_count: u32,
    pub any_own_over: bool,
}

/// One tracked process, keyed by `(pid, created_ms.unwrap_or(0))`. Every
/// process present in the latest samples is tracked, attributed or not, and the
/// entry is dropped once the process is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Tracked {
    owner: Option<Owner>,
    /// Last observed `write_bytes`; `None` means unreadable.
    prev: Option<u64>,
    parent_pid: u32,
    /// Whether the last read of this process failed (used for
    /// `unreadable_count`).
    unreadable: bool,
}

/// Pure-logic monitor: attribution, deltas, rolling sums, alerts, rollover.
#[derive(Debug, Clone)]
pub struct Monitor {
    settings: MonitorSettings,
    state: MonitorState,
    started_ms: u64,
    tracked: BTreeMap<(u32, u64), Tracked>,
}

impl Monitor {
    pub fn new(settings: MonitorSettings, state: MonitorState, started_ms: u64) -> Self {
        Self {
            settings,
            state,
            started_ms,
            tracked: BTreeMap::new(),
        }
    }

    /// Replaces the settings. Only rules that were deleted (id no longer
    /// present) lose their ToolState; disabled rules keep theirs. All owners
    /// are cleared and recomputed.
    pub fn set_settings(&mut self, settings: MonitorSettings) {
        self.settings = settings;
        self.state
            .tools
            .retain(|id, _| self.settings.rules.iter().any(|r| &r.id == id));
        self.rebuild_owners();
    }

    /// Used when monitoring is switched back on.
    pub fn reset_tracking(&mut self, started_ms: u64) {
        self.started_ms = started_ms;
        self.tracked.clear();
    }

    pub fn tick(&mut self, samples: &[ProcSample], clock: &Clock) -> TickOutcome {
        let finished_day = self.roll_over(clock);

        // 1. Track every sampled process and decide the attribution of the
        //    ones that are not attributed yet. Resolution is deferred so the
        //    whole tick sees one consistent sample set.
        let mut seen_keys: HashSet<(u32, u64)> = HashSet::new();
        let mut pending: Vec<usize> = Vec::new();
        for (i, s) in samples.iter().enumerate() {
            let key = (s.pid, s.created_ms.unwrap_or(0));
            let t = self.tracked.entry(key).or_insert_with(|| Tracked {
                owner: None,
                prev: None,
                parent_pid: s.parent_pid,
                unreadable: s.write_bytes.is_none(),
            });
            t.parent_pid = s.parent_pid;
            t.unreadable = s.write_bytes.is_none();
            seen_keys.insert(key);
            if t.owner.is_none() {
                pending.push(i);
            }
        }
        for i in pending {
            let owner = self.resolve_owner(&samples[i], samples);
            let key = (samples[i].pid, samples[i].created_ms.unwrap_or(0));
            if let Some(t) = self.tracked.get_mut(&key) {
                t.owner = owner;
            }
        }

        // 2. Accumulate the deltas into the current tool state. A process
        //    created after the monitor started counts in full on first sight;
        //    an older one takes its first observation as the baseline.
        let now_min = clock.unix_ms / MINUTE_MS;
        let mut deltas: Vec<(Owner, u64)> = Vec::new();
        for s in samples {
            let key = (s.pid, s.created_ms.unwrap_or(0));
            let t = match self.tracked.get_mut(&key) {
                Some(t) => t,
                None => continue,
            };
            let delta = match (t.prev, s.write_bytes) {
                (Some(prev), Some(cur)) => cur.saturating_sub(prev),
                (None, Some(cur)) if key.1 >= self.started_ms => cur,
                _ => 0,
            };
            // A failed read keeps the last total, so the next good read
            // only adds what is new.
            t.prev = s.write_bytes.or(t.prev);
            if let Some(owner) = &t.owner {
                deltas.push((owner.clone(), delta));
            }
        }
        for (owner, delta) in deltas {
            let ts = self.state.tools.entry(owner.rule_id.clone()).or_default();
            let slot = ts.buckets.entry(now_min).or_insert_with(|| (0, 0));
            if owner.is_child {
                slot.1 = slot.1.saturating_add(delta);
                ts.today_child = ts.today_child.saturating_add(delta);
            } else {
                slot.0 = slot.0.saturating_add(delta);
                ts.today_own = ts.today_own.saturating_add(delta);
            }
        }

        // 3. Drop processes that are gone and buckets outside the window.
        self.tracked.retain(|key, _| seen_keys.contains(key));
        let window_start = now_min.saturating_sub(WINDOW_MINUTES - 1);
        for ts in self.state.tools.values_mut() {
            ts.buckets.retain(|m, _| (window_start..=now_min).contains(m));
        }

        // 4. Evaluate the threshold and cooldown per rule.
        let threshold = (self.settings.threshold_gb as u64) * GIB;
        let mut alerts = Vec::new();
        for rule in &self.settings.rules {
            let Some(ts) = self.state.tools.get_mut(&rule.id) else {
                continue;
            };
            let (own_1h, child_1h) = window_sum(&ts.buckets, window_start);
            if own_1h > threshold {
                ts.own_exceeded = true;
                let ready = match ts.last_alert_ms {
                    None => true,
                    Some(last) => clock.unix_ms >= last.saturating_add(COOLDOWN_MS),
                };
                if ready {
                    ts.last_alert_ms = Some(clock.unix_ms);
                    alerts.push(Alert {
                        rule_id: rule.id.clone(),
                        label: rule.label.clone(),
                        bytes_1h: own_1h,
                        threshold_gb: self.settings.threshold_gb,
                    });
                }
            }
            if child_1h > threshold {
                ts.child_exceeded = true;
            }
        }

        self.state.date = clock.today.clone();
        TickOutcome {
            alerts,
            finished_day,
        }
    }

    pub fn view(&self, now_ms: u64) -> MonitorView {
        let now_min = now_ms / MINUTE_MS;
        let window_start = now_min.saturating_sub(WINDOW_MINUTES - 1);

        let mut rows = Vec::new();
        let mut unreadable_count = 0u32;
        if self.settings.enabled {
            // Only processes that belong to a tool are worth reporting.
            unreadable_count = self
                .tracked
                .values()
                .filter(|t| t.owner.is_some() && t.unreadable)
                .count() as u32;
            let threshold = (self.settings.threshold_gb as u64) * GIB;
            for rule in self.settings.rules.iter() {
                if !rule.enabled {
                    continue;
                }
                let ts = match self.state.tools.get(&rule.id) {
                    Some(ts) => ts,
                    None => continue,
                };
                let (own_1h, child_1h) = window_sum(&ts.buckets, window_start);
                let running = self.tracked.values().any(|t| {
                    t.owner
                        .as_ref()
                        .is_some_and(|o| o.rule_id == rule.id)
                });
                if !(running || ts.today_own > 0 || ts.today_child > 0 || own_1h > 0 || child_1h > 0)
                {
                    continue;
                }
                rows.push(ToolRow {
                    rule_id: rule.id.clone(),
                    label: rule.label.clone(),
                    own_1h,
                    child_1h,
                    own_today: ts.today_own,
                    child_today: ts.today_child,
                    own_over: own_1h > threshold,
                    child_over: child_1h > threshold,
                    own_exceeded_today: ts.own_exceeded,
                    child_exceeded_today: ts.child_exceeded,
                    running,
                });
            }
        }

        let any_own_over = rows.iter().any(|r| r.own_over);
        MonitorView {
            supported: true,
            enabled: self.settings.enabled,
            threshold_gb: self.settings.threshold_gb,
            today: self.state.date.clone(),
            rows,
            unreadable_count,
            any_own_over,
        }
    }

    pub fn state(&self) -> &MonitorState {
        &self.state
    }

    /// Finalises the previous day's records. Returns them when the local day
    /// changed since the last tick.
    pub fn roll_over(&mut self, clock: &Clock) -> Vec<DayRecord> {
        if self.state.date.is_empty() || self.state.date == clock.today {
            return Vec::new();
        }
        let finished = self.state.date.clone();
        let mut out = Vec::new();
        for rule in self.settings.rules.iter().filter(|r| r.enabled) {
            let ts = self.state.tools.get(&rule.id);
            out.push(DayRecord {
                date: finished.clone(),
                rule_id: rule.id.clone(),
                label: rule.label.clone(),
                own_bytes: ts.map_or(0, |t| t.today_own),
                child_bytes: ts.map_or(0, |t| t.today_child),
                own_exceeded: ts.is_some_and(|t| t.own_exceeded),
                child_exceeded: ts.is_some_and(|t| t.child_exceeded),
            });
        }
        for (id, ts) in self.state.tools.iter() {
            if out.iter().any(|d| d.rule_id == *id) {
                continue;
            }
            if ts.today_own == 0 && ts.today_child == 0 && !ts.own_exceeded && !ts.child_exceeded {
                continue;
            }
            let label = self
                .settings
                .rules
                .iter()
                .find(|r| r.id == *id)
                .map_or_else(String::new, |r| r.label.clone());
            out.push(DayRecord {
                date: finished.clone(),
                rule_id: id.clone(),
                label,
                own_bytes: ts.today_own,
                child_bytes: ts.today_child,
                own_exceeded: ts.own_exceeded,
                child_exceeded: ts.child_exceeded,
            });
        }
        for ts in self.state.tools.values_mut() {
            ts.today_own = 0;
            ts.today_child = 0;
            ts.own_exceeded = false;
            ts.child_exceeded = false;
        }
        self.state.date = String::new();
        out
    }

    /// Walks the parent chain to find the owning rule. The sample itself
    /// matching wins immediately; a match further up the chain counts as a
    /// child of that rule. A parent created after the child means the pid was
    /// reused: the search stops without attributing.
    fn resolve_owner(&self, s: &ProcSample, samples: &[ProcSample]) -> Option<Owner> {
        let mut visited: HashSet<u32> = HashSet::new();
        let mut current: &ProcSample = s;
        let mut is_child = false;
        loop {
            if !visited.insert(current.pid) {
                return None;
            }
            if let Some(rule) =
                match_rule(&self.settings.rules, &current.exe_name, current.path.as_deref())
            {
                return Some(Owner {
                    rule_id: rule.id.clone(),
                    is_child,
                });
            }
            let parent_pid = current.parent_pid;
            if parent_pid == current.pid {
                return None;
            }
            match samples.iter().find(|p| p.pid == parent_pid) {
                Some(parent) => {
                    // A parent created after the child means the pid was
                    // reused: stop searching without attributing.
                    match (current.created_ms, parent.created_ms) {
                        (Some(child_created), Some(parent_created))
                            if parent_created > child_created => return None,
                        _ => {
                            current = parent;
                            is_child = true;
                        }
                    }
                }
                None => return None,
            }
        }
    }

    /// Clears all owners and recomputes them. A child whose parent is no
    /// longer among the tracked processes keeps its original owner when that
    /// rule still exists and is enabled; every other owner is dropped and the
    /// next tick retries it. The previous write totals are always kept.
    fn rebuild_owners(&mut self) {
        let live_pids: HashSet<u32> = self.tracked.keys().map(|key| key.0).collect();
        for t in self.tracked.values_mut() {
            let keep = t
                .owner
                .take()
                .filter(|owner| {
                    self.settings
                        .rules
                        .iter()
                        .any(|r| r.id == owner.rule_id && r.enabled)
                })
                .filter(|owner| owner.is_child && !live_pids.contains(&t.parent_pid));
            t.owner = keep;
        }
    }
}

fn window_sum(buckets: &BTreeMap<u64, (u64, u64)>, window_start: u64) -> (u64, u64) {
    let mut own = 0u64;
    let mut child = 0u64;
    for (m, (o, c)) in buckets.iter() {
        if *m >= window_start {
            own = own.saturating_add(*o);
            child = child.saturating_add(*c);
        }
    }
    (own, child)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write_monitor::rules::default_settings;
    use crate::write_monitor::testutil::{clk, p, MIN, T0};

    fn mon() -> Monitor {
        Monitor::new(default_settings(), MonitorState::default(), T0)
    }

    fn row(m: &Monitor, id: &str, min: u64) -> ToolRow {
        m.view(clk(min).unix_ms)
            .rows
            .into_iter()
            .find(|r| r.rule_id == id)
            .expect("row")
    }

    #[test]
    fn processes_older_than_the_monitor_start_from_a_baseline() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 - 1000, 10)], &clk(0));
        assert_eq!(row(&m, "agy", 0).own_1h, 0);
        m.tick(&[p(1, 0, "agy.exe", T0 - 1000, 11)], &clk(0));
        assert_eq!(row(&m, "agy", 0).own_1h, GIB);
    }

    #[test]
    fn processes_created_after_start_count_in_full() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 2)], &clk(0));
        assert_eq!(row(&m, "agy", 0).own_1h, 2 * GIB);
        assert_eq!(row(&m, "agy", 0).own_today, 2 * GIB);
    }

    #[test]
    fn descendants_are_children_and_stay_attributed_after_parents_exit() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 0), p(2, 1, "cmd.exe", T0 + 2, 0),
                 p(3, 2, "python.exe", T0 + 3, 1)], &clk(0));
        m.tick(&[p(3, 2, "python.exe", T0 + 3, 4)], &clk(0));
        let r = row(&m, "agy", 0);
        assert_eq!((r.own_1h, r.child_1h), (0, 4 * GIB));
    }

    #[test]
    fn a_parent_created_after_the_child_is_a_reused_pid() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 10, 0), p(2, 1, "python.exe", T0 + 5, 3)], &clk(0));
        assert_eq!(row(&m, "agy", 0).child_1h, 0);
    }

    #[test]
    fn a_tool_started_by_another_tool_counts_as_itself() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 0), p(2, 1, "claude.exe", T0 + 2, 1)], &clk(0));
        assert_eq!(row(&m, "claude", 0).own_1h, GIB);
        assert_eq!(row(&m, "agy", 0).child_1h, 0);
    }

    #[test]
    fn unreadable_tool_processes_are_reported() {
        let mut m = mon();
        let mut s = p(1, 0, "agy.exe", T0 + 1, 0);
        s.write_bytes = None;
        s.created_ms = None;
        m.tick(&[s], &clk(0));
        assert_eq!(m.view(T0).unreadable_count, 1);
    }

    #[test]
    fn rule_edits_reassign_running_processes_without_recounting() {
        let mut m = mon();
        let sample = [p(1, 0, "mytool.exe", T0 - 1000, 10)];
        m.tick(&sample, &clk(0));
        let mut s = default_settings();
        s.rules[1].process_name = "mytool.exe".into();
        m.set_settings(s);
        m.tick(&sample, &clk(0));
        assert_eq!(row(&m, "agy", 0).own_1h, 0);
    }

    #[test]
    fn writes_leave_the_window_after_60_minutes() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 1)], &clk(0));
        assert_eq!(row(&m, "agy", 59).own_1h, GIB);
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 1)], &clk(60));
        assert_eq!(row(&m, "agy", 60).own_1h, 0);
        assert_eq!(row(&m, "agy", 60).own_today, GIB);
    }

    #[test]
    fn alert_needs_strictly_more_than_threshold_and_cools_down_for_an_hour() {
        let mut m = mon();
        let at = |gib| [p(1, 0, "agy.exe", T0 + 1, gib)];
        assert!(m.tick(&at(5), &clk(0)).alerts.is_empty());
        let a = m.tick(&at(6), &clk(1)).alerts;
        assert_eq!((a.len(), a[0].bytes_1h, a[0].threshold_gb), (1, 6 * GIB, 5));
        assert!(m.tick(&at(20), &clk(60)).alerts.is_empty());
        assert_eq!(m.tick(&at(40), &clk(61)).alerts.len(), 1);
    }

    #[test]
    fn a_rule_added_later_does_not_count_what_was_written_before() {
        let mut m = mon();
        m.tick(&[p(1, 0, "mytool.exe", T0 + 1, 10)], &clk(0));
        m.tick(&[p(1, 0, "mytool.exe", T0 + 1, 10)], &clk(0));
        let mut s = default_settings();
        s.rules[1].process_name = "mytool.exe".into();
        m.set_settings(s);
        m.tick(&[p(1, 0, "mytool.exe", T0 + 1, 11)], &clk(0));
        assert_eq!(row(&m, "agy", 0).own_1h, GIB);
    }

    #[test]
    fn an_orphan_keeps_its_owner_across_a_rule_edit() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 0), p(2, 1, "python.exe", T0 + 2, 0)], &clk(0));
        m.tick(&[p(2, 1, "python.exe", T0 + 2, 0)], &clk(0));
        let mut s = default_settings();
        s.threshold_gb = 6;
        m.set_settings(s);
        m.tick(&[p(2, 1, "python.exe", T0 + 2, 2)], &clk(0));
        assert_eq!(row(&m, "agy", 0).child_1h, 2 * GIB);
    }

    #[test]
    fn disabling_a_rule_keeps_its_totals_for_later() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 2)], &clk(0));
        let mut off = default_settings();
        off.rules[1].enabled = false;
        m.set_settings(off);
        m.set_settings(default_settings());
        assert_eq!(row(&m, "agy", 0).own_today, 2 * GIB);
    }

    #[test]
    fn a_failed_read_does_not_recount_the_total() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 3)], &clk(0));
        let mut failed = p(1, 0, "agy.exe", T0 + 1, 0);
        failed.write_bytes = None;
        m.tick(&[failed], &clk(0));
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 4)], &clk(0));
        assert_eq!(row(&m, "agy", 0).own_1h, 4 * GIB);
    }

    #[test]
    fn unreadable_processes_of_no_tool_are_not_reported() {
        let mut m = mon();
        let mut s = p(9, 0, "svchost.exe", T0 + 1, 0);
        s.write_bytes = None;
        m.tick(&[s], &clk(0));
        assert_eq!(m.view(T0).unreadable_count, 0);
    }

    #[test]
    fn writes_stamped_in_the_future_drop_out_when_the_clock_goes_back() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 6)], &clk(180));
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 6)], &clk(0));
        assert_eq!(row(&m, "agy", 0).own_1h, 0);
    }

    #[test]
    fn child_writes_mark_but_never_alert() {
        let mut m = mon();
        let out = m.tick(&[p(1, 0, "agy.exe", T0 + 1, 0), p(2, 1, "curl.exe", T0 + 2, 12)], &clk(0));
        assert!(out.alerts.is_empty());
        let r = row(&m, "agy", 0);
        assert!(r.child_over && r.child_exceeded_today && !r.own_over);
        assert!(!m.view(T0).any_own_over);
    }

    #[test]
    fn a_new_day_emits_records_for_every_enabled_rule_and_resets_today() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 6)], &clk(0));
        let next = Clock { unix_ms: T0 + MIN, today: "2026-12-16".into() };
        let days = m.tick(&[p(1, 0, "agy.exe", T0 + 1, 6)], &next).finished_day;
        assert_eq!(days.len(), 5);
        let agy = days.iter().find(|d| d.rule_id == "agy").unwrap();
        assert_eq!((agy.date.as_str(), agy.own_bytes, agy.own_exceeded), ("2026-12-15", 6 * GIB, true));
        assert_eq!(row(&m, "agy", 1).own_today, 0);
        assert_eq!(row(&m, "agy", 1).own_1h, 6 * GIB); // 1 小時視窗跨日不歸零
    }

    #[test]
    fn restart_keeps_the_window_without_recounting_or_realerting() {
        let mut m = mon();
        m.tick(&[p(1, 0, "agy.exe", T0 + 1, 8)], &clk(0));
        let saved = m.state().clone();
        let mut again = Monitor::new(default_settings(), saved, T0 + MIN);
        let out = again.tick(&[p(1, 0, "agy.exe", T0 + 1, 8)], &clk(1));
        assert!(out.alerts.is_empty());
        assert_eq!(row(&again, "agy", 1).own_1h, 8 * GIB);
    }
}