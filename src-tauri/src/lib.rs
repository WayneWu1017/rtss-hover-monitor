mod telemetry;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow};

use telemetry::types::TelemetrySnapshot;
use telemetry::TelemetryCollector;

const CANVAS_WIDTH: f64 = 356.0;
const CANVAS_HEIGHT: f64 = 296.0;
const EDGE_INSET: f64 = 8.0;

#[derive(Clone, Debug)]
struct HitboxState {
    width: f64,
    height: f64,
    dragging: bool,
}

impl Default for HitboxState {
    fn default() -> Self {
        Self {
            width: 186.0,
            height: 32.0,
            dragging: false,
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
fn update_hitbox(state: State<'_, AppState>, width: f64, height: f64) {
    if let Ok(mut guard) = state.hitbox.lock() {
        guard.width = width.clamp(12.0, CANVAS_WIDTH - EDGE_INSET);
        guard.height = height.clamp(12.0, CANVAS_HEIGHT - EDGE_INSET);
    }
}

#[tauri::command]
fn set_dragging(state: State<'_, AppState>, dragging: bool) {
    if let Ok(mut guard) = state.hitbox.lock() {
        guard.dragging = dragging;
    }
}

#[tauri::command]
fn resize_anchored(
    window: WebviewWindow,
    width: f64,
    height: f64,
    snap_top_right: bool,
) -> Result<(), String> {
    if cfg!(target_os = "windows") {
        if snap_top_right {
            return snap_to_top_right(window);
        }
        return Ok(());
    }

    let scale = window.scale_factor().unwrap_or(1.0);
    let new_phys_w = (width * scale).round() as i32;

    if snap_top_right {
        position_at_top_right(&window, new_phys_w, scale)?;
    } else if let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) {
        let right_edge = pos.x + size.width as i32;
        let new_x = right_edge - new_phys_w;
        window
            .set_position(PhysicalPosition::new(new_x, pos.y))
            .map_err(|e| e.to_string())?;
    }

    window
        .set_size(LogicalSize::new(width, height))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn snap_to_top_right(window: WebviewWindow) -> Result<(), String> {
    let scale = window.scale_factor().unwrap_or(1.0);
    let width = if cfg!(target_os = "windows") {
        (CANVAS_WIDTH * scale).round() as i32
    } else {
        window
            .outer_size()
            .map(|s| s.width as i32)
            .unwrap_or((CANVAS_WIDTH * scale).round() as i32)
    };
    position_at_top_right(&window, width, scale)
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

        loop {
            std::thread::sleep(Duration::from_millis(18));

            let mut pt = POINT { x: 0, y: 0 };
            let has_cursor = unsafe { GetCursorPos(&mut pt) != 0 };
            if !has_cursor {
                continue;
            }

            let lbutton_down = unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 };

            let (width, height, dragging) = match hitbox.lock() {
                Ok(mut guard) => {
                    if guard.dragging && !lbutton_down {
                        guard.dragging = false;
                    }
                    (guard.width, guard.height, guard.dragging)
                }
                Err(_) => continue,
            };

            let inside = if let Ok(pos) = window.outer_position() {
                let scale = window.scale_factor().unwrap_or(1.0);
                let right_px = pos.x + ((CANVAS_WIDTH - EDGE_INSET) * scale).round() as i32;
                let top_px = pos.y + (EDGE_INSET * scale).round() as i32;
                let left_px = right_px - (width * scale).round() as i32;
                let bottom_px = top_px + (height * scale).round() as i32;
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
                    let _ = snap_to_top_right(win);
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
            resize_anchored,
            snap_to_top_right,
            quit_app
        ])
        .setup(move |app| {
            setup_tray(app.handle())?;

            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_size(LogicalSize::new(CANVAS_WIDTH, CANVAS_HEIGHT));
                let _ = snap_to_top_right(win.clone());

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
