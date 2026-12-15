# AI 工具寫入量監控 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Hover Monitor 在 AI 工具異常大量寫入硬碟時提醒使用者，並保留 30 天每日總量。

**Architecture:** 新增 `src-tauri/src/write_monitor/`。歸屬與計量是不呼叫作業系統的純邏輯；Windows 取樣、儲存、Tauri 執行層各自獨立。浮窗加第三頁，設定視窗加第三個分頁。

**Tech Stack:** Rust（`serde`、`windows-sys` 0.59）、Tauri v2、`tauri-plugin-notification` 2、Svelte 5、TypeScript、`node --test`

**Spec:** `docs/superpowers/specs/2026-12-15-ai-write-monitor-design.md`

## Global Constraints

- 不需要系統管理員權限；不自動結束或暫停任何程式。
- 浮窗畫布維持 `356×296`；設定視窗維持 `740×560`。
- `layout.json` 的格式與行為不變。
- 不支援 Linux：介面隱藏此功能，建置仍須通過（Windows API 全部放在 `#[cfg(windows)]` 後面）。
- 介面文字同時有 `en` 與 `zh-TW`。
- 1 GB = 1024³ bytes。門檻預設 5，範圍 1–1000。超標是「大於」門檻。
- 通知同一工具 60 分鐘最多一次；每日紀錄含今天保留 30 天。
- 監控開啟時增加的 CPU 低於單一核心 1%；儲存檔每天寫入量合計低於 10 MB。
- 從 `main` 開 `feat/ai-write-monitor` 分支再開始，第一個 commit 放 spec 與本計畫。

## Review Focus

1. 使用者輸入的路徑用 `/`、帶引號或大小寫不同：規則仍要比對到。（Task 1）
2. 執行檔名稱沒打 `.exe`（`cursor`）：仍要比對到 `Cursor.exe`。（Task 1）
3. 系統時間倒退或換時區使日期回到前一天：舊的每日紀錄不能被較小的數字蓋掉。（Task 4）
4. Hover Monitor 在工具寫入中重開：最近 1 小時不重複計算，也不重複通知。（Task 3）
5. 安裝版與開發版同時執行：儲存檔不能損毀。（Task 4）

## File Structure

| 檔案 | 責任 |
|---|---|
| `src-tauri/src/write_monitor/mod.rs` | 模組宣告、`GIB` |
| `…/rules.rs` | 規則、設定、預設值、修正、比對 |
| `…/accounting.rs` | 歸屬、差值、滾動加總、提醒判斷、跨日 |
| `…/store.rs` | 三個 JSON 檔的讀寫、歸檔、清除 |
| `…/engine.rs` | 串接 accounting 與 store，決定何時存檔 |
| `…/sampler.rs` | Windows 程序取樣（`#[cfg(windows)]`） |
| `…/runtime.rs` | 背景執行緒、Tauri 指令與事件、通知 |
| `src/lib/writeMonitor.ts` | 前端純函式：格式、換頁、每日表格 |
| `src/lib/WritesPage.svelte` | 浮窗第三頁 |
| `src/lib/WriteMonitorTab.svelte` | 設定分頁（`SettingsApp.svelte` 已 739 行，不再往裡塞） |

Rust 測試指令一律是 `cargo test --manifest-path src-tauri/Cargo.toml <filter>`。

---

### Task 1: 規則與設定

**Files:**
- Create: `src-tauri/src/write_monitor/mod.rs`, `src-tauri/src/write_monitor/rules.rs`
- Modify: `src-tauri/src/lib.rs`（`pub mod write_monitor;`）

**Interfaces — Produces:**

```rust
// mod.rs
pub const GIB: u64 = 1 << 30;

// rules.rs — 全部 derive Debug, Clone, PartialEq, Serialize, Deserialize；serde camelCase
pub struct Rule { pub id: String, pub label: String, pub enabled: bool,
                  pub process_name: String, pub path_contains: String } // 空字串 = 未設定
pub struct MonitorSettings { pub enabled: bool, pub threshold_gb: u32, pub rules: Vec<Rule> }

pub fn default_settings() -> MonitorSettings;
pub fn sanitize_settings(s: MonitorSettings) -> MonitorSettings;
pub fn match_rule<'a>(rules: &'a [Rule], exe_name: &str, path: Option<&str>) -> Option<&'a Rule>;
```

- [ ] **Step 1: 寫失敗的測試**（`rules.rs` 內 `mod tests`）

```rust
fn id(name: &str, path: Option<&str>) -> Option<String> {
    match_rule(&default_settings().rules, name, path).map(|r| r.id.clone())
}

#[test]
fn defaults_match_real_install_paths() {
    let base = r"C:\Users\u\AppData\Local\Programs\antigravity";
    assert_eq!(id("language_server.exe", Some(&format!(r"{base}\resources\bin\language_server.exe"))).as_deref(), Some("antigravity"));
    assert_eq!(id("agy.exe", Some(r"C:\Users\u\AppData\Local\agy\bin\agy.exe")).as_deref(), Some("agy"));
    assert_eq!(id("claude.exe", None).as_deref(), Some("claude"));
    assert_eq!(id("codex.exe", None).as_deref(), Some("codex"));
    assert_eq!(id("Cursor.exe", None).as_deref(), Some("cursor"));
    assert_eq!(id("language_server.exe", Some(r"C:\other\language_server.exe")), None);
    assert_eq!(id("language_server.exe", None), None);
}

#[test]
fn matching_tolerates_how_people_type_rules() {
    let rule = |name: &str, path: &str| Rule { id: "x".into(), label: "X".into(), enabled: true,
        process_name: name.into(), path_contains: path.into() };
    let s = sanitize_settings(MonitorSettings { enabled: true, threshold_gb: 5,
        rules: vec![rule(" cursor ", ""), ] });
    assert!(match_rule(&s.rules, "Cursor.exe", None).is_some());
    let s = sanitize_settings(MonitorSettings { enabled: true, threshold_gb: 5,
        rules: vec![rule("", "\"C:/Tools/MyAI/\"")] });
    assert!(match_rule(&s.rules, "a.exe", Some(r"c:\tools\myai\a.exe")).is_some());
}

#[test]
fn both_fields_must_match_disabled_rules_are_skipped_and_first_wins() {
    let mut s = default_settings();
    s.rules[1].enabled = false;
    assert!(match_rule(&s.rules, "agy.exe", None).is_none());
    s.rules[0].process_name = "language_server.exe".into();
    assert!(match_rule(&s.rules, "Antigravity.exe", Some(r"C:\antigravity\Antigravity.exe")).is_none());
}

#[test]
fn sanitize_clamps_and_drops() {
    let mut s = default_settings();
    s.threshold_gb = 0;
    s.rules.push(Rule { id: "".into(), label: "".into(), enabled: true, process_name: "".into(), path_contains: "  ".into() });
    s.rules.push(Rule { id: "agy".into(), label: "".into(), enabled: true, process_name: "foo.exe".into(), path_contains: "".into() });
    let out = sanitize_settings(s);
    assert_eq!(out.threshold_gb, 1);
    assert_eq!(out.rules.len(), 6);
    assert_ne!(out.rules[5].id, "agy");
    assert_eq!(out.rules[5].label, "foo.exe");
    assert_eq!(sanitize_settings(MonitorSettings { threshold_gb: 5000, ..default_settings() }).threshold_gb, 1000);
}
```

- [ ] **Step 2: 執行 `cargo test --manifest-path src-tauri/Cargo.toml write_monitor::rules`**，預期編譯失敗（找不到型別與函式）。
- [ ] **Step 3: 實作。** 預設規則 `(id, label, process_name, path_contains)`：`("antigravity","Antigravity","","\antigravity\")`、`("agy","agy","agy.exe","")`、`("claude","Claude","claude.exe","")`、`("codex","Codex","codex.exe","")`、`("cursor","Cursor","Cursor.exe","")`，全部啟用；`enabled: true`、`threshold_gb: 5`。修正：trim、去掉路徑兩端引號、`/` 換成 `\`、非空的執行檔名稱缺 `.exe` 就補上、兩欄皆空的規則丟棄、空或重複的 id 改成未使用的 `rule-N`、空 label 用執行檔名稱（沒有就用路徑字串）。比對不分大小寫。
- [ ] **Step 4: 再跑一次**，預期全部 PASS。
- [ ] **Step 5: Commit** `feat(write-monitor): add process rules and settings`

---

### Task 2: 歸屬與差值

**Files:**
- Create: `src-tauri/src/write_monitor/accounting.rs`

**Interfaces — Consumes:** Task 1。**Produces:**

```rust
pub struct ProcSample { pub pid: u32, pub parent_pid: u32, pub exe_name: String,
    pub path: Option<String>, pub created_ms: Option<u64>, pub write_bytes: Option<u64> } // None = 讀不到
pub struct Clock { pub unix_ms: u64, pub today: String } // today = 本地 "YYYY-MM-DD"
pub struct Alert { pub rule_id: String, pub label: String, pub bytes_1h: u64, pub threshold_gb: u32 }
pub struct TickOutcome { pub alerts: Vec<Alert>, pub finished_day: Vec<DayRecord> }

// 以下 Serialize + Deserialize，camelCase
#[derive(Default)] pub struct ToolState { pub buckets: BTreeMap<u64, (u64, u64)>, // 分鐘 -> (本身, 子程序)
    pub today_own: u64, pub today_child: u64, pub own_exceeded: bool, pub child_exceeded: bool,
    pub last_alert_ms: Option<u64> }
#[derive(Default)] pub struct MonitorState { pub date: String, pub tools: BTreeMap<String, ToolState> }
pub struct DayRecord { pub date: String, pub rule_id: String, pub label: String,
    pub own_bytes: u64, pub child_bytes: u64, pub own_exceeded: bool, pub child_exceeded: bool }

// 以下只需 Serialize，camelCase
pub struct ToolRow { pub rule_id: String, pub label: String, pub own_1h: u64, pub child_1h: u64,
    pub own_today: u64, pub child_today: u64, pub own_over: bool, pub child_over: bool,
    pub own_exceeded_today: bool, pub child_exceeded_today: bool, pub running: bool }
pub struct MonitorView { pub supported: bool, pub enabled: bool, pub threshold_gb: u32, pub today: String,
    pub rows: Vec<ToolRow>, pub unreadable_count: u32, pub any_own_over: bool }

impl Monitor {
    pub fn new(settings: MonitorSettings, state: MonitorState, started_ms: u64) -> Self;
    pub fn set_settings(&mut self, settings: MonitorSettings);
    pub fn reset_tracking(&mut self, started_ms: u64); // 監控重新開啟時用
    pub fn tick(&mut self, samples: &[ProcSample], clock: &Clock) -> TickOutcome;
    pub fn view(&self, now_ms: u64) -> MonitorView;
    pub fn state(&self) -> &MonitorState;
}
```

本任務做歸屬、差值、`today_*`、`own_1h`/`child_1h`（寫進分鐘 bucket 後加總）與 `rows`、`unreadable_count`。過期、提醒、跨日在 Task 3。

歸屬規則（簽名看不出來的部分）：

- 程序 key = `(pid, created_ms.unwrap_or(0))`。每個看過的程序都記前一次的 `write_bytes`，不只已歸屬的。
- owner：自己符合規則 → `(rule, 本身)`；否則沿 `parent_pid` 往上找 → `(rule, 子程序)`。父程序 `created_ms` 晚於子程序即停止（任一方為 None 則接受）；用 visited 集合防迴圈。
- owner 一旦決定就沿用到該 key 消失；尚未歸屬的每次重試。
- `set_settings` 清掉所有 owner 重算；例外：父程序已不在樣本中的子程序，若原規則仍存在且啟用就保留原 owner。前值一律保留。已刪除規則的 `ToolState` 丟棄。

- [ ] **Step 1: 寫失敗的測試**

```rust
use crate::write_monitor::{rules::default_settings, GIB};
const MIN: u64 = 60_000;
const T0: u64 = 29_000_000 * MIN;

fn clk(min: u64) -> Clock { Clock { unix_ms: T0 + min * MIN, today: "2026-12-15".into() } }
fn mon() -> Monitor { Monitor::new(default_settings(), MonitorState::default(), T0) }
fn p(pid: u32, ppid: u32, name: &str, created: u64, gib: u64) -> ProcSample {
    ProcSample { pid, parent_pid: ppid, exe_name: name.into(), path: None,
                 created_ms: Some(created), write_bytes: Some(gib * GIB) }
}
fn row(m: &Monitor, id: &str, min: u64) -> ToolRow {
    m.view(clk(min).unix_ms).rows.into_iter().find(|r| r.rule_id == id).expect("row")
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
```

- [ ] **Step 2: 執行 `… write_monitor::accounting`**，預期編譯失敗。
- [ ] **Step 3: 依上面的 Interfaces 與歸屬規則實作。** `rows` 依規則清單順序，只含執行中、今天有寫入或最近 1 小時有寫入的工具；`enabled` 為 false 時 `rows` 為空、`any_own_over` 為 false；`supported` 一律 `true`（非 Windows 由 runtime 覆寫）。
- [ ] **Step 4: 再跑一次**，預期 PASS。
- [ ] **Step 5: Commit** `feat(write-monitor): attribute writes to AI tools`

---

### Task 3: 滾動視窗、提醒、跨日

**Files:**
- Modify: `src-tauri/src/write_monitor/accounting.rs`

**Interfaces — Produces:** `pub fn roll_over(&mut self, clock: &Clock) -> Vec<DayRecord>`（`tick` 內部第一步呼叫；監控關閉時由 engine 直接呼叫）。

- `roll_over`：`state.date` 非空且不等於 `clock.today` 時，為每條啟用的規則與每個有資料的工具各產生一筆 `DayRecord`（沒寫入也給 0，這樣「有開但沒寫」和「沒開」分得出來），清掉 `today_*` 與兩個 exceeded，並把 `date` 設為空字串。`tick` 之後把 `date` 設為今天。
- 最近 1 小時 = 分鐘 `now-59 ..= now`；範圍外的 bucket 在 `tick` 時丟棄。
- `own_over` = `own_1h > threshold_gb * GIB`。成立時設 `own_exceeded`，且 `last_alert_ms` 為 None 或距今 ≥ 3_600_000 ms 才發 `Alert`。`child_over` 只設 `child_exceeded`。

- [ ] **Step 1: 寫失敗的測試**（沿用 Task 2 的 helper）

```rust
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
```

- [ ] **Step 2: 執行 `… write_monitor::accounting`**，預期新測試失敗。
- [ ] **Step 3: 實作。**
- [ ] **Step 4: 再跑一次**，預期全部 PASS。
- [ ] **Step 5: Commit** `feat(write-monitor): add rolling window, alerts and day rollover`

---

### Task 4: 儲存與 engine

**Files:**
- Create: `src-tauri/src/write_monitor/store.rs`, `src-tauri/src/write_monitor/engine.rs`

**Interfaces — Produces:**

```rust
// store.rs；檔名 write-monitor.json / write-monitor-state.json / write-monitor-history.json
pub fn load_settings(dir: &Path) -> MonitorSettings;   // 缺檔或損毀 -> 預設；一律 sanitize
pub fn save_settings(dir: &Path, s: &MonitorSettings) -> Result<(), String>;
pub fn load_state(dir: &Path) -> MonitorState;          // 缺檔或損毀 -> default
pub fn save_state(dir: &Path, s: &MonitorState) -> Result<(), String>;
pub fn load_history(dir: &Path) -> Vec<DayRecord>;
pub fn save_history(dir: &Path, h: &[DayRecord]) -> Result<(), String>;
pub fn archive(history: &mut Vec<DayRecord>, new: Vec<DayRecord>);
pub fn prune(history: &mut Vec<DayRecord>, today: &str) -> bool; // 有刪東西回 true

// engine.rs
impl Engine {
    pub fn load(dir: PathBuf, started_ms: u64) -> Self;
    pub fn settings(&self) -> &MonitorSettings;
    pub fn step(&mut self, samples: &[ProcSample], clock: &Clock) -> Vec<Alert>; // 關閉時忽略 samples
    pub fn apply_settings(&mut self, s: MonitorSettings, now_ms: u64) -> Result<MonitorSettings, String>;
    pub fn view(&self, now_ms: u64) -> MonitorView;
    pub fn history(&self) -> Vec<DayRecord>; // 過去日期，新的在前
    pub fn flush(&mut self);
}
```

- 寫檔：寫到 `<name>.<本程序 PID>.tmp` 再 `std::fs::rename`。失敗只記 `eprintln!`，下次重試。
- `archive`：同 `(date, rule_id)` 時位元組取 `max`、旗標取 OR。
- `prune`：保留 `date >= today - 29 天`。不引入日期套件，用 days-from-civil 換算。
- `Engine::step`：有 `finished_day` 時先 `archive` + `prune` + 寫歷史檔，成功後才寫狀態檔。之後狀態檔最多每 300_000 ms 寫一次，且內容有變才寫。第一次 `step` 也做一次 `prune`。
- `apply_settings`：sanitize、存檔、`set_settings`；由關閉變開啟時呼叫 `reset_tracking(now_ms)`；刪除的規則一併從歷史清掉。

- [ ] **Step 1: 寫失敗的測試**（暫存目錄用 `std::env::temp_dir().join(format!("hm-wm-{}-{name}", std::process::id()))`，開頭先清空）

```rust
fn rec(date: &str, own: u64, exceeded: bool) -> DayRecord {
    DayRecord { date: date.into(), rule_id: "agy".into(), label: "agy".into(), own_bytes: own,
                child_bytes: 0, own_exceeded: exceeded, child_exceeded: false }
}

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
fn two_writers_never_leave_a_corrupt_file() {
    let dir = temp("race");
    let threads: Vec<_> = (0..2).map(|_| { let d = dir.clone(); std::thread::spawn(move || {
        for _ in 0..200 { let _ = save_settings(&d, &default_settings()); }
    })}).collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    let raw = std::fs::read_to_string(dir.join("write-monitor.json")).unwrap();
    assert!(serde_json::from_str::<MonitorSettings>(&raw).is_ok());
}
```

兩個執行緒共用 PID，因此暫存檔名再加一個行程內遞增序號。

`engine.rs` 測試：

```rust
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
```

（`p`、`clk`、`temp`、`rec` 放到 `write_monitor/mod.rs` 的 `#[cfg(test)] pub mod testutil` 共用。）

- [ ] **Step 2: 執行 `… write_monitor`**，預期新測試編譯失敗。
- [ ] **Step 3: 實作兩個檔案。**
- [ ] **Step 4: 再跑一次**，預期全部 PASS。
- [ ] **Step 5: Commit** `feat(write-monitor): persist settings, state and 30-day history`

---

### Task 5: Windows 取樣

**Files:**
- Create: `src-tauri/src/write_monitor/sampler.rs`
- Modify: `src-tauri/Cargo.toml`（`windows-sys` features 加 `"Win32_System_Diagnostics_ToolHelp"`）

**Interfaces — Produces:**

```rust
impl Sampler {
    pub fn new() -> Self;
    pub fn sample(&mut self) -> Vec<ProcSample>;
}
pub fn now_ms() -> u64;          // Unix ms
pub fn local_date() -> String;   // GetLocalTime -> "YYYY-MM-DD"
```

`CreateToolhelp32Snapshot` 列舉（略過 PID 0）。新 PID 用 `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` 開啟並保留 handle，取 `QueryFullProcessImageNameW`、`GetProcessTimes`；每次用 `GetProcessIoCounters().WriteTransferCount`。PID 從清單消失時，用保留的 handle 再讀一次、放進本次結果，然後 `CloseHandle`。開不了的程序仍要回傳，三個 `Option` 為 None。`Drop` 關掉所有 handle。

- [ ] **Step 1: 寫失敗的測試**

```rust
#[test]
fn sees_own_writes() {
    let mut s = Sampler::new();
    let me = std::process::id();
    let read = |s: &mut Sampler| s.sample().into_iter().find(|p| p.pid == me).unwrap().write_bytes.unwrap();
    let before = read(&mut s);
    let file = std::env::temp_dir().join(format!("hm-sampler-{me}.bin"));
    std::fs::write(&file, vec![1u8; 8 << 20]).unwrap();
    let after = read(&mut s);
    let _ = std::fs::remove_file(&file);
    assert!(after - before >= 8 << 20);
}

#[test]
fn an_exited_process_is_read_one_last_time() {
    let mut s = Sampler::new();
    let mut child = std::process::Command::new("cmd").args(["/c", "ping -n 3 127.0.0.1 >nul"]).spawn().unwrap();
    let pid = child.id();
    assert!(s.sample().iter().any(|p| p.pid == pid));
    child.wait().unwrap();
    assert!(s.sample().iter().any(|p| p.pid == pid && p.write_bytes.is_some()));
    assert!(!s.sample().iter().any(|p| p.pid == pid));
}
```

- [ ] **Step 2: 執行 `… write_monitor::sampler`**，預期編譯失敗。
- [ ] **Step 3: 實作。** 模組宣告加 `#[cfg(windows)]`。
- [ ] **Step 4: 再跑一次**，預期 PASS。
- [ ] **Step 5: Commit** `feat(write-monitor): sample Windows process write counters`

---

### Task 6: 背景執行緒、指令、通知

**Files:**
- Create: `src-tauri/src/write_monitor/runtime.rs`
- Modify: `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml`（`tauri-plugin-notification = "2"`）

**Interfaces — Consumes:** `Engine`、`Sampler`。**Produces（前端依賴）:**

- 事件 `"write-monitor"`，payload `MonitorView`，每秒一次；關閉時只在狀態改變時送。
- 指令：`get_write_monitor_view() -> MonitorView`、`get_write_monitor_settings() -> MonitorSettings`、`save_write_monitor_settings(settings) -> Result<MonitorSettings, String>`（存後送事件 `"write-monitor-settings-changed"`）、`reset_write_monitor_rules() -> Result<MonitorSettings, String>`（只還原規則清單）、`get_write_monitor_history() -> Vec<DayRecord>`、`test_write_notification() -> Result<(), String>`。
- `pub fn alert_text(locale: Locale, alert: &Alert) -> (String, String)`、`pub fn start(app: &AppHandle, dir: PathBuf)`、`pub fn flush(app: &AppHandle)`。

- [ ] **Step 1: 寫失敗的測試**

```rust
#[test]
fn alert_text_is_localized() {
    let a = Alert { rule_id: "agy".into(), label: "agy".into(), bytes_1h: 15_246_000_000, threshold_gb: 5 };
    assert_eq!(alert_text(Locale::ZhTw, &a),
        ("AI 寫入量偏高".into(), "agy 最近 1 小時寫入 14.2 GB（門檻 5 GB）".into()));
    assert_eq!(alert_text(Locale::En, &a),
        ("High AI write volume".into(), "agy wrote 14.2 GB in the last hour (limit 5 GB)".into()));
}
```

- [ ] **Step 2: 執行 `… write_monitor::runtime`**，預期編譯失敗。
- [ ] **Step 3: 實作。** 獨立執行緒每秒 `sample → step → 發通知 → emit`，`Sampler` 在執行緒內建立（handle 不是 `Send`）；`Engine` 以 `Arc<Mutex<_>>` 放進 `app.manage`，持鎖期間不取樣。關閉時不呼叫 `sample`。非 Windows：`start` 不開執行緒，view 回 `supported: false`。通知用 `NotificationExt`，語言取 `AppState.layout`，失敗只記 log。`lib.rs`：註冊 plugin 與指令、`setup` 內以 `app_config_dir()` 呼叫 `start`、把結尾改成 `.build(...)?.run(...)` 並在 `RunEvent::Exit` 呼叫 `flush`。
- [ ] **Step 4: 執行 `cargo test --manifest-path src-tauri/Cargo.toml --workspace`**，預期全部 PASS。
- [ ] **Step 5: 查證通知外觀。** `npm run tauri dev`，在 DevTools 呼叫 `test_write_notification`；記下開發模式顯示的名稱與圖示，若與 spec §7 不符就改 spec。
- [ ] **Step 6: Commit** `feat(write-monitor): run monitor thread and send notifications`

---

### Task 7: 前端型別、純函式、文字

**Files:**
- Create: `src/lib/writeMonitor.ts`, `src/lib/writeMonitor.test.ts`
- Modify: `src/types.ts`, `src/lib/i18n.ts`, `src/lib/i18n.test.ts`

**Interfaces — Produces:**

```ts
// types.ts：WriteRule, WriteMonitorSettings, WriteToolRow, WriteMonitorView, WriteDayRecord
// 欄位為 Task 1、2 對應結構的 camelCase（例 own1h, child1h, ownToday, ownExceededToday）
export type PageId = "page1" | "page2" | "writes";

// writeMonitor.ts
export function formatGb(bytes: number): string;
export function nextPage(current: PageId, hasPage2: boolean, hasWrites: boolean): PageId;
export interface HistoryCell { total: number; own: number; child: number; exceeded: boolean }
export function buildHistoryTable(history: WriteDayRecord[], view: WriteMonitorView, rules: WriteRule[]):
  { columns: { ruleId: string; label: string }[]; rows: { date: string; cells: (HistoryCell | null)[] }[] };

// i18n.ts：LocaleMessages.writes: WriteMonitorMessages
```

Rust 序列化出的欄位名要和 TS 一致：`own_1h` 以 camelCase 序列化為 `own1h`，先在 Rust 測試確認一次，不符就加 `#[serde(rename)]`。

`writes` 的內容（key：en / zh-TW）：

| key | en | zh-TW |
|---|---|---|
| tab | Write Monitor | 寫入監控 |
| pageTitle | AI Writes | AI 寫入 |
| pageShort | AI | AI |
| own1h | Own 1h | 本身 1h |
| child1h | Spawned 1h | 叫起來 1h |
| today | Today | 今天 |
| empty | No AI tools detected | 目前沒有偵測到 AI 工具 |
| unreadable | {n} processes unreadable | {n} 個程序讀不到 |
| enable | Enable monitoring | 啟用監控 |
| threshold | Limit per hour (GB) | 每小時門檻 (GB) |
| rulesHeading | Watched tools | 監控清單 |
| ruleName | Name | 顯示名稱 |
| ruleProcess | Executable | 執行檔名稱 |
| rulePath | Path contains | 路徑包含 |
| addRule | Add | 新增 |
| removeRule | Remove | 刪除 |
| restoreRules | Restore defaults | 還原預設 |
| testNotification | Test notification | 測試通知 |
| note | Counts include inter-process transfers, so they run higher than actual disk writes. | 數字包含程序間傳輸，會高於實際寫入硬碟的量。 |
| historyHeading | Daily totals (30 days) | 每日紀錄（30 天） |
| date | Date | 日期 |
| ownLabel | Own | 本身 |
| childLabel | Spawned | 叫起來的程式 |

- [ ] **Step 1: 寫失敗的測試**

```ts
const G = 1024 ** 3;
it("formats gigabytes", () => {
  assert.equal(formatGb(0), "0.0 G");
  assert.equal(formatGb(14.2 * G), "14.2 G");
  assert.equal(formatGb(120.4 * G), "120 G");
});
it("cycles pages and skips missing ones", () => {
  assert.equal(nextPage("page1", true, true), "page2");
  assert.equal(nextPage("page2", true, true), "writes");
  assert.equal(nextPage("writes", true, true), "page1");
  assert.equal(nextPage("page1", false, true), "writes");
  assert.equal(nextPage("page1", false, false), "page1");
});
it("builds history newest first with today from the live view", () => {
  const rules = [
    { id: "agy", label: "agy", enabled: true, processName: "agy.exe", pathContains: "" },
    { id: "claude", label: "Claude", enabled: true, processName: "claude.exe", pathContains: "" },
  ];
  const history = [{ date: "2026-12-14", ruleId: "agy", label: "agy", ownBytes: 90 * G,
    childBytes: 6 * G, ownExceeded: true, childExceeded: false }];
  const view = { supported: true, enabled: true, thresholdGb: 5, today: "2026-12-15",
    unreadableCount: 0, anyOwnOver: false, rows: [] };
  const t = buildHistoryTable(history, view, rules);
  assert.deepEqual(t.rows.map((r) => r.date), ["2026-12-15", "2026-12-14"]);
  assert.equal(t.rows[0].cells[0]?.total, 0);
  assert.deepEqual(t.rows[1].cells[0], { total: 96 * G, own: 90 * G, child: 6 * G, exceeded: true });
  assert.equal(t.rows[1].cells[1], null);
});
```

`i18n.test.ts` 加一個：`en` 與 `zh-TW` 的 `writes` key 完全相同且沒有空字串。

- [ ] **Step 2: 執行 `node --test src/lib/writeMonitor.test.ts src/lib/i18n.test.ts`**，預期 FAIL。
- [ ] **Step 3: 實作。** `formatGb`：小於 100 G 一位小數，以上取整數。
- [ ] **Step 4: 再跑一次與 `npm run check`**，預期 PASS。
- [ ] **Step 5: Commit** `feat(write-monitor): add frontend types, helpers and strings`

---

### Task 8: 浮窗第三頁與紅框

**Files:**
- Create: `src/lib/WritesPage.svelte`
- Modify: `src/App.svelte`, `src/app.css`

**Interfaces — Consumes:** Task 6 事件與指令、Task 7。**Produces:** `<WritesPage view={WriteMonitorView} messages={WriteMonitorMessages} />`

- `App.svelte`：`onMount` 取 `get_write_monitor_view` 並 `listen("write-monitor")`；`hasWrites = view.supported && view.enabled`。
- `handleWheel` 與頁尾按鈕改用 `nextPage`；按鈕在 `hasPage2 || hasWrites` 時顯示，段落為 P1、P2（有才顯示）、AI（`anyOwnOver` 時前面加 `⚠`）。現有「沒有 P2 就回 P1」的 effect 一併涵蓋「監控關閉就回 P1」。重新量高的 effect 追蹤 view。超標不自動切頁。
- `WritesPage`：四欄（工具、`own1h`、`child1h`、`ownToday + childToday`）；超標的格子前加 `⚠` 並用 `#f87171`；`unreadableCount > 0` 時底部顯示 `unreadable`。字級沿用 `calc(Npx * var(--hm-font-scale))`，放在既有 `panel-scroll` 容器內。
- `app.css`：`.glass-shell.write-alert, .glass-shell.write-alert.is-expanded { border-color: #f87171; }`，放在 `.is-expanded` 規則之後；`anyOwnOver` 時加上 class。狀態圓點不動。

- [ ] **Step 1: 實作。**（純版面，邏輯已由 Task 7 測過。）
- [ ] **Step 2: 執行 `npm run check` 與 `node --test src/lib/*.test.ts`**，預期 0 errors、全部 PASS。
- [ ] **Step 3: `npm run tauri dev` 目視檢查並截圖：** 收合與展開、有無 P2、`fontScale` 0.85 與 1.35、五個工具同時有資料。預期不超出 `356×296`、欄位不重疊。
- [ ] **Step 4: Commit** `feat(write-monitor): show AI writes page and alert border`

---

### Task 9: 設定分頁

**Files:**
- Create: `src/lib/WriteMonitorTab.svelte`
- Modify: `src/SettingsApp.svelte`

**Interfaces — Consumes:** Task 6 指令、Task 7。

- `SettingsApp.svelte`：`activeTab` 加 `"writes"` 與第三顆分頁按鈕；`view.supported` 為 false 時不顯示。在此分頁時隱藏標題列的 `resetDefault`（它會還原版面，容易誤按）。
- `WriteMonitorTab`：開關、門檻（number，1–1000）、規則清單（啟用、三個欄位、刪除）、新增、還原預設、測試通知、`note`、每日表格（日期顯示 `MM/DD`；超標格前加 `⚠`；格子 `title` 顯示本身與叫起來的程式各多少；`null` 顯示 `—`）。分頁內捲動。
- 儲存時機：開關與刪除立即；文字與數字欄位在 `change`（離開欄位或 Enter）時，不要每打一個字就存，避免半截的規則生效並丟掉歷史。儲存後以回傳值覆蓋畫面。新增的規則先只留在畫面上，填了執行檔或路徑才送出。
- 表格資料：掛載時 `get_write_monitor_history`，`view.today` 改變或設定儲存後重抓；今天那列跟著 `write-monitor` 事件更新。

- [ ] **Step 1: 實作。**
- [ ] **Step 2: 執行 `npm run check`**，預期 0 errors。
- [ ] **Step 3: `npm run tauri dev` 檢查：** 新增 → 改名 → 刪除 → 還原預設，重開程式後保持；兩種語言在 `740×560` 內不破版。
- [ ] **Step 4: Commit** `feat(write-monitor): add settings tab with daily history`

---

### Task 10: 端對端驗收

**Files:**
- Create: `scripts/write-test.ps1`
- Modify: `README.md`（功能說明一段）

- [ ] **Step 1: 建立測試腳本**

```powershell
# 寫約 1.2 GB 暫存檔後刪除；停 5 秒讓取樣抓得到
$f = Join-Path $env:TEMP "hm-write-test.bin"
$buf = New-Object byte[] (64MB)
$s = [IO.File]::Create($f)
1..19 | ForEach-Object { $s.Write($buf, 0, $buf.Length) }
$s.Close()
Start-Sleep 5
"WriteTransferCount GB: {0:N2}" -f ((Get-CimInstance Win32_Process -Filter "ProcessId=$PID").WriteTransferCount / 1GB)
Remove-Item $f
Start-Sleep 5
```

- [ ] **Step 2: 本身超標。** 設定新增規則 `powershell.exe`、門檻 1，執行 `powershell -File scripts/write-test.ps1`。預期：一次通知、紅框、面板數字與腳本印出的值相差 0.1 G 內。
- [ ] **Step 3: 子程序超標。** 規則改成 `cmd.exe`（重開程式清掉冷卻與視窗前，先刪掉 `write-monitor-state.json`），執行 `cmd /c powershell -File scripts\write-test.ps1`。預期：面板「叫起來 1h」標 `⚠`，沒有通知、沒有紅框。
- [ ] **Step 4: 負擔。** 監控開、關各取 60 秒 Hover Monitor 的 `TotalProcessorTime` 差值，增加須低於 0.6 秒；狀態檔大小 × 288 須低於 10 MB。
- [ ] **Step 5: 全部檢查。** `cargo test --manifest-path src-tauri/Cargo.toml --workspace`、`node --test src/lib/*.test.ts`、`npm run check`、`npm run tauri build -- --no-bundle`。Linux 建置在這台機器上沒辦法驗證，在回報中註明。
- [ ] **Step 6: 移除測試規則、Commit** `docs(write-monitor): add verification script and README notes`
