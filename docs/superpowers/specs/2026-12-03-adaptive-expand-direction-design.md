# RTSS Hover Monitor — Adaptive Expand Direction Design

## Intent & Why
Currently the collapsed pill is hardcoded to anchor at the top-right corner of the `356 × 296` transparent window and always expands downward-left. When the user drags the pill to another area of the screen (left side, bottom edge, or different monitor quadrant), expanding downward-left feels unnatural and can clip outside the monitor's work area. Making the anchor and morph animation adapt to the pill's screen position lets the user place the pill anywhere while ensuring the expanded panel never overflows the screen.

## Goals & Non-Goals
- **Goals:**
  - Automatically choose the optimal expansion corner (`top-left`, `top-right`, `bottom-left`, `bottom-right`) based on the pill's position in the current monitor's `work_area` and available space for the expanded panel.
  - Keep the expanded panel within the current monitor's `work_area` (avoid clipping off-screen edges).
  - Switch the collapsed pill's anchor inside the fixed `356 × 296` Windows canvas without any visible jump in the pill's screen position.
  - Mirror `.glass-shell` anchoring and `.layer-panel` CSS morph animation (`transform-origin` and `translate3d` offset) for all 4 directions, and update Rust cursor hit-testing (`start_cursor_tracker`) to match.
- **Non-Goals:**
  - Do not replace the Windows fixed `356 × 296` transparent canvas with per-frame OS window resizing (which causes WebView2 flicker).
  - Do not change the collapsed pill/tab dimensions, expanded card layout, or telemetry content.

## Approach (Approach A: 4-Corner Anchor Switching + Window Compensation)
We considered (A) 4-corner anchor switching inside the fixed `356 × 296` canvas with window coordinate compensation, and (B) enlarging the transparent canvas so the pill floats in the middle. We chose **Approach A** because it preserves the lightweight `356 × 296` surface, avoids multi-monitor/taskbar edge issues from an oversized transparent window, and keeps `win.startDragging()` and smooth CSS transitions intact.

### Key Design Decisions
1. **Anchor Selection Rule (`resolve_anchor`):**
   - Given the pill's screen rect and the current monitor's `work_area`, evaluate horizontal (`left` vs `right` anchor) and vertical (`top` vs `bottom` anchor) independently against the expanded panel size (`296 × panelHeight`, plus `EDGE_INSET`).
   - If only one direction fits inside `work_area`, choose the one that fits.
   - If both directions fit, choose by which half of `work_area` the pill's center sits in (left half → `left` anchor / expand right; right half → `right` anchor / expand left; top half → `top` anchor / expand down; bottom half → `bottom` anchor / expand up).
   - If neither fits completely (e.g., dragged slightly past an edge), pick the side with more available space and clamp the window position so the pill/expanded bounds remain inside `work_area`.
2. **Zero-Jump Window Compensation & Sync:**
   - When the anchor changes while collapsed (on drag end, before expanding if needed, or on `snap_to_top_right` resetting to `top-right`), shift the Tauri window's `outer_position` by the exact pixel difference between the old and new canvas corner so the pill stays at the exact same screen coordinates.
   - Keep the anchor locked while expanded so opening the context menu or hovering does not flip the card under the cursor.
   - Update `HitboxState` in `src-tauri/src/lib.rs` with the active `(h_anchor, v_anchor)` so `start_cursor_tracker` computes the hover hitbox from the active corner.
3. **CSS & Frontend (`src/App.svelte`, `src/app.css`):**
   - Expose `data-h="left|right"` and `data-v="top|bottom"` on `.glass-shell` (removing hardcoded `top-2 right-2` / `top: 8px; right: 8px;`).
   - Mirror `.layer-panel` alignment (`top`/`bottom: 0`, `left`/`right: 0`), `transform-origin`, and collapsed `translate3d(±6px, ±4px, 0)` across the 4 corners.
   - Sync anchor updates between Rust (`drag-ended` / `anchor-changed` event or command return) and Svelte state before expanding.

## Verification
- Drag the pill to all 4 quadrants and along all 4 screen edges (including near the taskbar), hover to expand, and verify:
  1. The pill stays visually stationary when its internal anchor switches after drag end.
  2. The morph animation originates from the anchored corner (`top-left` → down-right, `top-right` → down-left, `bottom-left` → up-right, `bottom-right` → up-left).
  3. The expanded panel never extends outside `work_area`, and `start_cursor_tracker` hover/leave detection matches the anchored position in both `pill` and `tab` modes.
  4. `Top-Right` snap restores `top-right` anchor and position cleanly.
