# RTSS Hover Monitor — Custom Style & Glass Appearance Design

**Figma Spec (`04 · Settings & Custom Layout`):** https://www.figma.com/design/kHJdJbK1UjdodouOM1a9sr?node-id=41-99  
**Authoritative Figma Nodes:**
- Page `04 · Settings & Custom Layout`: `27:13`
- Existing Settings Window (`01 · 獨立設定視窗`): `29:81`
- Appearance Tab Integration (`03 · 外觀樣式設定分頁（與設定視窗結合）`): `41:99` (Local Components: `41:81`)

## 1. Intent & Why
Currently, the floating monitor overlay in [App.svelte](file:///D:/projects/rtss-hover-monitor/src/App.svelte), [app.css](file:///D:/projects/rtss-hover-monitor/src/app.css), [metrics.ts](file:///D:/projects/rtss-hover-monitor/src/lib/metrics.ts), and [TempRing.svelte](file:///D:/projects/rtss-hover-monitor/src/lib/TempRing.svelte) uses hardcoded dark-slate glass colors, fixed opacity/sheen/grain values, fixed text colors/shadows, and fixed GPU/CPU/Power accent colors.

Because the overlay floats transparently over wildly varying backgrounds (dark games, bright desktops, colorful windows, code editors), users need to customize the glass tint/depth/sheen/grain/border, text colors, dark-or-light text halo, and component accent colors—plus quick light/dark presets—so the monitor stays legible and matches their setup without breaking the smooth morph animation.

## 2. Goals, Non-Goals, and Anti-Goals
- **Goals:**
  - Allow full customization of the floating overlay's glass shell (background tint color, background opacity, sheen intensity, grain intensity, border color, border opacity, button surface opacity).
  - Allow customization of text appearance (primary text color, secondary/label text color, and text halo color + intensity supporting both dark and light halos).
  - Allow customization of component/metric accent colors (GPU, CPU, Power/FPS) across the collapsed Pill (`TempRing` arcs/temps, status dot normal state), Edge Tab, and Expanded Panel metrics/buttons.
  - Provide built-in quick presets (including Default Dark Slate, Light Frosted, Cyber, High-Contrast Stealth) and live real-time preview inside the Settings window over switchable simulated backdrops, with immediate sync to the live floating overlay.
  - Persist style settings backward-compatibly alongside existing layout settings in `layout.json`.
- **Non-Goals:**
  - OS-level DWM Acrylic / Mica / behind-window blur (Windows WebView2 `backdrop-filter: blur` cannot blur other apps behind a transparent window, and HWND-level DWM blur conflicts with the `356×296` transparent canvas morph animation).
  - Automatic pixel sampling of other Windows apps behind the overlay to flip text colors dynamically.
  - Theming the [SettingsApp.svelte](file:///D:/projects/rtss-hover-monitor/src/SettingsApp.svelte) window itself (it remains dark and high-contrast so users never lock themselves out of reading Settings).
  - Customizing high-temperature / high-usage warning thresholds or warning colors (`#fbbf24` / `#f87171`).
  - Theme file import/export as a standalone `.json` file in this iteration.
- **Anti-Goals:**
  - Breaking the `356×296` Windows transparent canvas, `update_hitbox` click-through geometry, or 340ms CSS morph transitions.
  - Allowing invalid color strings or out-of-range alpha values in Rust config to produce invisible/broken CSS.

## 3. Constraints
- **Windows Fixed Transparent Canvas:** [lib.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/lib.rs) keeps `main` at `CANVAS_WIDTH = 356.0` × `CANVAS_HEIGHT = 296.0` with CSS morphing on `.glass-shell`. All glass styling must remain pure CSS inside `.glass-shell` so border-radius and size transitions stay hardware-composited.
- **Settings Window Geometry:** [lib.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/lib.rs#L142) creates the `settings` window at `644 × 476` (`resizable(false)`). New Appearance controls must fit cleanly within `644 × 476` without cramping the existing Metrics & Layout editor.
- **Backward Compatibility:** Existing `layout.json` files on user machines do not contain a `theme` field and must deserialize cleanly into default theme values matching today's visual appearance.
- **Warning Precedence:** Existing thermal/load warning colors in [formatters.ts](file:///D:/projects/rtss-hover-monitor/src/lib/formatters.ts) (`>=65°C`/`>=75%` amber, `>=75°C`/`>=85%` red) must continue overriding normal GPU/CPU/Power accent colors when triggered.

## 4. Approaches Considered
1. **Approach A (Selected): Extend `LayoutConfig` with `theme: ThemeConfig` (`#[serde(default)]`) + CSS Custom Properties (`--hm-*`)**
   - Add `ThemeConfig` to `LayoutConfig` in [config.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/config.rs) and [types.ts](file:///D:/projects/rtss-hover-monitor/src/types.ts), reusing `get_layout_config`, `save_layout_config`, and the `"layout-config-changed"` event in [lib.rs](file:///D:/projects/rtss-hover-monitor/src-tauri/src/lib.rs).
   - Map `ThemeConfig` to `--hm-*` CSS variables on `.glass-shell` (and on the Settings Appearance preview shell).
   - **Tradeoffs:** Reuses the existing single-file persistence, sanitization, and cross-window sync pipeline with minimal Rust surface area and zero risk of layout/theme desync; couples theme storage into `layout.json` (acceptable since standalone theme file sharing is a non-goal).
2. **Approach B: Separate `theme.json` + Dedicated Rust Commands & Events**
   - Separate `ThemeConfig` struct, `theme.json`, `AppState` mutex, and `get_theme_config` / `save_theme_config` / `"theme-config-changed"` IPC.
   - **Tradeoffs:** Clean file separation for sharing standalone themes, but duplicates Rust persistence, state locking, IPC commands, and multi-window listeners for no user-facing benefit here.
3. **Approach C (Rejected): Frontend-Only `localStorage`**
   - Rejected because `main` and `settings` are separate Tauri WebView2 windows; `localStorage` does not provide reliable live cross-window sync on slider drag and bypasses Rust's `app_config_dir` persistence.

## 5. Detailed Design

### 5.1 Data Model & Sanitization (`config.rs` & `types.ts`)
Add `ThemeConfig` as an optional-on-read (`#[serde(default)]`) field on `LayoutConfig`:

```ts
export interface ThemeConfig {
  bgTint: string;           // "#rrggbb", default "#101520"
  bgOpacity: number;        // 0.05..=0.95, default 0.56
  sheenIntensity: number;   // 0.0..=0.50, default 0.20
  grainIntensity: number;   // 0.0..=0.18, default 0.045
  borderColor: string;      // "#rrggbb", default "#ffffff"
  borderOpacity: number;    // 0.0..=0.80, default 0.25
  textPrimary: string;      // "#rrggbb", default "#f4f4f5"
  textLabel: string;        // "#rrggbb", default "#a1a1aa"
  textHaloColor: string;    // "#rrggbb", default "#000000" (supports dark or light halo)
  textHaloIntensity: number;// 0.0..=1.0,  default 0.72
  accentGpu: string;        // "#rrggbb", default "#6ee7b7"
  accentCpu: string;        // "#rrggbb", default "#67e8f9"
  accentPower: string;      // "#rrggbb", default "#fbbf24"
  surfaceBtnOpacity: number;// 0.0..=0.35, default 0.08
}

export interface LayoutConfig {
  version: 1;
  locale: Locale;
  page1: LayoutItem[];
  page2: LayoutItem[];
  theme: ThemeConfig;
}
```

- **Rust Sanitization (`config.rs`):**
  - `sanitize_hex(input, fallback)`: validates `#RRGGBB` (7 chars, `#` + 6 ASCII hex digits, normalized lowercase), falling back to default if malformed.
  - Clamp every float (`f32` or `f64`, rejecting `NaN`/infinite via fallback) to its UI slider range (`bgOpacity: 0.05..=0.95`, `sheenIntensity: 0.0..=0.50`, `grainIntensity: 0.0..=0.18`, `borderOpacity: 0.0..=0.80`, `textHaloIntensity: 0.0..=1.0`, `surfaceBtnOpacity: 0.0..=0.35`).
  - Note: Removing `Eq` derive from `LayoutConfig` (keep `Debug, Clone, PartialEq, Serialize, Deserialize`) is required in Rust once `ThemeConfig` contains `f64` floats.
- **Reset Behavior (Author's Call):**
  - Title-bar **Reset Default** (`reset_layout_config`) continues to reset layout + restores default `ThemeConfig` (preserving `locale`), while the Appearance tab also provides a **Reset Style** button that resets only `layoutConfig.theme` back to `DEFAULT_THEME` without discarding metric layout changes.

### 5.2 CSS Glass & Halo Rendering (`app.css` & `App.svelte`)
Create a shared helper `src/lib/theme.ts` that holds `DEFAULT_THEME`, `THEME_PRESETS`, `hexToRgbTuple(hex)`, and `themeToCssVars(theme): Record<string, string>` (or inline style string) so both [App.svelte](file:///D:/projects/rtss-hover-monitor/src/App.svelte) and the preview card in [SettingsApp.svelte](file:///D:/projects/rtss-hover-monitor/src/SettingsApp.svelte) render identically.

- **Background Gradient (`bgTint` + `bgOpacity`):**
  - Derive top/mid/bottom stop alphas around `bgOpacity`: e.g. `top = clamp(bgOpacity - 0.10, 0.02, 0.98)`, `mid = bgOpacity`, `bottom = clamp(bgOpacity + 0.10, 0.04, 0.98)` using `rgba(r, g, b, alpha)` (when expanded, add `+0.04` subtle richness or keep uniform so preview matches exactly—**Author's Call:** keep collapsed/expanded opacity consistent with `+0.04` expanded boost capped at `0.98`).
- **Glass Sheen, Grain, Border, Buttons, Divider:**
  - `.glass-sheen` reads `--hm-sheen-alpha`.
  - `.glass-grain` reads `--hm-grain-alpha`.
  - `.glass-shell` border reads `rgba(var(--hm-border-rgb), var(--hm-border-alpha))`.
  - Overlay action buttons/chips (`.hm-surface-btn`: page switcher pill, Menu buttons, empty-state Settings button) use `rgba(var(--hm-border-rgb), var(--hm-btn-alpha))` or `rgba(255, 255, 255, var(--hm-btn-alpha))` (**Author's Call:** tint button surfaces from `--hm-text-primary-rgb` or `--hm-border-rgb`? Use `--hm-text-primary-rgb` at `--hm-btn-alpha` so light-mode dark text gets subtle dark-tinted buttons, and dark-mode light text gets subtle light-tinted buttons!).
  - `.glass-divider` uses `--hm-border-rgb` scaled by `borderOpacity` so dividers remain visible on light themes too.
- **Dark / Light Text Halo (`.glass-text`):**
  - Use `--hm-halo-rgb` (`textHaloColor`) and `--hm-halo-alpha` (`textHaloIntensity`) to render a multi-directional soft halo + drop shadow:
    `text-shadow: 0 0 3px rgba(var(--hm-halo-rgb), var(--hm-halo-alpha)), 0 1px 2px rgba(var(--hm-halo-rgb), calc(var(--hm-halo-alpha) * 0.85))`.
  - This lets light text use a dark halo (`#000000`) over bright windows, and dark text use a bright halo (`#ffffff`) over dark windows.

### 5.3 Component & Metric Accent Colors (`metrics.ts`, `formatters.ts`, `TempRing.svelte`)
- **Metric Values ([metrics.ts](file:///D:/projects/rtss-hover-monitor/src/lib/metrics.ts) & [formatters.ts](file:///D:/projects/rtss-hover-monitor/src/lib/formatters.ts)):**
  - Replace hardcoded `"text-emerald-300"`, `"text-cyan-300"`, `"text-amber-400"` constants for overlay cells with CSS classes or inline/CSS-var color utilities (`text-[var(--hm-accent-gpu)]`, `text-[var(--hm-accent-cpu)]`, `text-[var(--hm-accent-power)]`).
  - Keep `tempClass` and `pctClass` returning `"text-amber-400"` / `"text-red-400"` when thresholds (`65°C`/`75°C`, `75%`/`85%`) are exceeded, falling back to the CSS-var normal class otherwise.
  - Note: `SettingsApp.svelte` Metrics & Layout checklist uses `ACCENT_CHECKBOX` / `ACCENT_VALUE` on its fixed dark Settings UI; keep those dark-mode Tailwind classes untouched for Settings UI readability, while the overlay and Appearance preview use `--hm-accent-*`.
- **TempRing & Status Dot ([TempRing.svelte](file:///D:/projects/rtss-hover-monitor/src/lib/TempRing.svelte) & [App.svelte](file:///D:/projects/rtss-hover-monitor/src/App.svelte)):**
  - `ringStrokeColor` returns `"#f87171"` / `"#fbbf24"` on warning/critical thresholds, and `"var(--hm-accent-cpu)"` / `"var(--hm-accent-gpu)"` in normal state.
  - Ring background track uses `color-mix(in srgb, var(--hm-accent-cpu) 22%, transparent)` (and `gpu` equivalent).
  - Normal collapsed status dot (`dotColor` in `App.svelte`) uses `var(--hm-accent-gpu)` instead of hardcoded `emerald-300`, still switching to `amber-300` / `red-400` on thermal/VRAM warnings.
  - Pinned icon (`●`) and footer `Settings` link / active page dot (`● P1`) use `var(--hm-accent-power)` and `var(--hm-accent-gpu)` respectively.

### 5.4 Settings UI (`SettingsApp.svelte` & `i18n.ts`)
- **Top-Level Tab Switcher:**
  - Add a compact segmented control in the Settings header (left of the language toggle) switching between **Metrics & Layout** (existing 2-column checklist + drag preview) and **Appearance** (new 2-column style editor).
  - Keep Settings window fixed at `644 × 476` with `.settings-shell` dark background unaffected by overlay theme changes.
- **Appearance Tab Layout:**
  - **Left Column (`~270px`, scrollable):**
    1. **Presets** grid (2×2): Default Dark Slate, Light Frosted, Cyber Violet, High-Contrast Stealth. Selecting a preset applies all theme values immediately.
    2. **Background & Glass**: Tint (`<input type="color">`), Background Opacity (`5%–95%`), Sheen (`0%–50%`), Grain (`0%–18%`), Border Color, Border Opacity (`0%–80%`), Button Surface Opacity (`0%–35%`).
    3. **Text & Halo**: Primary Text Color, Label Text Color, Halo Color (supports dark or light), Halo Intensity (`0%–100%`).
    4. **Component Accents**: GPU Color, CPU Color, Power / FPS Color.
    5. **Reset Style** button at bottom/header of the left panel.
  - **Right Column (`flex-1`):**
    - Backdrop switcher toolbar (Dark Game, Vivid Color, Bright Desktop, Dark Editor) so users can test readability against different backgrounds right inside Settings.
    - Live miniature preview showing **Collapsed Pill**, **Edge Tab**, and **Expanded Panel** rendered using the shared `--hm-*` CSS classes and live telemetry snapshot (`snap`).
  - **Live Persistence (Author's Call):** Throttle or save immediately via `save_layout_config` on `input` (since `save_layout_config` writes a tiny ~1KB JSON file and emits `"layout-config-changed"` to `App.svelte`, debouncing disk writes slightly at ~80ms while updating local CSS vars instantaneously at 60fps gives smooth dragging without thrashing disk I/O).
- **Internationalization (`src/lib/i18n.ts`):**
  - Add full `en` and `zh-TW` labels for tabs, preset names, section headers, slider/color labels, backdrop switcher buttons, and Reset Style button.

### 5.5 What's Left to the Builder
- Exact hex values for the 4 built-in presets (can seed from the throwaway playground values).
- Styling details for native `<input type="color">` and `<input type="range">` inside the dark Settings shell.
- Unit tests in Rust (`config.rs` serialization backward compatibility without `theme`, hex validation, float clamping) and TypeScript (`theme.ts` CSS var mapping, `formatters.ts` CSS-var fallback vs warning threshold override).
