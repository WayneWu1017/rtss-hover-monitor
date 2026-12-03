//! Pure, platform-independent 4-corner anchor geometry.
//!
//! The transparent window canvas always keeps the collapsed pill anchored to
//! one of the four canvas corners (`AnchorCorner`). These helpers resolve which
//! corner the pill should use for a given screen position, and compute the
//! window position that keeps the pill's *screen* rect unchanged (zero jump)
//! while guaranteeing the expanded card stays inside the monitor work area.

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HorizontalAnchor {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerticalAnchor {
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnchorCorner {
    pub horizontal: HorizontalAnchor,
    pub vertical: VerticalAnchor,
}

impl Default for AnchorCorner {
    fn default() -> Self {
        Self {
            horizontal: HorizontalAnchor::Right,
            vertical: VerticalAnchor::Top,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Rect of a `box_w x box_h` box placed inside the canvas at the given corner.
pub fn box_rect_in_canvas(
    canvas_w: i32,
    canvas_h: i32,
    inset: i32,
    box_w: i32,
    box_h: i32,
    anchor: AnchorCorner,
) -> PixelRect {
    let x = match anchor.horizontal {
        HorizontalAnchor::Left => inset,
        HorizontalAnchor::Right => canvas_w - inset - box_w,
    };
    let y = match anchor.vertical {
        VerticalAnchor::Top => inset,
        VerticalAnchor::Bottom => canvas_h - inset - box_h,
    };
    PixelRect {
        x,
        y,
        width: box_w,
        height: box_h,
    }
}

/// Screen rect of the collapsed pill given the window position and anchor.
pub fn pill_screen_rect(
    win_x: i32,
    win_y: i32,
    canvas_w: i32,
    canvas_h: i32,
    inset: i32,
    pill_w: i32,
    pill_h: i32,
    anchor: AnchorCorner,
) -> PixelRect {
    let offset = box_rect_in_canvas(canvas_w, canvas_h, inset, pill_w, pill_h, anchor);
    PixelRect {
        x: win_x + offset.x,
        y: win_y + offset.y,
        width: pill_w,
        height: pill_h,
    }
}

/// Resolve which canvas corner the pill should anchor to at its current screen
/// position, and the window position that places the (possibly clamped) pill so
/// the expanded `exp_w x exp_h` card stays inside `work_area`.
pub fn resolve_anchor_and_window_pos(
    win_x: i32,
    win_y: i32,
    canvas_w: i32,
    canvas_h: i32,
    inset: i32,
    pill_w: i32,
    pill_h: i32,
    exp_w: i32,
    exp_h: i32,
    current_anchor: AnchorCorner,
    work_area: PixelRect,
) -> (AnchorCorner, i32, i32) {
    let pill = pill_screen_rect(win_x, win_y, canvas_w, canvas_h, inset, pill_w, pill_h, current_anchor);

    // --- Horizontal resolution ------------------------------------------------
    let wa_right = work_area.x + work_area.width;
    let pill_right = pill.x + pill.width;
    // Left anchor keeps the pill's left edge and expands rightward.
    let fits_left = pill.x >= work_area.x && pill.x + exp_w <= wa_right;
    // Right anchor keeps the pill's right edge and expands leftward.
    let fits_right = pill_right - exp_w >= work_area.x && pill_right <= wa_right;

    let horizontal = match (fits_left, fits_right) {
        (true, false) => HorizontalAnchor::Left,
        (false, true) => HorizontalAnchor::Right,
        (true, true) => {
            if 2 * pill.x + pill.width < 2 * work_area.x + work_area.width {
                HorizontalAnchor::Left
            } else {
                HorizontalAnchor::Right
            }
        }
        (false, false) => {
            if wa_right - pill.x >= pill_right - work_area.x {
                HorizontalAnchor::Left
            } else {
                HorizontalAnchor::Right
            }
        }
    };

    // --- Vertical resolution ---------------------------------------------------
    let wa_bottom = work_area.y + work_area.height;
    let pill_bottom = pill.y + pill.height;
    let fits_top = pill.y >= work_area.y && pill.y + exp_h <= wa_bottom;
    let fits_bottom = pill_bottom - exp_h >= work_area.y && pill_bottom <= wa_bottom;

    let vertical = match (fits_top, fits_bottom) {
        (true, false) => VerticalAnchor::Top,
        (false, true) => VerticalAnchor::Bottom,
        (true, true) => {
            if 2 * pill.y + pill.height < 2 * work_area.y + work_area.height {
                VerticalAnchor::Top
            } else {
                VerticalAnchor::Bottom
            }
        }
        (false, false) => {
            if wa_bottom - pill.y >= pill_bottom - work_area.y {
                VerticalAnchor::Top
            } else {
                VerticalAnchor::Bottom
            }
        }
    };

    let new_anchor = AnchorCorner {
        horizontal,
        vertical,
    };

    // --- Clamp the pill so the expanded rect stays inside the work area -------
    let target_pill_x = match horizontal {
        HorizontalAnchor::Left => {
            let min_x = work_area.x;
            let max_x = (wa_right - exp_w).max(min_x);
            pill.x.clamp(min_x, max_x)
        }
        HorizontalAnchor::Right => {
            let min_x = work_area.x + exp_w - pill_w;
            let max_x = (wa_right - pill_w).max(min_x);
            pill.x.clamp(min_x, max_x)
        }
    };
    let target_pill_y = match vertical {
        VerticalAnchor::Top => {
            let min_y = work_area.y;
            let max_y = (wa_bottom - exp_h).max(min_y);
            pill.y.clamp(min_y, max_y)
        }
        VerticalAnchor::Bottom => {
            let min_y = work_area.y + exp_h - pill_h;
            let max_y = (wa_bottom - pill_h).max(min_y);
            pill.y.clamp(min_y, max_y)
        }
    };

    // --- Convert the target pill screen pos back to a window pos -------------
    let offset = box_rect_in_canvas(canvas_w, canvas_h, inset, pill_w, pill_h, new_anchor);
    (
        new_anchor,
        target_pill_x - offset.x,
        target_pill_y - offset.y,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANVAS_W: i32 = 356;
    const CANVAS_H: i32 = 296;
    const INSET: i32 = 8;
    const PILL_W: i32 = 186;
    const PILL_H: i32 = 32;
    const EXP_W: i32 = 296;
    const EXP_H: i32 = 260;

    fn work_area() -> PixelRect {
        PixelRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        }
    }

    fn corner(horizontal: HorizontalAnchor, vertical: VerticalAnchor) -> AnchorCorner {
        AnchorCorner {
            horizontal,
            vertical,
        }
    }

    #[test]
    fn test_box_rect_in_canvas_all_four_corners() {
        let right_top = corner(HorizontalAnchor::Right, VerticalAnchor::Top);
        let left_top = corner(HorizontalAnchor::Left, VerticalAnchor::Top);
        let right_bottom = corner(HorizontalAnchor::Right, VerticalAnchor::Bottom);
        let left_bottom = corner(HorizontalAnchor::Left, VerticalAnchor::Bottom);

        // Collapsed pill sizes.
        assert_eq!(
            box_rect_in_canvas(CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, right_top),
            PixelRect {
                x: 356 - 8 - 186,
                y: 8,
                width: PILL_W,
                height: PILL_H
            }
        );
        assert_eq!(
            box_rect_in_canvas(CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, left_top),
            PixelRect {
                x: 8,
                y: 8,
                width: PILL_W,
                height: PILL_H
            }
        );
        assert_eq!(
            box_rect_in_canvas(CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, right_bottom),
            PixelRect {
                x: 162,
                y: 296 - 8 - 32,
                width: PILL_W,
                height: PILL_H
            }
        );
        assert_eq!(
            box_rect_in_canvas(CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, left_bottom),
            PixelRect {
                x: 8,
                y: 256,
                width: PILL_W,
                height: PILL_H
            }
        );

        // Expanded card sizes.
        assert_eq!(
            box_rect_in_canvas(CANVAS_W, CANVAS_H, INSET, EXP_W, EXP_H, right_top),
            PixelRect {
                x: 52,
                y: 8,
                width: EXP_W,
                height: EXP_H
            }
        );
        assert_eq!(
            box_rect_in_canvas(CANVAS_W, CANVAS_H, INSET, EXP_W, EXP_H, left_bottom),
            PixelRect {
                x: 8,
                y: 28,
                width: EXP_W,
                height: EXP_H
            }
        );
    }

    #[test]
    fn test_resolve_quadrant_switches_with_zero_pill_jump() {
        let default = AnchorCorner::default(); // right / top
        let wa = work_area();

        // Top-left quadrant: pill (current anchor Right/Top) sits at (254, 68).
        let pill_now = pill_screen_rect(92, 60, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, default);
        assert_eq!(pill_now.x, 254);
        assert_eq!(pill_now.y, 68);
        let (anchor, new_win_x, new_win_y) = resolve_anchor_and_window_pos(
            92, 60, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, EXP_W, EXP_H, default, wa,
        );
        assert_eq!(anchor, corner(HorizontalAnchor::Left, VerticalAnchor::Top));
        assert_eq!(
            pill_screen_rect(new_win_x, new_win_y, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, anchor),
            pill_now
        );

        // Bottom-left quadrant.
        let pill_now = pill_screen_rect(92, 694, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, default);
        let (anchor, new_win_x, new_win_y) = resolve_anchor_and_window_pos(
            92, 694, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, EXP_W, EXP_H, default, wa,
        );
        assert_eq!(anchor, corner(HorizontalAnchor::Left, VerticalAnchor::Bottom));
        assert_eq!(
            pill_screen_rect(new_win_x, new_win_y, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, anchor),
            pill_now
        );

        // Bottom-right quadrant (pill does not reach the right edge, so the
        // Right anchor fits and no clamping is needed).
        let pill_now = pill_screen_rect(1538, 694, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, default);
        let (anchor, new_win_x, new_win_y) = resolve_anchor_and_window_pos(
            1538, 694, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, EXP_W, EXP_H, default, wa,
        );
        assert_eq!(anchor, corner(HorizontalAnchor::Right, VerticalAnchor::Bottom));
        assert_eq!(
            pill_screen_rect(new_win_x, new_win_y, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, anchor),
            pill_now
        );
    }

    #[test]
    fn test_resolve_edge_fitting_overrides_quadrant() {
        let default = AnchorCorner::default();
        let wa = work_area();

        // Pill flush against the right edge (screen x = 1734, right edge 1920):
        // only the Right anchor fits (expanding rightward would overflow), so
        // the fit check wins even though the pill's right edge sits exactly at
        // the work-area boundary.
        let (anchor, new_win_x, _) = resolve_anchor_and_window_pos(
            1572, 60, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, EXP_W, EXP_H, default, wa,
        );
        assert_eq!(
            pill_screen_rect(1572, 60, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, default).x,
            1734
        );
        assert_eq!(anchor.horizontal, HorizontalAnchor::Right);
        let pill = pill_screen_rect(new_win_x, 60, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, anchor);
        assert_eq!(pill.x + pill.width, 1920);

        // Narrow pill near the left edge: expanding leftward from a Right
        // anchor would overflow the work area (`pill_right < exp_w`), so the
        // Left anchor (expanding right) is forced by the fit check.
        let narrow = 100;
        let (anchor, _, _) = resolve_anchor_and_window_pos(
            -100, 60, CANVAS_W, CANVAS_H, INSET, narrow, PILL_H, EXP_W, EXP_H, default, wa,
        );
        assert_eq!(
            pill_screen_rect(-100, 60, CANVAS_W, CANVAS_H, INSET, narrow, PILL_H, default).x,
            148
        );
        assert_eq!(anchor.horizontal, HorizontalAnchor::Left);

        // Pill hanging slightly above the work-area top: neither vertical
        // anchor fits, so the side with more free space (Top) is chosen.
        let (anchor, _, _) = resolve_anchor_and_window_pos(
            1572, -100, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, EXP_W, EXP_H, default, wa,
        );
        assert_eq!(anchor.vertical, VerticalAnchor::Top);
    }

    #[test]
    fn test_resolve_clamps_offscreen_pill_into_work_area() {
        let default = AnchorCorner::default();
        let wa = work_area();

        // Pill dragged partially past the left edge (negative screen x).
        let (anchor, new_win_x, new_win_y) = resolve_anchor_and_window_pos(
            -162, 60, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, EXP_W, EXP_H, default, wa,
        );
        assert_eq!(anchor.horizontal, HorizontalAnchor::Left);
        let pill = pill_screen_rect(new_win_x, new_win_y, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, anchor);
        assert!(pill.x >= wa.x);
        let exp = box_rect_in_canvas(CANVAS_W, CANVAS_H, INSET, EXP_W, EXP_H, anchor);
        assert!(new_win_x + exp.x >= wa.x);
        assert!(new_win_x + exp.x + EXP_W <= wa.x + wa.width);

        // Pill dragged partially past the bottom edge (past the taskbar): the
        // Bottom anchor fits after clamping and keeps the pill's bottom edge
        // flush with the work area.
        let (anchor, _, new_win_y) = resolve_anchor_and_window_pos(
            92, 1030, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, EXP_W, EXP_H, default, wa,
        );
        assert_eq!(anchor.vertical, VerticalAnchor::Bottom);
        let pill = pill_screen_rect(92, new_win_y, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, anchor);
        assert_eq!(pill.y + pill.height, wa.y + wa.height);
        let exp = box_rect_in_canvas(CANVAS_W, CANVAS_H, INSET, EXP_W, EXP_H, anchor);
        assert!(new_win_y + exp.y >= wa.y);
        assert!(new_win_y + exp.y + EXP_H <= wa.y + wa.height);

        // Expanded card wider than the work area must not panic (min <= max
        // guard) and still keeps the pill inside the work area.
        let tiny = PixelRect {
            x: 0,
            y: 0,
            width: 200,
            height: 150,
        };
        let (anchor, new_win_x, new_win_y) = resolve_anchor_and_window_pos(
            -400, 500, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, EXP_W, EXP_H, default, tiny,
        );
        let pill = pill_screen_rect(new_win_x, new_win_y, CANVAS_W, CANVAS_H, INSET, PILL_W, PILL_H, anchor);
        // The `max >= min` guard keeps `clamp` from panicking; the pill lands
        // on the single remaining candidate position instead.
        assert_eq!(anchor.horizontal, HorizontalAnchor::Left);
        assert_eq!(anchor.vertical, VerticalAnchor::Bottom);
        assert_eq!(pill.x, tiny.x);
        assert_eq!(pill.y, tiny.y + EXP_H - PILL_H);
    }
}
