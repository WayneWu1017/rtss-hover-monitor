# RTSS Hover Monitor — v1 Custom Layout & Settings Window Design

**Figma Spec (`04 · Settings & Custom Layout`):** https://www.figma.com/design/kHJdJbK1UjdodouOM1a9sr  
**Authoritative Figma Nodes:**
- Page `04 · Settings & Custom Layout`: `27:13`
- Settings Window Mockup (`01 · 獨立設定視窗`): `29:81`
- Expanded Card 2-Column Target (`02 · 展開卡片呈現對比` — Option A): `29:193`

## 1. Intent & Why
Currently, both the collapsed pill and the two expanded panel pages (`Core` and `I/O`) in [App.svelte](file:///D:/projects/rtss-hover-monitor/src/App.svelte) render a hardcoded set of metrics. Meanwhile, [TelemetrySnapshot](file:///D:/projects/rtss-hover-monitor/src-tauri/src/telemetry/types.rs) already collects fields that are hidden or rigidly placed (such as `fpsText`, additional drives, and optional system fans).

Users want an HWiNFO-style ability to freely check/uncheck which individual telemetry metrics appear in the expanded overlay, drag them into their preferred top/bottom and left/right order, and switch UI languages between Traditional Chinese and English (with an extensible i18n structure for future languages)—without HWiNFO's deep sensor tree or cluttered menus.

## 2. Goals, Non-Goals, and Anti-Goals
- **Goals:**
  - Let users freely check/uncheck individual metrics and arrange them in a 2-column grid (up/down and left/right drag-and-drop, plus 1-column vs. full-width 2-column span toggle).
  - Support two customizable expanded pages (**Page 1** and **Page 2**), hiding the page switcher automatically when Page 2 has no currently-renderable metrics.
  - Provide an independent, dark-glass **Settings Window** matching the Figma `04 · Settings & Custom Layout` design (`29:81`): grouped metric checklist on the left, live 2-column drag preview on the right, and a language switcher in the title bar, applying changes immediately to the main overlay.
  - Support selectable **Traditional Chinese (`zh-TW`)** and **English (`en`)** across Settings, Expanded Card, and Tray menu using an extensible dictionary structure.
  - Lift existing telemetry UI slice caps (`2` drives / `3` fans) to `8` each so users can select any mounted drive or detected chassis fan.
  - Persist layout and locale configuration to disk (`layout.json`) with a one-click **Reset Default** that seeds defaults from the live system snapshot.
- **Non-Goals (v1):**
  - Customizing the **Collapsed Pill** or **Edge Tab** (the collapsed pill stays fixed as `[StatusDot + Power + CpuRing + GpuRing + Ram]`).
  - Adding/removing/renaming arbitrary pages beyond 2 pages, custom warning thresholds, custom user-typed labels/units, or drag-and-drop directly inside the floating hover overlay.
  - Adding new hardware sensor backends or changing polling intervals.
- **Anti-Goals:**
  - Deep multi-level sensor trees, per-metric formatting modals, or confirmation popups on every toggle.
  - Resizing or bypassing the `356 × 296` Windows click-through canvas in ways that break `start_cursor_tracker` or 4-corner anchoring ([anchor.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/anchor.rs)).

## 3. Constraints
- **Windows Fixed Transparent Canvas:** `main` window uses a fixed `356 × 296` canvas (`EDGE_INSET = 8`, `EXPANDED_WIDTH = 296`) in [lib.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/lib.rs). Total expanded panel height (header + metric grid + footer + optional `Menu` drawer) must stay within `280 px` so hit-testing (`update_hitbox`) and 4-corner anchoring remain intact.
- **Tauri v2 Capabilities:** [default.json](file:///D:/projects/rtss-hover-monitor/src-tauri/capabilities/default.json) currently grants window permissions only to `"main"`. A second `"settings"` window needs matching capability permissions.
- **Live Data Variability:** `fpsText` is `null` when RTSS is inactive/no 3D app is running; `fans` and `disks` arrays vary per machine and whether HWiNFO/LHM is running.
- **Figma Visual Parity:** Implementing agents must follow the exact visual tokens, layout proportions, and interaction affordances defined on Figma page `04 · Settings & Custom Layout` (`27:13`), verifying against `29:81` and `29:193` (Option A) via screenshot/visual inspection during verification.

## 4. Approaches Considered
1. **Approach 1 (Selected): Rust-Managed `layout.json` + Independent `settings` WebviewWindow + Event Sync**
   - Rust persists `LayoutConfig` (pages + `locale`) under `app_config_dir()/layout.json`, exposes `get_layout_config` / `save_layout_config` / `reset_layout_config` / `open_settings` commands, updates Tray menu labels on locale change, and emits `"layout-config-changed"` to all windows.
   - Frontend loads the Settings UI in a second Tauri `WebviewWindow` (`label: "settings"`, URL `?window=settings` sharing the same Vite/Svelte bundle).
   - **Tradeoffs:** Adds ~150 lines of Rust config & window management, but keeps a single authoritative state, survives WebView2 cache resets, is user-inspectable, and leaves the `356 × 296` hover canvas untouched.
2. **Approach 2: Frontend `localStorage` + Independent `settings` Window**
   - Less Rust code, but ties config to WebView2's internal origin storage (breaks across dev/release origins, harder to back up, cannot easily drive Rust Tray menu localization on startup).
3. **Approach 3: Single-Window Resize / In-Place Settings Mode**
   - Avoids a second window, but collides with Windows click-through tracking (`start_cursor_tracker`), causes edge-clamping jumps when enlarging from `356 × 296` to `644 × 476`, and hides the live hover card while editing.

## 5. Detailed Design

### 5.1 Data Model & Persistence (`layout.json`)
Stored at `<app_config_dir>/layout.json` (created on demand; falls back to dynamic default if missing or invalid JSON):

```ts
export type Locale = "en" | "zh-TW"; // Extensible string union / key in i18n dictionary
export type PageId = "page1" | "page2";

export interface LayoutItem {
  id: string;       // Metric ID from catalog (e.g. "gpu_temp", "disk:C:")
  span: 1 | 2;      // 1 = half-width cell, 2 = full-row span
}

export interface LayoutConfig {
  version: 1;
  locale: Locale;
  page1: LayoutItem[];
  page2: LayoutItem[];
}
```

- **Default Locale (Author's Call):** Initialize `locale` to `"en"` (matching the existing app) or OS locale detection if desired, with one-click switching between `繁中` (`zh-TW`) and `EN` (`en`) in the Settings title bar.
- **CSS Grid Packing:** Each page renders `items` in order inside a 2-column CSS Grid (`grid-template-columns: repeat(2, minmax(0, 1fr))`). `span: 1` occupies 1 cell; `span: 2` uses `grid-column: span 2 / span 2`. Reordering items in the array directly controls both vertical (row) and horizontal (left/right) placement without orphan-hole bookkeeping.
- **Mutual Independence Across Pages:** Checking an item while editing Page 1 adds/removes it in `page1`; editing Page 2 modifies `page2`.

### 5.2 Extensible Internationalization (`i18n`)
- **Frontend (`src/lib/i18n.ts`):** Define a strongly typed `Messages` interface and a `LOCALES: Record<string, Messages>` dictionary containing `"en"` and `"zh-TW"` entries for:
  - Settings window chrome (`title`, `resetDefault`, `done`, `page1`, `page2`, `dragHint`, `offlineBadge`, group headers).
  - Metric labels for both compact card display (`cardLabel`) and full settings checklist display (`settingsLabel`), plus empty-state prompt (`noMetricsPrompt`).
  - Expanded card footer/menu strings (`Pin`, `Unpin`, `Edge Tab`, `Pill`, `Top-Right`, `Settings`, `Exit`).
  - Adding a new language in the future only requires adding a new entry to `LOCALES` and listing it in the language selector.
- **Rust Tray Menu Localization:** [lib.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/lib.rs) builds/updates Tray menu item labels (`toggle_pin`, `style_pill`, `style_tab`, `snap`, `settings`, `exit`) from a small matching Rust match table based on `LayoutConfig.locale` on startup and whenever `save_layout_config` / `reset_layout_config` changes `locale`.

### 5.3 Metric Catalog & Dynamic Hardware Handling
A shared frontend catalog (`src/lib/metrics.ts`) maps stable metric IDs to `TelemetrySnapshot` fields, localized labels, accent/threshold colors, default spans (`1` or `2`), and explicit `span: 1` vs. `span: 2` formatting:

| Group | Metric ID | `span: 1` Card Value | `span: 2` Card Value (if richer) | Default Span |
|---|---|---|---|---|
| **GPU** | `gpu_temp` | `64°C` (`tempClass`) | `64 °C` | `1` |
| | `gpu_usage` | `85%` (`pctClass`) | `85 %` | `1` |
| | `gpu_clock` | `2640M` | `2640 MHz` | `1` |
| | `gpu_power` | `112.4W` | `112.4 W` | `1` |
| | `vram` | `6.2G` (`pctClass`) | `6.2 / 16G` | `1` |
| | `gpu_mc` | `42%` (`pctClass`) | `42 % MC` | `1` |
| | `gpu_fan` | `65%` *(Author's Call)* | `65% · 1420 RPM` | `2` |
| | `gpu_enc_dec` | `42/12%` *(Author's Call)* | `Enc 42% / Dec 12%` | `2` |
| **CPU** | `cpu_temp` | `58°C` (`tempClass`) | `58 °C` | `1` |
| | `cpu_usage` | `32%` (`pctClass`) | `32% (max 68%)` | `1` |
| | `cpu_clock` | `5120M` | `5120 MHz` | `1` |
| | `cpu_power` | `32.6W` | `32.6 W` | `1` |
| **System & I/O** | `rtss_fps` | `142` (`--` when null) | `142 fps` (`-- fps` when null) | `1` |
| | `total_power` | `145W` (amber) | `145 W All` | `1` |
| | `ram` | `18.4G` (`pctClass`) | `18.4 / 32G` | `1` |
| | `network` | `↓12 ↑1.8M` *(Author's Call)* | `↓ 12.4M/s ↑ 1.8M/s` | `2` |
| | `uptime` | `fmtUptime` | `fmtUptime` | `1` |
| **Dynamic** | `disk:<LETTER>` | `3% Act` *(Author's Call)* | `3% · R 12M / W 4M` | `2` |
| | `disk_free:<LETTER>` | `128G` | `128 G Free` | `1` |
| | `fan:<INDEX>` | `1120 RPM` | `<label> 1120 RPM` | `1` |

- **Telemetry Caps Lifted (Author's Call):** Bump `MAX_UI_DRIVES` in [win_io.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/telemetry/win_io.rs) from `2` to `8`, and `.take(3)` in [win_sensors.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/telemetry/win_sensors.rs) to `.take(8)`, so drives beyond `D:` (e.g. `E:`, `F:`) and extra chassis fans are selectable in Settings.
- **Dynamic Default Preset (Author's Call):**
  - `page1`: `[gpu_clock, cpu_clock, gpu_temp, cpu_temp, gpu_power, cpu_power, gpu_usage, cpu_usage, vram, ram, gpu_mc, total_power]` (all `span: 1`).
  - `page2`: seeded from the live `AppState.latest` snapshot on first run / `reset_layout_config` (`gpu_fan`, detected `fan:0..N` up to 2, detected `disk:*` up to 2 falling back to `disk:C:` if empty, `network`, `gpu_enc_dec`, `uptime`).
- **Absent Dynamic Metrics (Author's Call):** If a saved `disk:*` or `fan:*` entry is temporarily absent in `snap` (e.g., HWiNFO closed or drive unmounted), omit its tile from the expanded card instead of showing dead `--` tiles, while preserving it in `layout.json` and marking it with a muted `(Offline)` / `(未偵測)` badge in the Settings checklist so users can still uncheck or reorder it.

### 5.4 Expanded Card Behavior (`src/App.svelte`)
- **Header:** Compact `MONITOR` label (or active page title) and Pin button (`○` / `●`).
- **Metric Grid:** Renders the active page's currently-available `LayoutItem[]` in a 2-column CSS Grid matching Figma `29:193` (Option A).
  - Max scrollable height of the grid container is capped (e.g. `max-height: 196px` with `overflow-y: auto` and thin glass scrollbar) so header + grid + footer + open `Menu` drawer always fit inside `CANVAS_HEIGHT = 296`.
  - If `page1` has 0 renderable items, show a centered localized prompt with a quick button to open Settings.
- **Page Switcher & Wheel Behavior:**
  - If `page2` has at least one currently-renderable item, show `[ ● P1 | ○ P2 ]` in the footer (`[ ● 第1頁 | ○ 第2頁 ]` or `[ ● P1 | ○ P2 ]`); otherwise hide the switcher and lock to `page1`.
  - Mouse wheel over the expanded card scrolls the metric grid if it overflows (`scrollHeight > clientHeight`); when it fits without scrolling (or over header/footer), wheel toggles between `page1` and `page2` when Page 2 is active. Collapsing resets to `page1`.
- **Settings Entry Points:**
  - Localized `Settings` / `設定` link in the expanded card footer next to `Menu` (matching Figma `29:193`) AND inside the `Menu` drawer.
  - Localized `Settings...` / `設定...` item in the Tray menu.

### 5.5 Independent Settings Window (`src/SettingsApp.svelte`) & Figma Visual Contract
Implementing agents **must** match Figma page `04 · Settings & Custom Layout` (`27:13`, board `29:81`):
- **Window Spec (`open_settings` in Rust):**
  - If `"settings"` window exists, unminimize, show, and focus it; otherwise create `WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("index.html?window=settings".into()))` with size `644 × 476` logical px, `decorations(false)`, `transparent(true)`, `resizable(false)`, `centered()`, `skip_taskbar(false)`, `always_on_top(false)`.
  - [main.ts](file:///D:/projects/rtss-hover-monitor/src/main.ts) mounts `SettingsApp.svelte` when `?window=settings`.
- **Visual Design Tokens (from Figma `Monitor Tokens` & `29:81`):**
  - Outer shell: dark glass surface (`rgba(23, 28, 41, 0.96)`), `16px` border radius, `1px solid rgba(255,255,255,0.24)` border.
  - Accent colors: GPU `#6EE7B7`, CPU `#67E8F9`, Power/FPS `#FBBF24`, Hot/Alert `#F87171`, primary text `#F4F4F5`, muted text `#A1A1AA`.
  - Numeric values use `tabular-nums` monospace (`JetBrains Mono` / monospace stack).
- **Structure & Interactions (`29:81`):**
  - **Title Bar (draggable via `startDragging`):** `Hover Monitor · 顯示設定` (or English equivalent), language segmented pill `[ 繁中 | EN ]`, `還原預設` / `Reset`, and `完成` / `Done` emerald-tinted button (closes settings window).
  - **Left Column (`~250px`, scrollable):** Grouped sensor checklist (`GPU`, `CPU`, `System & I/O`, plus dynamic `Disks` / `Fans`). Each row shows a colored checkbox, localized label, and live telemetry value from `"telemetry"` events. Clicking toggles inclusion on the active preview page.
  - **Right Column (`flex-1`):**
    - Top header row with `[ ● Page 1 (N) | ○ Page 2 (M) ]` segmented page switcher and instruction subtitle (`拖曳 ⋮⋮ 可互換上下左右；點 ⬌ 切換半寬／跨整列`).
    - 2-column CSS Grid preview container (`bg #0D121C`-ish, `14px` radius, `rgba(255,255,255,0.20)` border).
    - **Pointer-based Drag-and-Drop:** Dragging a tile (`⋮⋮` handle or body) highlights the active slot with a dashed cyan border (`#67E8F9`) and reorders `LayoutItem[]` on drop (supporting both vertical and horizontal movement).
    - **Span Toggle:** Each tile exposes a `⬌` toggle button to switch `span: 1` ↔ `span: 2`.
  - **Live Persistence & Sync:** Every change calls `invoke("save_layout_config", { config })` (or `reset_layout_config`), which writes `layout.json`, updates Tray menu locale if changed, and emits `"layout-config-changed"` so `main` updates immediately.

### 5.6 Rust & Capabilities Changes
- New module `src-tauri/src/config.rs`: `Locale`, `LayoutItem`, `LayoutConfig`, dynamic default seeding from `&TelemetrySnapshot`, `app_config_dir()/layout.json` load/save/reset, and unit tests.
- [win_io.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/telemetry/win_io.rs) & [win_sensors.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/telemetry/win_sensors.rs): raise drive/fan UI caps from `2`/`3` to `8`.
- [lib.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/lib.rs):
  - Manage `Arc<Mutex<LayoutConfig>>` in `AppState`, loading `layout.json` on startup (seeded from `initial` snapshot).
  - Register `get_layout_config`, `save_layout_config`, `reset_layout_config`, `open_settings`.
  - Support localized Tray menu creation/updates and add `"settings"` menu item.
- [default.json](file:///D:/projects/rtss-hover-monitor/src-tauri/capabilities/default.json): update `"windows"` to `["main", "settings"]`.

## 6. Left to the Builder
- Exact Svelte component split (`src/lib/i18n.ts`, `src/lib/metrics.ts`, `src/SettingsApp.svelte`, optional `src/lib/ExpandedGrid.svelte`).
- Exact pointer-event drag preview visuals and custom thin scrollbar styling in `src/app.css`.
- Unit tests for frontend i18n/metric formatting/grid reordering helpers and Rust `config.rs` persistence/default fallback.
