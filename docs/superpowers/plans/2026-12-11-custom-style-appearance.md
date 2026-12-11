# Custom Style & Glass Appearance Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add full glass, text/halo, and component-accent customization (with built-in presets, live backdrop preview, and immediate overlay sync) to Hover Monitor via an Appearance tab in Settings.

**Architecture:** Extend `LayoutConfig` in Rust ([config.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/config.rs)) with a backward-compatible `theme: ThemeConfig` (`#[serde(default)]`) so existing `get_layout_config` / `save_layout_config` / `"layout-config-changed"` sync handles everything seamlessly. Frontend maps `ThemeConfig` into `--hm-*` CSS custom properties applied inline on the overlay `.glass-shell` and Settings Appearance preview, while `:root` defaults in [app.css](file:///D:/projects/rtss-hover-monitor/src/app.css) keep the dark Settings layout-drag preview readable regardless of overlay customization.

**Tech Stack:** Rust (`serde`, `serde_json`), Tauri v2, Svelte 5 (`$state`, `$derived`, `$effect`), Tailwind CSS v4, TypeScript, Node native test runner (`node --test`).

**Spec:** [2026-12-11-custom-style-appearance-design.md](../specs/2026-12-11-custom-style-appearance-design.md)  
**Figma Reference (`04 · Settings & Custom Layout`):** `https://www.figma.com/design/kHJdJbK1UjdodouOM1a9sr?node-id=41-99` (Page `27:13`, Appearance Tab `41:99`, Local Components `41:81`)

## Global Constraints
- Pure CSS glass inside `.glass-shell` only; do **not** add OS-level DWM blur/acrylic or alter the `356 × 296` transparent canvas / `340ms` morph animations in `src-tauri/src/lib.rs` and `src/App.svelte`.
- Keep the Settings window (`644 × 476`, non-resizable in `src-tauri/src/lib.rs:142`) fixed dark (`rgba(23, 28, 41, 0.96)`); overlay theme changes must never restyle the Settings window chrome or Metrics & Layout checklist/drag preview.
- Backward-compatible `layout.json` deserialization: missing or partial `theme` fields must default cleanly without discarding existing `locale`, `page1`, or `page2`.
- Existing thermal/load warning thresholds (`>=65°C` / `>=75%` amber, `>=75°C` / `>=85%` red) must continue overriding normal custom GPU/CPU/Power accent colors.
- Support `"en"` and `"zh-TW"` in `src/lib/i18n.ts` for all new tabs, presets, controls, and backdrop labels.

## Review Focus
- Legacy `layout.json` files without a `theme` key (or with only partial `theme` keys) must deserialize into `ThemeConfig::default()` without wiping `page1`/`page2`/`locale` (pinned in Task 1).
- Invalid hex strings (e.g., `"red"`, `"#123"`, `"#GGGGGG"`, whitespace/uppercase) and `NaN`/infinite/out-of-range floats must sanitize cleanly to valid `#rrggbb` fallbacks and clamped ranges without breaking CSS (pinned in Task 1 & Task 2).
- Customizing overlay accent colors to dark tones (e.g., for a light wallpaper) must NOT darken the metric values inside the Metrics & Layout tab's dark drag preview in `SettingsApp.svelte` (pinned in Task 3 & Task 5).
- High-temperature (`>=65°C` / `>=75°C`) and high-usage (`>=75%` / `>=85%`) warnings on metric cells, `TempRing`, and collapsed status dot must still override custom accent colors (pinned in Task 3 & Task 4).
- Rapid slider dragging in Appearance must update preview CSS immediately while debouncing `save_layout_config` (~80ms), and "Reset Style" must reset only `theme` without altering `page1`/`page2`/`locale` (pinned in Task 5).

---

### Task 1: Rust `ThemeConfig` Schema, Backward-Compatible Defaults & Sanitization

**Files:**
- Modify: `src-tauri/src/config.rs`

**Interfaces:**
- Produces in `src-tauri/src/config.rs`:
  - `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase", default)] pub struct ThemeConfig` with fields:
    - `bg_tint: String` (`"#101520"`)
    - `bg_opacity: f64` (`0.56`, clamped `0.05..=0.95`)
    - `sheen_intensity: f64` (`0.20`, clamped `0.0..=0.50`)
    - `grain_intensity: f64` (`0.045`, clamped `0.0..=0.18`)
    - `border_color: String` (`"#ffffff"`)
    - `border_opacity: f64` (`0.25`, clamped `0.0..=0.80`)
    - `text_primary: String` (`"#f4f4f5"`)
    - `text_label: String` (`"#a1a1aa"`)
    - `text_halo_color: String` (`"#000000"`)
    - `text_halo_intensity: f64` (`0.72`, clamped `0.0..=1.0`)
    - `accent_gpu: String` (`"#6ee7b7"`)
    - `accent_cpu: String` (`"#67e8f9"`)
    - `accent_power: String` (`"#fbbf24"`)
    - `surface_btn_opacity: f64` (`0.08`, clamped `0.0..=0.35`)
  - `LayoutConfig` (remove `Eq` derive, keep `Debug, Clone, PartialEq, Serialize, Deserialize`) gains `#[serde(default)] pub theme: ThemeConfig`.
  - `pub fn sanitize_theme(theme: ThemeConfig) -> ThemeConfig` called inside `sanitize_config`.

- [ ] **Step 1: Write failing unit tests in `src-tauri/src/config.rs`**
  - Update existing struct literals in `config::tests` (`test_roundtrip_config_json`, `test_sanitize_clamps_span_and_dedups_per_page`) to include `theme: ThemeConfig::default()`.
  - Add `test_legacy_config_without_theme_loads_defaults`: writes JSON containing only `version`, `locale`, `page1`, `page2` (no `theme`) and a partial JSON where `theme` only sets `{"bgTint": "#abcdef"}`; asserts `load_or_init_config` preserves `page1`/`page2`/`locale` and populates all remaining `theme` fields from `ThemeConfig::default()`.
  - Add `test_sanitize_theme_normalizes_hex_and_clamps_floats`: passes `bgTint: "  #AbC123  "`, `borderColor: "invalid"`, `textHaloColor: "#123"`, `accentGpu: "#GGGGGG"`, `bgOpacity: 2.5`, `sheenIntensity: -0.4`, `grainIntensity: f64::NAN`, `surfaceBtnOpacity: 0.9`; asserts normalized `"#abc123"`, fallback `"#ffffff"` / `"#000000"` / `"#6ee7b7"`, and clamped `0.95` / `0.0` / `0.045` / `0.35`.

- [ ] **Step 2: Run Rust tests to verify failure**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml config`
  - Expected: FAIL (`cannot find type ThemeConfig in this scope`).

- [ ] **Step 3: Implement `ThemeConfig`, `Default`, `sanitize_hex`, `clamp_finite`, and `sanitize_theme` in `src-tauri/src/config.rs`**
  - Implement `Default` for `ThemeConfig` with the exact spec hex/float defaults.
  - Add `sanitize_hex(raw: &str, fallback: &str) -> String`: trim whitespace, require length 7 starting with `#` and 6 ASCII hex digits, return lowercase `#rrggbb` or `fallback.to_string()`.
  - Add `clamp_finite(v: f64, min: f64, max: f64, fallback: f64) -> f64`: if `!v.is_finite()` return `fallback`, else `v.clamp(min, max)`.
  - Wire `theme: sanitize_theme(theme)` into `sanitize_config` and `theme: ThemeConfig::default()` into `default_layout_from_snapshot`.

- [ ] **Step 4: Run full Rust test suite to verify pass**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml`
  - Expected: PASS (all `config::tests` and existing crate tests pass).

- [ ] **Step 5: Commit**
  - `git add src-tauri/src/config.rs`
  - `git commit -m "feat(config): add ThemeConfig schema, defaults, and sanitization"`

---

### Task 2: Frontend `ThemeConfig` Types, Presets, CSS Var Mapper & `i18n` Strings

**Files:**
- Modify: `src/types.ts`
- Create: `src/lib/theme.ts`
- Create: `src/lib/theme.test.ts`
- Modify: `src/lib/i18n.ts`
- Modify: `src/lib/i18n.test.ts`

**Interfaces:**
- Produces in `src/types.ts`:
  - `export interface ThemeConfig` (camelCase fields matching Rust `ThemeConfig`)
  - `LayoutConfig` adds `theme: ThemeConfig`
- Produces in `src/lib/theme.ts`:
  - `export const DEFAULT_THEME: ThemeConfig`
  - `export interface ThemePreset { id: string; labelKey: ThemePresetKey; theme: ThemeConfig }`
  - `export type ThemePresetKey = "defaultSlate" | "lightFrosted" | "cyberViolet" | "stealthDark"`
  - `export const THEME_PRESETS: ReadonlyArray<ThemePreset>` (4 presets: Default Dark Slate, Light Frosted `#e2e8f0` + `#0f172a` text + `#ffffff` halo, Cyber Violet `#1c0b2b` + `#f472b6` border/power, High-Contrast Stealth `#05070a` + `0.84` opacity)
  - `export function hexToRgbTuple(hex: string, fallback?: string): string` (returns `"r, g, b"`, e.g., `"16, 21, 32"`)
  - `export function sanitizeTheme(raw?: Partial<ThemeConfig> | null): ThemeConfig`
  - `export function themeToCssVars(theme: ThemeConfig, options?: { isExpanded?: boolean }): string` (returns semicolon-separated inline CSS custom properties `--hm-*`)
  - `export function matchingPresetId(theme: ThemeConfig): ThemePresetKey | null`
  - `export function resetThemeConfig(config: LayoutConfig): LayoutConfig` (returns new `LayoutConfig` with `theme: { ...DEFAULT_THEME }` while preserving `version`, `locale`, `page1`, `page2`)
- Produces in `src/lib/i18n.ts`:
  - Extend `LocaleMessages` with `appearance: { tabMetrics, tabAppearance, presetsHeading, presets: Record<ThemePresetKey, string>, backgroundHeading, bgTint, bgOpacity, sheenIntensity, grainIntensity, borderColor, borderOpacity, surfaceBtnOpacity, textHeading, textPrimary, textLabel, textHaloColor, textHaloIntensity, accentsHeading, accentGpu, accentCpu, accentPower, previewHeading, resetStyle, collapsedPreviewLabel, expandedPreviewLabel, backdropDarkGame, backdropVivid, backdropBrightDesktop, backdropEditor, liveSyncNote }`.

- [ ] **Step 1: Write failing tests in `src/lib/theme.test.ts` and extend `src/lib/i18n.test.ts`**
  - In `src/lib/theme.test.ts`:
    - `test_hex_to_rgb_tuple_and_fallback`: verifies `hexToRgbTuple("#101520") === "16, 21, 32"`, `hexToRgbTuple("#FFFFFF") === "255, 255, 255"`, and invalid `"bad"` falls back to `"16, 21, 32"` (or passed fallback).
    - `test_sanitize_theme_clamps_and_merges_partials`: passes `{ bgOpacity: 5, textHaloColor: "nope" }` and verifies clamped `0.95`, fallback `"#000000"`, and remaining defaults.
    - `test_theme_to_css_vars_collapsed_vs_expanded`: verifies `--hm-bg-rgb: 16, 21, 32`, `--hm-bg-mid-alpha: 0.56` when collapsed and `0.60` (`+0.04` capped at `0.98`) when `isExpanded: true`, `--hm-halo-rgb: 0, 0, 0`, `--hm-accent-gpu: #6ee7b7`.
    - `test_matching_preset_id`: returns `"defaultSlate"` for `DEFAULT_THEME` and `null` when `bgOpacity` differs.
    - `test_reset_theme_config_preserves_layout_and_locale`: passes a customized `LayoutConfig` (`locale: "zh-TW"`, custom `page1`/`page2`, cyber theme) and asserts `resetThemeConfig` restores `DEFAULT_THEME` without mutating `locale`, `page1`, or `page2`.
  - In `src/lib/i18n.test.ts`:
    - Assert `en.appearance` and `zh-TW.appearance` have identical non-empty keys (including all 4 `appearance.presets` keys).

- [ ] **Step 2: Run Node tests to verify failure**
  - Run: `node --test src/lib/theme.test.ts src/lib/i18n.test.ts`
  - Expected: FAIL (`Cannot find module './theme.ts'` and missing `appearance` property).

- [ ] **Step 3: Update `src/types.ts`, create `src/lib/theme.ts`, and update `src/lib/i18n.ts`**
  - Add `ThemeConfig` to `src/types.ts` and `theme: ThemeConfig` to `LayoutConfig`.
  - Implement `src/lib/theme.ts` producing `--hm-bg-rgb`, `--hm-bg-top-alpha`, `--hm-bg-mid-alpha`, `--hm-bg-bottom-alpha`, `--hm-sheen-alpha`, `--hm-grain-alpha`, `--hm-border-rgb`, `--hm-border-alpha`, `--hm-text-primary`, `--hm-text-primary-rgb`, `--hm-text-label`, `--hm-halo-rgb`, `--hm-halo-alpha`, `--hm-accent-gpu`, `--hm-accent-cpu`, `--hm-accent-power`, `--hm-btn-alpha`.
  - Add complete `en` and `zh-TW` `appearance` translations in `src/lib/i18n.ts`.

- [ ] **Step 4: Run Node tests to verify pass**
  - Run: `node --test src/lib/theme.test.ts src/lib/i18n.test.ts`
  - Expected: PASS.

- [ ] **Step 5: Commit**
  - `git add src/types.ts src/lib/theme.ts src/lib/theme.test.ts src/lib/i18n.ts src/lib/i18n.test.ts`
  - `git commit -m "feat(theme): add ThemeConfig types, presets, CSS var mapper, and i18n copy"`

---

### Task 3: CSS Variable Glass Shell, Dual-Mode Halo & Semantic Metric Accents

**Files:**
- Modify: `src/app.css:17-120,225-237`
- Modify: `src/lib/formatters.ts:6-28`
- Modify: `src/lib/metrics.ts:34-36`
- Modify: `src/lib/metrics.test.ts`

**Interfaces:**
- Consumes CSS variables `--hm-*` defined in `:root` (defaulting to current dark slate + `#6ee7b7` / `#67e8f9` / `#fbbf24`) and overridden inline on `.glass-shell` / Appearance preview.
- Produces in `src/app.css`:
  - `.glass-surface` (shared pure visual glass background, border, box-shadow, `position: relative; overflow: hidden;`) and `.glass-shell` (overlay positioning `position: fixed;`, anchor attributes, and `340ms` morph transitions — so `SettingsApp.svelte` preview uses `.glass-surface` without `position: fixed` escaping the preview frame)
  - `.hm-accent-gpu`, `.hm-accent-cpu`, `.hm-accent-power` (`color: var(--hm-accent-*)`)
  - `.hm-text-primary` (`color: var(--hm-text-primary)`), `.hm-text-label` (`color: var(--hm-text-label)`)
  - `.hm-surface-btn` (`background-color: rgba(var(--hm-text-primary-rgb), var(--hm-btn-alpha)); border-color: rgba(var(--hm-border-rgb), calc(var(--hm-border-alpha) * 0.56));`)
- Produces in `src/lib/formatters.ts`:
  - `ringStrokeColor(pct, tempC, accent)` returns `"#f87171"` (`>=75°C` or `>=85%`), `"#fbbf24"` (`>=65°C` or `>=75%`), or `"var(--hm-accent-cpu)"` / `"var(--hm-accent-gpu)"` in normal state.

- [ ] **Step 1: Add failing tests in `src/lib/metrics.test.ts`**
  - `test_custom_accent_classes_and_warning_overrides`:
    - Calls `resolveRenderableCells` with normal temps/loads (`gpuTempC: 50`, `cpuTempC: 50`, `gpuUsagePct: 40`, `cpuUsagePct: 40`) and asserts `colorClass` is `"hm-accent-gpu"`, `"hm-accent-cpu"`, `"hm-accent-power"`.
    - Calls with hot GPU (`gpuTempC: 76`) and warm CPU (`cpuTempC: 67`) and asserts `colorClass` overrides to `"text-red-400"` and `"text-amber-400"`.
  - `test_ring_stroke_color_uses_css_var_and_preserves_warnings`:
    - Asserts `ringStrokeColor(40, 50, "cpu") === "var(--hm-accent-cpu)"`, `ringStrokeColor(40, 50, "gpu") === "var(--hm-accent-gpu)"`, `ringStrokeColor(80, 50, "gpu") === "#fbbf24"`, `ringStrokeColor(40, 78, "cpu") === "#f87171"`.

- [ ] **Step 2: Run Node tests to verify failure**
  - Run: `node --test src/lib/metrics.test.ts`
  - Expected: FAIL (`"text-emerald-300"` != `"hm-accent-gpu"`, `"#67e8f9"` != `"var(--hm-accent-cpu)"`).

- [ ] **Step 3: Update `src/app.css`, `src/lib/formatters.ts`, and `src/lib/metrics.ts`**
  - In `src/app.css`:
    - Add `:root` defaults for all `--hm-*` variables matching `DEFAULT_THEME` (so `SettingsApp.svelte` Metrics & Layout drag-preview always sees `#6ee7b7` / `#67e8f9` / `#fbbf24`).
    - Extract `.glass-surface` (visual border, background linear-gradient, box-shadow, `overflow: hidden`) from `.glass-shell` (`position: fixed`, anchor positioning, transitions) and have `.glass-shell` / `.glass-shell.is-expanded` read `var(--hm-border-rgb)`, `var(--hm-border-alpha)`, `var(--hm-bg-rgb)`, `var(--hm-bg-top-alpha)`, `var(--hm-bg-mid-alpha)`, `var(--hm-bg-bottom-alpha)`. (Apply `glass-surface` alongside `glass-shell` in `App.svelte`, or put the shared visual properties on both `.glass-surface, .glass-shell`.)
    - Update `.glass-sheen`, `.glass-grain`, `.glass-divider`, `.panel-scroll::-webkit-scrollbar-thumb` to read `--hm-sheen-alpha`, `--hm-grain-alpha`, `--hm-border-rgb`, `--hm-border-alpha`.
    - Update `.glass-text` to dual-layer dark/light halo: `text-shadow: 0 0 3px rgba(var(--hm-halo-rgb), var(--hm-halo-alpha)), 0 1px 2px rgba(var(--hm-halo-rgb), calc(var(--hm-halo-alpha) * 0.85));`.
    - Add `.hm-accent-gpu`, `.hm-accent-cpu`, `.hm-accent-power`, `.hm-text-primary`, `.hm-text-label`, `.hm-surface-btn`.
  - In `src/lib/formatters.ts`: update `ringStrokeColor` normal return to `"var(--hm-accent-cpu)"` / `"var(--hm-accent-gpu)"`.
  - In `src/lib/metrics.ts`: update `GPU_TEXT`, `CPU_TEXT`, `POWER_TEXT` to `"hm-accent-gpu"`, `"hm-accent-cpu"`, `"hm-accent-power"`.

- [ ] **Step 4: Run all Node unit tests**
  - Run: `node --test src/lib/metrics.test.ts src/lib/theme.test.ts src/lib/i18n.test.ts`
  - Expected: PASS.

- [ ] **Step 5: Commit**
  - `git add src/app.css src/lib/formatters.ts src/lib/metrics.ts src/lib/metrics.test.ts`
  - `git commit -m "feat(css): drive glass shell, halo, and metric accents from CSS variables"`

---

### Task 4: Wire Theme CSS Vars into Overlay (`App.svelte`) & `TempRing.svelte`

**Files:**
- Modify: `src/lib/TempRing.svelte:22-27`
- Modify: `src/App.svelte:6,52,234-240,362-535`

**Interfaces:**
- Consumes from `src/lib/theme.ts`: `DEFAULT_THEME`, `themeToCssVars`.
- Consumes CSS classes from `src/app.css`: `.hm-accent-gpu`, `.hm-accent-cpu`, `.hm-accent-power`, `.hm-text-primary`, `.hm-text-label`, `.hm-surface-btn`.

- [ ] **Step 1: Update `src/lib/TempRing.svelte`**
  - Replace hardcoded track RGBA strings with `color-mix(in srgb, var(--hm-accent-${accent}) 22%, transparent)`.
  - Replace `accent === "cpu" ? "text-cyan-300" : "text-emerald-300"` in `tempColor` with `accent === "cpu" ? "hm-accent-cpu" : "hm-accent-gpu"` so normal ring text uses custom accent while `tempClass` still overrides to `text-amber-400` / `text-red-400` when hot.

- [ ] **Step 2: Update `src/App.svelte` to apply `themeToCssVars` and semantic text/surface classes**
  - Initialize `layoutConfig` with `theme: DEFAULT_THEME`.
  - Compute `shellCssVars = $derived(themeToCssVars(layoutConfig.theme, { isExpanded }))` and bind it alongside `width`/`height`/`border-radius` in `.glass-shell`'s `style` attribute.
  - Replace `text-zinc-100` on `.glass-shell` with `hm-text-primary`; replace `text-zinc-400` / `text-zinc-300` on panel header, metric labels, empty prompt, and footer provider text with `hm-text-label` / `hm-text-primary`.
  - Update `dotColor` normal state from `"bg-emerald-300 text-emerald-300"` to `"hm-dot-normal"` (or inline/class using `var(--hm-accent-gpu)` for both `background-color` and `color` so `box-shadow: 0 0 8px currentColor` matches the custom GPU accent) while keeping `bg-amber-300 text-amber-300` and `bg-red-400 text-red-400` on warnings.
  - Update pinned indicator (`●`) to `hm-accent-power`, active page pill (`● P1`) and `Settings` footer link to `hm-accent-gpu`, and action buttons (`bg-white/6 border-white/12`) to `.hm-surface-btn` (keeping `hover:bg-red-500/20 text-red-300` on Exit).

- [ ] **Step 3: Run typecheck & Vite build to verify compilation**
  - Run: `npm run check; if ($?) { npm run build }`
  - Expected: `svelte-check` 0 errors, `vite build` succeeds.

- [ ] **Step 4: Commit**
  - `git add src/lib/TempRing.svelte src/App.svelte`
  - `git commit -m "feat(overlay): apply custom theme CSS variables to glass shell and TempRing"`

---

### Task 5: Settings Top Tab Switcher & Appearance Tab (`SettingsApp.svelte`)

**Files:**
- Modify: `src/SettingsApp.svelte`
- Modify: `src/app.css` (optional small range/swatch styling helpers scoped inside `.settings-shell`)

**Interfaces:**
- Consumes from `src/lib/theme.ts`: `DEFAULT_THEME`, `THEME_PRESETS`, `matchingPresetId`, `themeToCssVars`.
- Consumes from `src/lib/i18n.ts`: `messages.appearance.*`.
- Calls Tauri command `save_layout_config` (`persistConfig` immediate for presets/reset, ~80ms debounced `persistTheme` for continuous slider/color input).

- [ ] **Step 1: Add top-level tab switcher and Appearance state to `src/SettingsApp.svelte`**
  - Initialize `layoutConfig` with `theme: DEFAULT_THEME`.
  - Add `activeTab = $state<"metrics" | "appearance">("metrics")` and `previewBackdrop = $state<"darkGame" | "vivid" | "brightDesktop" | "editor">("darkGame")`.
  - Place segmented tab switcher (`messages.appearance.tabMetrics` | `messages.appearance.tabAppearance`) in the title bar between the title and language toggle, matching Figma node `41:99`.
  - Add `updateTheme(patch: Partial<ThemeConfig>, immediate = false)` that updates `layoutConfig = { ...layoutConfig, theme: { ...layoutConfig.theme, ...patch } }` immediately for 60fps local preview and schedules an 80ms debounced `invoke("save_layout_config", { config })` (cleared on `onDestroy` and flushed on immediate actions like `applyPreset` / `resetStyle` / `resetDefault`).
  - Add `applyPreset(presetTheme)` and `resetStyle()` (uses `resetThemeConfig(layoutConfig)` to reset only `theme` while keeping `page1`, `page2`, `locale`).

- [ ] **Step 2: Build the Appearance 2-column tab body matching Figma node `41:99`**
  - Keep existing Metrics & Layout 2-column body when `activeTab === "metrics"`.
  - When `activeTab === "appearance"`:
    - **Left column (`w-[258px]`, `settings-scroll`)**:
      1. Quick Presets (`2×2` grid of `THEME_PRESETS` showing swatch dot + active cyan border via `matchingPresetId(layoutConfig.theme)`).
      2. Background & Glass: `bgTint` color picker, `bgOpacity` (`5%–95%`), `sheenIntensity` (`0%–50%`), `grainIntensity` (`0%–18%`), `borderColor`, `borderOpacity` (`0%–80%`), `surfaceBtnOpacity` (`0%–35%`).
      3. Text & Halo: `textPrimary`, `textLabel`, `textHaloColor` (dark or light), `textHaloIntensity` (`0%–100%`).
      4. Component Accents: `accentGpu`, `accentCpu`, `accentPower`.
    - **Right column (`flex-1`)**:
      1. Header row: `messages.appearance.previewHeading` + `messages.appearance.resetStyle` button.
      2. 4-option backdrop switcher (`darkGame`, `vivid`, `brightDesktop`, `editor`).
      3. Simulated backdrop stage (`flex-1`) rendering live **Collapsed Pill** (with `TempRing` + live `snap` power/RAM or fallback sample values), **Edge Tab**, and **Expanded Panel** (reusing `.glass-surface`, `.glass-grain`, `.glass-sheen`, `.glass-divider`, `.glass-text`, `hm-accent-*`, and `themeToCssVars(layoutConfig.theme)`).
      4. Footer hint banner (`messages.appearance.liveSyncNote`).

- [ ] **Step 3: Run full verification suite (Node tests, svelte-check, Vite build, Rust tests)**
  - Run: `node --test src/lib/metrics.test.ts src/lib/theme.test.ts src/lib/i18n.test.ts`
  - Run: `npm run check`
  - Run: `npm run build`
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml`
  - Expected: All Node tests PASS, `svelte-check` 0 errors, `vite build` succeeds, all Rust tests PASS.

- [ ] **Step 4: Commit**
  - `git add src/SettingsApp.svelte src/app.css`
  - `git commit -m "feat(settings): add Appearance tab with presets, glass/halo controls, and live preview"`
