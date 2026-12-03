# Adaptive Expand Direction Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans (or `llm-bridge` `delegate_task` for bounded Rust/Svelte coding tasks) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Automatically adapt the pill's expansion corner (`top-left`, `top-right`, `bottom-left`, `bottom-right`) and morph animation to its position on screen so the expanded card expands naturally inward and never overflows the monitor's `work_area`.

**Architecture:** Extract pure 4-corner anchor resolution, zero-jump window position compensation, and anchored hitbox geometry into a platform-independent Rust module `src-tauri/src/anchor.rs` with full unit tests. Wire `AnchorCorner` state into `HitboxState`, `start_cursor_tracker`, `reconcile_anchor`, `resize_anchored`, and `snap_to_top_right` in `src-tauri/src/lib.rs`, and mirror the 4-corner CSS anchoring and `.layer-panel` morph transitions in `src/App.svelte` and `src/app.css`.

**Tech Stack:** Tauri v2, Rust (`windows-sys 0.59`, `serde`), Svelte 5 (`$state`, `$derived`, `$effect`), Tailwind CSS v4, TypeScript.

**Spec:** [2026-12-03-adaptive-expand-direction-design.md](../specs/2026-12-03-adaptive-expand-direction-design.md)

## Global Constraints
- Preserve the fixed `356 × 296` transparent window canvas on Windows (`is_fixed_canvas() == true`) and `EDGE_INSET = 8.0`.
- Do not alter collapsed pill/tab dimensions, expanded card layout (`296 × panelHeight`), or telemetry collection.
- Keep `anchor` locked while `isExpanded` is true so hovering or opening the context menu never flips the panel mid-interaction.
- Compile cleanly on both `windows` and non-windows targets (`cargo check` / `cargo test` + `npm run check` + `npm run build`).

## Review Focus
- Dragging the pill partially off-screen (e.g. negative `outer_position.x` near the left edge or past the taskbar) must resolve to the inward anchor and clamp the window so the expanded panel stays inside `work_area`.
- Switching anchor (e.g. `top-right` → `top-left` or `bottom-left`) while collapsed must keep the collapsed pill's screen coordinates unchanged (unless clamping off-screen overflow).
- Hovering to expand, dragging while expanded, then moving the cursor away to collapse must reconcile the anchor once collapsed without jumping mid-transition.
- Both `pill` and `tab` (`Edge Tab`) collapsed styles must have accurate `start_cursor_tracker` hover hitboxes for all 4 corners.
- Multi-monitor setups must select the monitor containing the pill's center rather than blindly using the primary monitor or the overhanging transparent canvas corner.

---

### Task 1: Pure Anchor Geometry, Resolution & Clamping Module (`src-tauri/src/anchor.rs`)

**Files:**
- Create: `src-tauri/src/anchor.rs`
- Modify: `src-tauri/src/lib.rs` (declare `mod anchor;`)

**Interfaces:**
- Produces in `src-tauri/src/anchor.rs`:
  - `pub enum HorizontalAnchor { Left, Right }` (`#[serde(rename_all = "lowercase")]`)
  - `pub enum VerticalAnchor { Top, Bottom }` (`#[serde(rename_all = "lowercase")]`)
  - `pub struct AnchorCorner { pub horizontal: HorizontalAnchor, pub vertical: VerticalAnchor }` (`#[serde(rename_all = "camelCase")]`, `Default` = `Right / Top`)
  - `pub struct PixelRect { pub x: i32, pub y: i32, pub width: i32, pub height: i32 }`
  - `pub fn box_rect_in_canvas(canvas_w: i32, canvas_h: i32, inset: i32, box_w: i32, box_h: i32, anchor: AnchorCorner) -> PixelRect`
  - `pub fn pill_screen_rect(win_x: i32, win_y: i32, canvas_w: i32, canvas_h: i32, inset: i32, pill_w: i32, pill_h: i32, anchor: AnchorCorner) -> PixelRect`
  - `pub fn resolve_anchor_and_window_pos(win_x: i32, win_y: i32, canvas_w: i32, canvas_h: i32, inset: i32, pill_w: i32, pill_h: i32, exp_w: i32, exp_h: i32, current_anchor: AnchorCorner, work_area: PixelRect) -> (AnchorCorner, i32, i32)`

- [ ] **Step 1: Write unit tests in `src-tauri/src/anchor.rs`** covering:
  - `test_box_rect_in_canvas_all_four_corners` (verifies `Left/Right` and `Top/Bottom` offsets for both collapsed and expanded sizes).
  - `test_resolve_quadrant_switches_with_zero_pill_jump` (pill anchored `Right/Top` dragged to top-left, bottom-left, bottom-right quadrants of `1920x1040` work area returns matching `AnchorCorner` and compensated `(new_win_x, new_win_y)` so `pill_screen_rect` stays identical).
  - `test_resolve_edge_fitting_overrides_quadrant` (pill near right edge `x = 1750` when `exp_w = 296` picks `Right` even if slightly left of something, and pill just left of center where left side has `< 296px` room picks `Left` to expand right).
  - `test_resolve_clamps_offscreen_pill_into_work_area` (pill dragged partially past left/bottom `work_area` edge is clamped so expanded panel bounds lie within `work_area`, without panicking even if `exp_w > work_area.width`).

- [ ] **Step 2: Run `cargo test --manifest-path src-tauri/Cargo.toml anchor` to verify compilation fails before implementation.**

- [ ] **Step 3: Implement `src-tauri/src/anchor.rs` and declare `mod anchor;` in `src-tauri/src/lib.rs`.**
  - `box_rect_in_canvas`: `Left` -> `inset`, `Right` -> `canvas_w - inset - box_w`; `Top` -> `inset`, `Bottom` -> `canvas_h - inset - box_h`.
  - `resolve_anchor_and_window_pos`:
    1. Compute current `pill = pill_screen_rect(...)`.
    2. Horizontally check `fits_left_anchor` (`pill.x >= wa.x && pill.x + exp_w <= wa.x + wa.width`) and `fits_right_anchor` (`pill_right - exp_w >= wa.x && pill_right <= wa.x + wa.width`); pick single fit, else quadrant (`2 * pill.x + pill.width < 2 * wa.x + wa.width`), else larger space.
    3. Vertically check `fits_top_anchor` and `fits_bottom_anchor` symmetrically.
    4. Clamp `target_pill_x` / `target_pill_y` so the expanded panel `[min, max]` stays within `work_area` (guarding `min <= max`).
    5. Subtract `box_rect_in_canvas(..., new_anchor)` offset from `(target_pill_x, target_pill_y)` to produce `(new_win_x, new_win_y)`.

- [ ] **Step 4: Run `cargo test --manifest-path src-tauri/Cargo.toml anchor` and confirm all tests PASS.**

---

### Task 2: Wire Adaptive Anchor, Hitbox & Window Sync in `src-tauri/src/lib.rs`

**Files:**
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes from `anchor.rs`: `AnchorCorner`, `HorizontalAnchor`, `VerticalAnchor`, `PixelRect`, `box_rect_in_canvas`, `pill_screen_rect`, `resolve_anchor_and_window_pos`.
- Produces Tauri commands & events:
  - `update_hitbox(state, width: f64, height: f64, is_expanded: bool, collapsed_width: f64, collapsed_height: f64, expanded_width: f64, expanded_height: f64)`
  - `reconcile_anchor(window: WebviewWindow, state: State<'_, AppState>) -> Result<AnchorCorner, String>`
  - Emits `"anchor-changed"` with `AnchorCorner` payload whenever anchor changes via drag-end, `reconcile_anchor`, or `snap_to_top_right`.
  - Updates `HitboxState` to track `anchor`, `is_expanded`, `collapsed_width`, `collapsed_height`, `expanded_width`, `expanded_height`.

- [ ] **Step 1: Add helper `monitor_work_area_for_point` and `reconcile_window_anchor` in `src-tauri/src/lib.rs`**, using `window.available_monitors()` to find the monitor containing the pill's center (falling back to `current_monitor` / `primary_monitor`).
- [ ] **Step 2: Update `HitboxState` and `start_cursor_tracker` in `src-tauri/src/lib.rs`**:
  - Compute `left_px, right_px, top_px, bottom_px` using `box_rect_in_canvas` and `guard.anchor` instead of hardcoded top-right math.
  - Detect drag completion (`was_dragging && !guard.dragging`) in `start_cursor_tracker`: if `!guard.is_expanded`, immediately run `reconcile_window_anchor` and emit `"anchor-changed"` if anchor changed.
- [ ] **Step 3: Update `update_hitbox`, `resize_anchored`, `snap_to_top_right`, and add `reconcile_anchor` command**:
  - `snap_to_top_right` resets `HitboxState.anchor` to `AnchorCorner::default()` (`right/top`) and emits `"anchor-changed"`.
  - `resize_anchored` (for non-Windows `!is_fixed_canvas()`) anchors horizontally (`Left`/`Right`) and vertically (`Top`/`Bottom`) based on `HitboxState.anchor`.
  - Register `reconcile_anchor` in `tauri::generate_handler!`.
- [ ] **Step 4: Run `cargo test --manifest-path src-tauri/Cargo.toml` and `cargo check --manifest-path src-tauri/Cargo.toml`**, verify PASS with zero warnings/errors.

---

### Task 3: Frontend 4-Corner Anchoring & Morph Animation (`src/types.ts`, `src/app.css`, `src/App.svelte`)

**Files:**
- Modify: `src/types.ts`
- Modify: `src/app.css`
- Modify: `src/App.svelte`

**Interfaces:**
- Consumes from `src-tauri/src/lib.rs`: `AnchorCorner` (`{ horizontal: "left" | "right"; vertical: "top" | "bottom" }`), `"anchor-changed"` event, updated `update_hitbox`, and `reconcile_anchor`.

- [ ] **Step 1: Add `AnchorCorner` type to `src/types.ts`**.
- [ ] **Step 2: Update `src/app.css`**:
  - Remove hardcoded `top: 8px; right: 8px;` from `.glass-shell` and `top: 0; right: 0; transform-origin: top right; transform: translate3d(6px, -4px, 0) scale(0.95);` from `.layer-panel`.
  - Add `[data-h="left"]`, `[data-h="right"]`, `[data-v="top"]`, `[data-v="bottom"]` rules on `.glass-shell` (positioning `8px` from the active edges) and `.layer-panel` (aligning `0` to the active edges, setting matching `transform-origin` and pre-expand `translate3d(±6px, ±4px, 0) scale(0.95)`).
- [ ] **Step 3: Update `src/App.svelte`**:
  - Add `let anchor = $state<AnchorCorner>({ horizontal: "right", vertical: "top" });` and `let collapsedWidth = $derived(collapseStyle === "pill" ? Math.max(pillWidth, 40) : TAB_SIZE.width);`, `let collapsedHeight = $derived(collapseStyle === "pill" ? PILL_HEIGHT : TAB_SIZE.height);`.
  - Pass `isExpanded`, `collapsedWidth`, `collapsedHeight`, `expandedWidth: EXPANDED_WIDTH`, `expandedHeight: panelHeight` to `update_hitbox`.
  - Listen for `"anchor-changed"` to update `anchor`.
  - Reconcile anchor cleanly when collapsed: on `setStyle`, on `snapTopRight` / `"snap"` tray action, and after collapse transition completes (via `ontransitionend` on `.glass-shell` when `!isExpanded` and `e.propertyName === "width"`, plus right before expanding if needed).
  - Bind `data-h={anchor.horizontal}` and `data-v={anchor.vertical}` on `.glass-shell` (removing hardcoded `top-2 right-2` Tailwind classes).
- [ ] **Step 4: Run `npm run check`, `npm run build`, and `cargo test --manifest-path src-tauri/Cargo.toml`**, verify all pass.
