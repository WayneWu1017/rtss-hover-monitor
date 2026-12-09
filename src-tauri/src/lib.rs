pub mod anchor;
pub mod config;
mod telemetry;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow};

use telemetry::types::TelemetrySnapshot;
use telemetry::TelemetryCollector;

use crate::anchor::{
    resolve_anchor_and_window_pos, AnchorCorner, HorizontalAnchor, PixelRect, VerticalAnchor,
};
#[cfg(target_os = "windows")]
use crate::anchor::box_rect_in_canvas;

const CANVAS_WIDTH: f64 = 356.0;
const CANVAS_HEIGHT: f64 = 296.0;
const EDGE_INSET: f64 = 8.0;

#[derive(Clone, Debug)]
struct HitboxState {
    width: f64,
    height: f64,
    dragging: bool,
    is_expanded: bool,
    collapsed_width: f64,
    collapsed_height: f64,
    expanded_width: f64,
    expanded_height: f64,
    anchor: AnchorCorner,
}

impl Default for HitboxState {
    fn default() -> Self {
        Self {
            width: 186.0,
            height: 32.0,
            dragging: false,
            is_expanded: false,
            collapsed_width: 186.0,
            collapsed_height: 32.0,
            expanded_width: 296.0,
            expanded_height: 204.0,
            anchor: AnchorCorner::default(),
        }
    }
}

struct AppState {
    latest: Arc<Mutex<TelemetrySnapshot>>,
    hitbox: Arc<Mutex<HitboxState>>,
}

#[tauri::command]
fn get_telemetry(state: State<'_, AppState>) -> TelemetrySnapshot {
    state.latest.lock().map(|g| g.clone()).unwrap_or_default()
}

#[tauri::command]
fn is_fixed_canvas() -> bool {
    cfg!(target_os = "windows")
}

#[tauri::command]
fn update_hitbox(
    state: State<'_, AppState>,
    width: f64,
    height: f64,
    is_expanded: bool,
    collapsed_width: f64,
    collapsed_height: f64,
    expanded_width: f64,
    expanded_height: f64,
) {
    if let Ok(mut guard) = state.hitbox.lock() {
        guard.width = width.clamp(12.0, CANVAS_WIDTH - EDGE_INSET);
        guard.height = height.clamp(12.0, CANVAS_HEIGHT - EDGE_INSET);
        guard.is_expanded = is_expanded;
        guard.collapsed_width = collapsed_width;
        guard.collapsed_height = collapsed_height;
        guard.expanded_width = expanded_width;
        guard.expanded_height = expanded_height;
    }
}

#[tauri::command]
fn set_dragging(state: State<'_, AppState>, dragging: bool) {
    if let Ok(mut guard) = state.hitbox.lock() {
        guard.dragging = dragging;
    }
}

#[tauri::command]
fn reconcile_anchor(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<AnchorCorner, String> {
    reconcile_window_anchor(&window, &state.hitbox)
}

/// Find the work area of the monitor containing the point `(x, y)` (physical
/// pixels), falling back to the window's current monitor, then the primary one.
fn monitor_work_area_for_point(window: &WebviewWindow, x: i32, y: i32) -> Option<PixelRect> {
    if let Ok(monitors) = window.available_monitors() {
        for m in monitors {
            let pos = m.position();
            let size = m.size();
            let right = pos.x + size.width as i32;
            let bottom = pos.y + size.height as i32;
            if x >= pos.x && x < right && y >= pos.y && y < bottom {
                let area = m.work_area();
                return Some(PixelRect {
                    x: area.position.x,
                    y: area.position.y,
                    width: area.size.width as i32,
                    height: area.size.height as i32,
                });
            }
        }
    }

    let fallback = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten())?;
    let area = fallback.work_area();
    Some(PixelRect {
        x: area.position.x,
        y: area.position.y,
        width: area.size.width as i32,
        height: area.size.height as i32,
    })
}

/// Resolve the 4-corner anchor for the pill's current screen position and move
/// the window so the collapsed pill stays put while the expanded card fits
/// inside the monitor work area.
fn reconcile_window_anchor(
    window: &WebviewWindow,
    hitbox: &Arc<Mutex<HitboxState>>,
) -> Result<AnchorCorner, String> {
    let (current_anchor, collapsed_width, collapsed_height, expanded_width, expanded_height) = {
        let guard = hitbox.lock().map_err(|e| e.to_string())?;
        (
            guard.anchor,
            guard.collapsed_width,
            guard.collapsed_height,
            guard.expanded_width,
            guard.expanded_height,
        )
    };

    if !cfg!(target_os = "windows") {
        return Ok(current_anchor);
    }

    let pos = window.outer_position().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().unwrap_or(1.0);
    let canvas_w_px = (CANVAS_WIDTH * scale).round() as i32;
    let canvas_h_px = (CANVAS_HEIGHT * scale).round() as i32;
    let inset_px = (EDGE_INSET * scale).round() as i32;
    let pill_w_px = (collapsed_width * scale).round() as i32;
    let pill_h_px = (collapsed_height * scale).round() as i32;
    let exp_w_px = (expanded_width * scale).round() as i32;
    let exp_h_px = (expanded_height * scale).round() as i32;

    let pill = crate::anchor::pill_screen_rect(
        pos.x,
        pos.y,
        canvas_w_px,
        canvas_h_px,
        inset_px,
        pill_w_px,
        pill_h_px,
        current_anchor,
    );
    let work_area = monitor_work_area_for_point(window, pill.x + pill.width / 2, pill.y + pill.height / 2);

    let Some(wa) = work_area else {
        return Ok(current_anchor);
    };

    let (new_anchor, new_win_x, new_win_y) = resolve_anchor_and_window_pos(
        pos.x,
        pos.y,
        canvas_w_px,
        canvas_h_px,
        inset_px,
        pill_w_px,
        pill_h_px,
        exp_w_px,
        exp_h_px,
        current_anchor,
        wa,
    );

    if let Ok(mut guard) = hitbox.lock() {
        if !guard.is_expanded {
            guard.anchor = new_anchor;
        }
    }

    if new_win_x != pos.x || new_win_y != pos.y {
        window
            .set_position(PhysicalPosition::new(new_win_x, new_win_y))
            .map_err(|e| e.to_string())?;
    }

    if new_anchor != current_anchor {
        let _ = window.emit("anchor-changed", new_anchor);
    }

    Ok(new_anchor)
}

#[tauri::command]
fn resize_anchored(
    window: WebviewWindow,
    state: State<'_, AppState>,
    width: f64,
    height: f64,
    snap_top_right: bool,
) -> Result<(), String> {
    if cfg!(target_os = "windows") {
        if snap_top_right {
            return snap_to_top_right_inner(&window, &state.hitbox);
        }
        return Ok(());
    }

    let scale = window.scale_factor().unwrap_or(1.0);
    let new_phys_w = (width * scale).round() as i32;
    let new_phys_h = (height * scale).round() as i32;

    if snap_top_right {
        position_at_top_right(&window, new_phys_w, scale)?;
    } else if let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) {
        let anchor = state.hitbox.lock().map(|g| g.anchor).unwrap_or_default();
        let new_x = match anchor.horizontal {
            HorizontalAnchor::Left => pos.x,
            HorizontalAnchor::Right => pos.x + size.width as i32 - new_phys_w,
        };
        let new_y = match anchor.vertical {
            VerticalAnchor::Top => pos.y,
            VerticalAnchor::Bottom => pos.y + size.height as i32 - new_phys_h,
        };
        window
            .set_position(PhysicalPosition::new(new_x, new_y))
            .map_err(|e| e.to_string())?;
    }

    window
        .set_size(LogicalSize::new(width, height))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn snap_to_top_right(window: WebviewWindow, state: State<'_, AppState>) -> Result<(), String> {
    snap_to_top_right_inner(&window, &state.hitbox)
}

fn snap_to_top_right_inner(
    window: &WebviewWindow,
    hitbox: &Arc<Mutex<HitboxState>>,
) -> Result<(), String> {
    if let Ok(mut guard) = hitbox.lock() {
        guard.anchor = AnchorCorner::default();
    }
    let _ = window.emit("anchor-changed", AnchorCorner::default());

    let scale = window.scale_factor().unwrap_or(1.0);
    let width = if cfg!(target_os = "windows") {
        (CANVAS_WIDTH * scale).round() as i32
    } else {
        window
            .outer_size()
            .map(|s| s.width as i32)
            .unwrap_or((CANVAS_WIDTH * scale).round() as i32)
    };
    position_at_top_right(window, width, scale)
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

fn position_at_top_right(window: &WebviewWindow, phys_width: i32, scale: f64) -> Result<(), String> {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());

    if let Some(m) = monitor {
        let area = m.work_area();
        // On Windows, the fixed 328x268 canvas already has an 8px internal inset on top and right.
        let margin = if cfg!(target_os = "windows") {
            0
        } else {
            (8.0 * scale).round() as i32
        };
        let x = area.position.x + area.size.width as i32 - phys_width - margin;
        let y = area.position.y + margin;
        window
            .set_position(PhysicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn start_cursor_tracker(window: WebviewWindow, hitbox: Arc<Mutex<HitboxState>>) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let _ = window.set_ignore_cursor_events(true);

    std::thread::spawn(move || {
        let mut capturing = false;
        let mut last_inside = false;
        let mut was_dragging = false;

        loop {
            std::thread::sleep(Duration::from_millis(18));

            let mut pt = POINT { x: 0, y: 0 };
            let has_cursor = unsafe { GetCursorPos(&mut pt) != 0 };
            if !has_cursor {
                continue;
            }

            let lbutton_down = unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 };

            let (width, height, dragging, is_expanded, anchor) = match hitbox.lock() {
                Ok(mut guard) => {
                    if guard.dragging && !lbutton_down {
                        guard.dragging = false;
                    }
                    (
                        guard.width,
                        guard.height,
                        guard.dragging,
                        guard.is_expanded,
                        guard.anchor,
                    )
                }
                Err(_) => continue,
            };

            // Drag just ended: reconcile the anchor outside the mutex lock so
            // the pill snaps to the nearest fitting canvas corner.
            if was_dragging && !dragging && !is_expanded {
                let _ = reconcile_window_anchor(&window, &hitbox);
            }
            was_dragging = dragging;

            let inside = if let Ok(pos) = window.outer_position() {
                let scale = window.scale_factor().unwrap_or(1.0);
                let canvas_w_px = (CANVAS_WIDTH * scale).round() as i32;
                let canvas_h_px = (CANVAS_HEIGHT * scale).round() as i32;
                let inset_px = (EDGE_INSET * scale).round() as i32;
                let box_w_px = (width * scale).round() as i32;
                let box_h_px = (height * scale).round() as i32;
                let rect = box_rect_in_canvas(
                    canvas_w_px,
                    canvas_h_px,
                    inset_px,
                    box_w_px,
                    box_h_px,
                    anchor,
                );
                let left_px = pos.x + rect.x;
                let right_px = left_px + rect.width;
                let top_px = pos.y + rect.y;
                let bottom_px = top_px + rect.height;
                let pad = (3.0 * scale).round() as i32;

                pt.x >= left_px - pad
                    && pt.x <= right_px + pad
                    && pt.y >= top_px - pad
                    && pt.y <= bottom_px + pad
            } else {
                false
            };

            let want_capture = inside || (dragging && lbutton_down);
            if want_capture != capturing {
                if window.set_ignore_cursor_events(!want_capture).is_ok() {
                    capturing = want_capture;
                }
            }

            if inside != last_inside {
                last_inside = inside;
                let _ = window.emit("cursor-hover", inside);
            }
        }
    });
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let pin_item = MenuItem::with_id(app, "toggle_pin", "Pin / Unpin Expanded", true, None::<&str>)?;
    let pill_item = MenuItem::with_id(app, "style_pill", "Collapsed: Numeric Pill", true, None::<&str>)?;
    let tab_item = MenuItem::with_id(app, "style_tab", "Collapsed: Edge Tab", true, None::<&str>)?;
    let snap_item = MenuItem::with_id(app, "snap", "Snap to Top-Right", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let exit_item = MenuItem::with_id(app, "exit", "Exit", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&pin_item, &pill_item, &tab_item, &snap_item, &sep, &exit_item],
    )?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Hover Monitor")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "toggle_pin" => {
                let _ = app.emit("tray-action", "toggle_pin");
            }
            "style_pill" => {
                let _ = app.emit("tray-action", "style_pill");
            }
            "style_tab" => {
                let _ = app.emit("tray-action", "style_tab");
            }
            "snap" => {
                if let Some(win) = app.get_webview_window("main") {
                    let state = app.state::<AppState>();
                    let _ = snap_to_top_right_inner(&win, &state.hitbox);
                }
                let _ = app.emit("tray-action", "snap");
            }
            "exit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = tray.app_handle().emit("tray-action", "toggle_pin");
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut collector = TelemetryCollector::new();
    let initial = collector.collect();
    let latest = Arc::new(Mutex::new(initial));
    let hitbox = Arc::new(Mutex::new(HitboxState::default()));
    let bg_latest = Arc::clone(&latest);
    let bg_hitbox = Arc::clone(&hitbox);

    tauri::Builder::default()
        .manage(AppState { latest, hitbox })
        .invoke_handler(tauri::generate_handler![
            get_telemetry,
            is_fixed_canvas,
            update_hitbox,
            set_dragging,
            reconcile_anchor,
            resize_anchored,
            snap_to_top_right,
            quit_app
        ])
        .setup(move |app| {
            setup_tray(app.handle())?;

            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_size(LogicalSize::new(CANVAS_WIDTH, CANVAS_HEIGHT));
                {
                    let state = app.state::<AppState>();
                    let _ = snap_to_top_right_inner(&win, &state.hitbox);
                }

                #[cfg(target_os = "windows")]
                start_cursor_tracker(win, bg_hitbox);
            }

            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(1000));
                let snap = collector.collect();
                if let Ok(mut guard) = bg_latest.lock() {
                    *guard = snap.clone();
                }
                let _ = handle.emit("telemetry", &snap);
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
