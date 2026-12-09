# Custom Layout & Settings Window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add HWiNFO-style per-metric checkboxes, 2-column drag-and-drop reordering (vertical, horizontal, and 1/2-column span toggle) across two customizable expanded pages, and an extensible `en` / `zh-TW` language switcher via an independent dark-glass Settings window synced live to the main overlay.

**Architecture:** Rust owns `LayoutConfig` persistence (`<app_config_dir>/layout.json`), dynamic default seeding from `TelemetrySnapshot`, localized system-tray labels, and a second `"settings"` `WebviewWindow` (`?window=settings`) sharing the Svelte bundle. Frontend shares a typed i18n dictionary (`src/lib/i18n.ts`) and metric catalog/grid helper (`src/lib/metrics.ts`) between `src/App.svelte` (dynamic 2-column expanded panel) and `src/SettingsApp.svelte` (grouped checklist + live 2-column pointer drag editor matching Figma `29:81` / `29:193`).

**Tech Stack:** Tauri v2 (`WebviewWindowBuilder`, `app_config_dir`), Rust (`serde`, `serde_json`), Svelte 5 (`$state`, `$derived`, `$effect`), Tailwind CSS v4, TypeScript, Node 26 native test runner (`node --test`).

**Spec:** [2026-12-04-custom-layout-settings-design.md](../specs/2026-12-04-custom-layout-settings-design.md)  
**Figma Reference (`04 · Settings & Custom Layout`):** `https://www.figma.com/design/kHJdJbK1UjdodouOM1a9sr` (Page `27:13`, Settings Window `29:81`, Expanded Card Option A `29:193`)

## Global Constraints
- Preserve the fixed `356 × 296` Windows transparent canvas (`EDGE_INSET = 8.0`, `EXPANDED_WIDTH = 296`) in `src-tauri/src/lib.rs` and `src/App.svelte`. Total expanded panel height (header + metric grid + footer + open `Menu` drawer) must stay `<= 280 px` (cap metric grid scroll container at `max-height: 196px`).
- Do **not** alter the collapsed Pill or Edge Tab rendering/sizing.
- Support `"en"` and `"zh-TW"` via an extensible dictionary structure across Settings window, Expanded card, and Rust Tray menu.
- Do not introduce deep sensor trees, custom thresholds, or confirmation modals; edits save and sync immediately.
- Visual parity with Figma `29:81` and `29:193` (Option A): dark glass surface `rgba(23, 28, 41, 0.96)`, `16px` radius, `1px solid rgba(255,255,255,0.24)` border, GPU `#6EE7B7` (`emerald-300`), CPU `#67E8F9` (`cyan-300`), Power/FPS `#FBBF24` (`amber-400`), Hot `#F87171` (`red-400`), primary `#F4F4F5`, muted `#A1A1AA`, `tabular-nums` monospace numeric values.

## Review Focus
- Corrupt, partial, or missing `layout.json` and unknown metric IDs must fall back cleanly to dynamic defaults or ignore unknown IDs without crashing or rendering a blank card (pinned in Task 1 & Task 4).
- Temporarily absent dynamic metrics (`disk:D:` unmounted or `fan:0` when HWiNFO is closed) must be omitted from the expanded card, hide `[● P1 | ○ P2]` when `page2` has 0 currently-renderable items, stay preserved in `layout.json`, and show an `(Offline / 未偵測)` badge in Settings (pinned in Task 4 & Task 6).
- Pointer drag-and-drop with mixed `span: 1` and `span: 2` items must move items accurately up/down/left/right without duplicating or dropping items (pinned in Task 4 & Task 6).
- Mouse wheel over an overflowing expanded metric grid must scroll vertically rather than flipping pages, while wheeling when content fits (or over header/footer) toggles `page1` ↔ `page2` when Page 2 is active (pinned in Task 5).
- Switching `locale` (`en` ↔ `zh-TW`) must immediately update Settings UI, main overlay card, and system tray menu text, and persist across restarts (pinned in Task 2, Task 3, Task 5, Task 6).

---

### Task 1: Rust `LayoutConfig` Persistence, Dynamic Seeding & Telemetry Cap Lift

**Files:**
- Create: `src-tauri/src/config.rs`
- Modify: `src-tauri/src/telemetry/win_io.rs:19,213`
- Modify: `src-tauri/src/telemetry/win_sensors.rs:44,62`
- Modify: `src-tauri/src/lib.rs` (`mod config;`)

**Interfaces:**
- Produces in `src-tauri/src/config.rs`:
  - `pub enum Locale { #[serde(rename = "en")] En, #[serde(rename = "zh-TW")] ZhTw }` (with `Default::default() -> Locale::En`)
  - `pub struct LayoutItem { pub id: String, pub span: u8 }` (`#[serde(rename_all = "camelCase")]`)
  - `pub struct LayoutConfig { pub version: u32, pub locale: Locale, pub page1: Vec<LayoutItem>, pub page2: Vec<LayoutItem> }` (`#[serde(rename_all = "camelCase")]`)
  - `pub fn default_layout_from_snapshot(snap: &TelemetrySnapshot, locale: Locale) -> LayoutConfig`
  - `pub fn load_or_init_config(path: &Path, snap: &TelemetrySnapshot) -> LayoutConfig`
  - `pub fn save_config(path: &Path, config: &LayoutConfig) -> Result<(), String>`
  - `pub fn sanitize_config(config: LayoutConfig) -> LayoutConfig` (clamps `span` to `1 | 2`, `version = 1`, deduplicates IDs within each page)

- [ ] **Step 1: Write failing unit tests in `src-tauri/src/config.rs`**
  - `test_roundtrip_config_json`: serializes a `LayoutConfig` with `Locale::ZhTw`, `page1`, and `page2` to temp file via `save_config` and reads it back via `load_or_init_config`, asserting exact equality.
  - `test_missing_or_corrupt_file_falls_back_to_snapshot_default`: passes a non-existent path and a file containing `"{bad json"` to `load_or_init_config(&path, &sample_snap)` where `sample_snap` has 2 disks (`C:`, `E:`) and 1 fan; asserts `version == 1`, `locale == Locale::En`, `page1` has the 12 Core items (`span: 1`), and `page2` seeds `gpu_fan`, `fan:0`, `disk:C:`, `disk:E:`, `network`, `gpu_enc_dec`, `uptime`.
  - `test_default_seeds_disk_c_fallback_when_no_disks_or_fans`: passes `TelemetrySnapshot::default()` and asserts `page2` contains `disk:C:` (not `disk:D:`) and zero `fan:*` items.
  - `test_sanitize_clamps_span_and_dedups_per_page`: passes `span: 9` and duplicate `"gpu_temp"` on `page1`; asserts `span` becomes `2` (or `1` for `0`) and duplicates are stripped while keeping order.

- [ ] **Step 2: Run Rust tests to confirm failure before implementation**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml config` (in VS Developer environment if `link.exe` is not on PATH).
  - Expected: FAIL (`module config not found`).

- [ ] **Step 3: Implement `src-tauri/src/config.rs`, declare `mod config;` in `src-tauri/src/lib.rs`, and lift UI caps in `win_io.rs` & `win_sensors.rs`**
  - In `win_io.rs:19`: change `const MAX_UI_DRIVES: usize = 2;` to `const MAX_UI_DRIVES: usize = 8;`.
  - In `win_sensors.rs:44,62`: change `.take(3)` to `.take(8)`.
  - In `config.rs`: create parent directories (`std::fs::create_dir_all`) in `save_config`; seed `page2` dynamic `fan:0..N` (up to 2) and `disk:<letter>` (up to 2, fallback `disk:C:`) in `default_layout_from_snapshot`.

- [ ] **Step 4: Run Rust tests and compiler check**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml`
  - Expected: PASS (all `config::tests` and existing `anchor::tests` / `telemetry::tests` pass, 0 errors).

- [ ] **Step 5: Commit**
  - `git add src-tauri/src/config.rs src-tauri/src/lib.rs src-tauri/src/telemetry/win_io.rs src-tauri/src/telemetry/win_sensors.rs`
  - `git commit -m "feat(config): add LayoutConfig persistence and raise disk/fan UI caps"`

---

### Task 2: Tauri Commands, `settings` WebviewWindow, Localized Tray & Capabilities

**Files:**
- Modify: `src-tauri/src/lib.rs:53-66,408-513`
- Modify: `src-tauri/capabilities/default.json`

**Interfaces:**
- Consumes from `config.rs`: `Locale`, `LayoutConfig`, `load_or_init_config`, `save_config`, `default_layout_from_snapshot`, `sanitize_config`.
- Produces Tauri commands & events in `src-tauri/src/lib.rs`:
  - `get_layout_config(state: State<'_, AppState>) -> LayoutConfig`
  - `save_layout_config(app: AppHandle, state: State<'_, AppState>, config: LayoutConfig) -> Result<LayoutConfig, String>`
  - `reset_layout_config(app: AppHandle, state: State<'_, AppState>) -> Result<LayoutConfig, String>`
  - `open_settings(app: AppHandle) -> Result<(), String>`
  - Event `"layout-config-changed"` emitted via `app.emit("layout-config-changed", &saved)` on `save_layout_config` and `reset_layout_config`.
  - Tray item `"settings"` (`Settings...` / `設定...`) plus `TrayMenuItems` stored in `AppState` so `set_text` updates all tray labels immediately when `locale` changes.

- [ ] **Step 1: Write unit test in `src-tauri/src/lib.rs` for tray text mapping (`tray_labels(locale: Locale)`)**
  - `test_tray_labels_en_and_zh_tw`: asserts distinct non-empty localized strings for `pin`, `pill`, `tab`, `snap`, `settings`, `exit` in both `Locale::En` and `Locale::ZhTw`.

- [ ] **Step 2: Run test to verify failure**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml tray_labels`
  - Expected: FAIL (`tray_labels` not found).

- [ ] **Step 3: Update `src-tauri/capabilities/default.json` and `src-tauri/src/lib.rs`**
  - Update `"windows": ["main", "settings"]` in `src-tauri/capabilities/default.json`.
  - Add `layout: Arc<Mutex<LayoutConfig>>`, `config_path: PathBuf`, and `tray_items: Arc<Mutex<Option<TrayMenuItems<tauri::Wry>>>>` to `AppState`.
  - Add `tray_labels(locale: Locale)` and `update_tray_locale(&app, locale)` calling `MenuItem::set_text(...)`.
  - Add `open_settings_window(app: &AppHandle)`: if `app.get_webview_window("settings")` exists, `unminimize()`, `show()`, `set_focus()`; otherwise build `WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("index.html?window=settings".into()))` with `.title("Hover Monitor Settings").inner_size(644.0, 476.0).decorations(false).transparent(true).resizable(false).centered().skip_taskbar(false).always_on_top(false)`.
  - Wire `"settings"` tray menu click to `open_settings_window(app)` and register all 4 new commands in `tauri::generate_handler!`.

- [ ] **Step 4: Run Rust tests & check**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml`
  - Expected: PASS (`tray_labels` and all tests pass).

- [ ] **Step 5: Commit**
  - `git add src-tauri/src/lib.rs src-tauri/capabilities/default.json`
  - `git commit -m "feat(tauri): add settings window, layout commands, and localized tray"`

---

### Task 3: Frontend Types & Extensible i18n Dictionary

**Files:**
- Modify: `src/types.ts`
- Create: `src/lib/i18n.ts`
- Create: `src/lib/i18n.test.ts`

**Interfaces:**
- Produces in `src/types.ts`:
  - `export type Locale = "en" | "zh-TW";`
  - `export type PageId = "page1" | "page2";`
  - `export interface LayoutItem { id: string; span: 1 | 2; }`
  - `export interface LayoutConfig { version: 1; locale: Locale; page1: LayoutItem[]; page2: LayoutItem[]; }`
- Produces in `src/lib/i18n.ts`:
  - `export interface LocaleMessages { ... }` (typed dictionary covering Settings UI, Overlay footer/menu/empty state, Group headers, and Metric `card` / `settings` labels)
  - `export const SUPPORTED_LOCALES: ReadonlyArray<{ id: Locale; shortLabel: string; nativeName: string }>` (`en` → `EN` / `English`, `zh-TW` → `繁中` / `繁體中文`)
  - `export function getMessages(locale: string): LocaleMessages` (falls back cleanly to `"en"` for unknown locale strings)
  - `export function getMetricLabel(locale: string, metricId: string, variant: "card" | "settings"): string` (handles both static IDs and dynamic `disk:<LETTER>`, `disk_free:<LETTER>`, `fan:<INDEX>` using live fan label fallback)

- [ ] **Step 1: Write failing tests in `src/lib/i18n.test.ts`**
  - `test_supported_locales_complete_keys`: verifies `"en"` and `"zh-TW"` dictionaries have identical non-empty keys across UI labels and all static metric IDs (`gpu_temp`, `cpu_temp`, `rtss_fps`, `network`, etc.).
  - `test_get_messages_falls_back_to_en`: `getMessages("fr")` returns the `"en"` dictionary.
  - `test_dynamic_metric_labels_en_and_zh_tw`: verifies `getMetricLabel("zh-TW", "disk:E:", "settings")` includes `"E:"` and `getMetricLabel("en", "disk_free:C:", "card")` formats `"C: Free"`.

- [ ] **Step 2: Run test to verify failure**
  - Run: `node --test src/lib/i18n.test.ts`
  - Expected: FAIL (`Cannot find module './i18n.ts'`).

- [ ] **Step 3: Add types to `src/types.ts` and implement `src/lib/i18n.ts`**
  - Keep `LOCALES: Record<string, LocaleMessages>` cleanly structured so adding a future language only adds one object entry and one item in `SUPPORTED_LOCALES`.

- [ ] **Step 4: Run test & Svelte typecheck**
  - Run: `node --test src/lib/i18n.test.ts` and `npm run check`
  - Expected: PASS (all assertions pass, `svelte-check` 0 errors).

- [ ] **Step 5: Commit**
  - `git add src/types.ts src/lib/i18n.ts src/lib/i18n.test.ts`
  - `git commit -m "feat(i18n): add extensible en and zh-TW dictionary and layout types"`

---

### Task 4: Metric Catalog, Formatting (`span: 1` vs `span: 2`), Dynamic Filtering & Grid Reorder Logic

**Files:**
- Create: `src/lib/metrics.ts`
- Create: `src/lib/metrics.test.ts`

**Interfaces:**
- Produces in `src/lib/metrics.ts`:
  - `export type MetricGroup = "gpu" | "cpu" | "system" | "disks" | "fans";`
  - `export interface MetricSpec { id: string; group: MetricGroup; defaultSpan: 1 | 2; accent: "gpu" | "cpu" | "power"; }`
  - `export interface ResolvedMetricCell { id: string; span: 1 | 2; label: string; valueText: string; colorClass: string; accent: "gpu" | "cpu" | "power"; }`
  - `export interface ChecklistEntry { id: string; group: MetricGroup; label: string; liveValue: string; accent: "gpu" | "cpu" | "power"; offline: boolean; defaultSpan: 1 | 2; }`
  - `export function resolveRenderableCells(items: LayoutItem[], snap: TelemetrySnapshot, locale: Locale): ResolvedMetricCell[]` (skips unknown IDs and currently-absent `disk:*`/`disk_free:*`/`fan:*`; formats `span: 1` compact vs `span: 2` detailed)
  - `export function buildChecklistEntries(activeItems: LayoutItem[], snap: TelemetrySnapshot, locale: Locale): ChecklistEntry[]` (includes static metrics + live `disks` + live `fans` + any saved-but-absent dynamic IDs marked `offline: true`)
  - `export function toggleMetricInPage(items: LayoutItem[], id: string): LayoutItem[]`
  - `export function reorderLayoutItems(items: LayoutItem[], fromIndex: number, toIndex: number): LayoutItem[]`
  - `export function toggleItemSpan(items: LayoutItem[], id: string): LayoutItem[]`

- [ ] **Step 1: Write failing tests in `src/lib/metrics.test.ts`**
  - `test_resolve_renderable_cells_formats_span_1_and_span_2`: verifies `gpu_fan` renders `"65%"` in `span: 1` and `"65% · 1420 RPM"` in `span: 2`; `gpu_enc_dec` renders `"42/12%"` vs `"Enc 42% / Dec 12%"`; `network` renders `"↓12 ↑1.8M"` vs `"↓ 12.4M/s ↑ 1.8M/s"`; `disk:C:` renders `"3% Act"` vs `"3% · R 12M / W 4M"`; `rtss_fps` renders `"--"` (`span: 1`) / `"-- fps"` (`span: 2`) when `fpsText` is `null`.
  - `test_absent_dynamic_metrics_omitted_from_card_but_kept_offline_in_checklist`: passes `items = [{id:"disk:D:",span:2}, {id:"gpu_temp",span:1}]` with `snap.disks = [{letter:"C:", ...}]`; `resolveRenderableCells` returns only `gpu_temp`, while `buildChecklistEntries` marks `disk:D:` with `offline: true` so the user can uncheck/reorder it.
  - `test_unknown_metric_id_ignored_safely`: `resolveRenderableCells([{id:"nonexistent",span:1}], snap, "en")` returns `[]` without throwing.
  - `test_reorder_layout_items_and_toggle_span`: tests moving index `3 -> 0` and `0 -> 2` with mixed `span: 1` and `span: 2` items (no duplicates, exact length preserved), `toggleMetricInPage` adds with `defaultSpan` or removes, and `toggleItemSpan` flips `1 <-> 2`.

- [ ] **Step 2: Run test to verify failure**
  - Run: `node --test src/lib/metrics.test.ts`
  - Expected: FAIL (`Cannot find module './metrics.ts'`).

- [ ] **Step 3: Implement `src/lib/metrics.ts`** reusing `tempClass`, `pctClass`, `fmtRate`, `fmtUptime` from `src/lib/formatters.ts` and `getMetricLabel` from `src/lib/i18n.ts`.

- [ ] **Step 4: Run tests & typecheck**
  - Run: `node --test src/lib/metrics.test.ts` and `npm run check`
  - Expected: PASS.

- [ ] **Step 5: Commit**
  - `git add src/lib/metrics.ts src/lib/metrics.test.ts`
  - `git commit -m "feat(metrics): add metric catalog, span formatters, and grid reorder helpers"`

---

### Task 5: Dynamic 2-Column Expanded Card & Localization in `src/App.svelte`

**Files:**
- Modify: `src/app.css`
- Modify: `src/App.svelte`

**Interfaces:**
- Consumes from Rust: `get_layout_config`, `open_settings`, `"layout-config-changed"` event.
- Consumes from `src/lib/metrics.ts` & `src/lib/i18n.ts`: `resolveRenderableCells`, `getMessages`.

- [ ] **Step 1: Add custom thin scrollbar and 2-column metric grid utilities to `src/app.css`**
  - `.panel-scroll` (`max-height: 196px; overflow-y: auto; scrollbar-width: thin;`) with unobtrusive translucent thumb.
  - `.metric-grid-2col` (`display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 4px 12px;`).

- [ ] **Step 2: Replace hardcoded `Core` / `I/O` metric blocks in `src/App.svelte` with `LayoutConfig`-driven rendering**
  - Keep the collapsed `pill` and `tab` layers and `pillMeasureEl` **completely unchanged**.
  - Add `layoutConfig = $state<LayoutConfig>(...)`, `activePage = $state<PageId>("page1")`, `gridScrollEl = $state<HTMLElement | null>(null)`.
  - On `onMount`: fetch `get_layout_config` and listen to `"layout-config-changed"` to update `layoutConfig`.
  - Derive `page1Cells = $derived(resolveRenderableCells(layoutConfig.page1, snap, layoutConfig.locale))` and `page2Cells = $derived(resolveRenderableCells(layoutConfig.page2, snap, layoutConfig.locale))`.
  - Derive `hasPage2 = $derived(page2Cells.length > 0)`; if `!hasPage2 && activePage === "page2"`, reset `activePage = "page1"`.
  - Render active cells in `.metric-grid-2col.panel-scroll`, applying `col-span-2` when `cell.span === 2`. If `page1Cells.length === 0` and `activePage === "page1"`, show centered localized prompt with an `Open Settings` button.
  - Update `handleWheel(e: WheelEvent)`: if `gridScrollEl && gridScrollEl.scrollHeight > gridScrollEl.clientHeight + 1` and cursor target is inside `gridScrollEl`, let native scroll happen (do not call `e.preventDefault()`); otherwise if `hasPage2`, `e.preventDefault()` and toggle `page1` ↔ `page2`.
  - Localize footer & `Menu` drawer buttons (`Pin/Unpin`, `Edge Tab/Pill`, `Top-Right`, `Settings`, `Exit`) and add localized `Settings` button in footer matching Figma `29:193` (Option A) plus inside `Menu`.

- [ ] **Step 3: Verify typecheck and build**
  - Run: `npm run check` and `npm run build`
  - Expected: PASS with 0 errors/warnings.

- [ ] **Step 4: Commit**
  - `git add src/app.css src/App.svelte`
  - `git commit -m "feat(overlay): render customizable 2-column grid and localized controls"`

---

### Task 6: Independent Dark-Glass Settings Window (`src/SettingsApp.svelte`) & Figma Parity Verification

**Files:**
- Create: `src/SettingsApp.svelte`
- Modify: `src/main.ts`
- Modify: `src/app.css`

**Interfaces:**
- Consumes from Rust: `get_layout_config`, `save_layout_config`, `reset_layout_config`, `get_telemetry`, `"telemetry"`, `"layout-config-changed"`.
- Consumes from `src/lib/metrics.ts` & `src/lib/i18n.ts`: `buildChecklistEntries`, `resolveRenderableCells`, `toggleMetricInPage`, `reorderLayoutItems`, `toggleItemSpan`, `getMessages`, `SUPPORTED_LOCALES`.

- [ ] **Step 1: Add Settings window glass tokens/styles to `src/app.css` matching Figma `29:81`**
  - `.settings-shell`: `rgba(23, 28, 41, 0.96)` dark glass background, `16px` corner radius, `1px solid rgba(255,255,255,0.24)` border, inner top highlight.
  - Tile dragging highlight (`border-dashed border-cyan-300/85 bg-cyan-300/12`).

- [ ] **Step 2: Create `src/SettingsApp.svelte` matching Figma `29:81` structure**
  - **Title bar (draggable via `getCurrentWindow().startDragging()`):** localized title (`Hover Monitor · 顯示設定` / `Hover Monitor · Settings`), language segmented toggle `[ 繁中 | EN ]`, `Reset Default` button (`reset_layout_config`), and emerald-tinted `Done` button (`getCurrentWindow().close()`).
  - **Left column (`w-[250px]` scrollable):** grouped checklist (`GPU`, `CPU`, `System & I/O`, `Disks`, `Fans`) using `buildChecklistEntries(...)`. Clicking a row toggles inclusion on `activePage` via `toggleMetricInPage` and immediately calls `save_layout_config`. Offline dynamic entries show muted `(Offline)` / `(未偵測)` badge.
  - **Right column (`flex-1`):**
    - Top header row with `[ ● Page 1 (N) | ○ Page 2 (M) ]` segmented switcher and subtitle (`Drag ⋮⋮ to reorder; click ⬌ to toggle width`).
    - Preview container (`rounded-[14px] bg-[#0D121C]/95 border border-white/20 p-3`) rendering active page's `LayoutItem[]` as a 2-column CSS Grid of draggable tiles (`⋮⋮` handle + label + live value + `⬌` span button).
    - **Pointer-based drag-and-drop:** `onpointerdown` on tile (excluding `⬌` button) tracks `draggingIndex` and `overIndex` via `document.elementFromPoint(e.clientX, e.clientY)` / `[data-slot-index]`, calling `reorderLayoutItems` and persisting on pointerup (ignore clicks without drag threshold `> 4px`).

- [ ] **Step 3: Route `?window=settings` in `src/main.ts`**
  - Check `new URLSearchParams(window.location.search).get("window") === "settings"` to mount `SettingsApp` instead of `App`.

- [ ] **Step 4: Run full automated checks & build**
  - Run: `node --test src/lib/i18n.test.ts src/lib/metrics.test.ts`
  - Run: `npm run check`
  - Run: `npm run build`
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml`
  - Expected: All unit tests, `svelte-check`, `vite build`, and Rust tests PASS.

- [ ] **Step 5: Visual & Interactive Verification against Figma (`29:81` & `29:193`)**
  - Launch `npm run tauri dev`, open Settings from both `Menu ▸ Settings` and Tray `Settings...`.
  - Verify visually against Figma `29:81` and `29:193` (Option A): dark glass border/radius, `[繁中 | EN]` live switching (Settings + Overlay + Tray), `[● P1 | ○ P2]` switching & auto-hide when Page 2 is emptied, up/down/left/right drag reordering, `⬌` span toggle, Reset Default, and persistence across app restart.

- [ ] **Step 6: Commit**
  - `git add src/SettingsApp.svelte src/main.ts src/app.css`
  - `git commit -m "feat(settings): add independent Settings window with drag layout and i18n"`
