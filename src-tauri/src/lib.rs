mod telemetry;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow};

use telemetry::types::TelemetrySnapshot;
use telemetry::TelemetryCollector;

struct AppState {
    latest: Arc<Mutex<TelemetrySnapshot>>,
}

#[tauri::command]
fn get_telemetry(state: State<'_, AppState>) -> TelemetrySnapshot {
    state.latest.lock().map(|g| g.clone()).unwrap_or_default()
}

#[tauri::command]
fn resize_anchored(
    window: WebviewWindow,
    width: f64,
    height: f64,
    snap_top_right: bool,
) -> Result<(), String> {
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
    let width = window
        .outer_size()
        .map(|s| s.width as i32)
        .unwrap_or((220.0 * scale).round() as i32);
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
        let margin = (8.0 * scale).round() as i32;
        let x = area.position.x + area.size.width as i32 - phys_width - margin;
        let y = area.position.y + margin;
        window
            .set_position(PhysicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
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
    let bg_latest = Arc::clone(&latest);

    tauri::Builder::default()
        .manage(AppState { latest })
        .invoke_handler(tauri::generate_handler![
            get_telemetry,
            resize_anchored,
            snap_to_top_right,
            quit_app
        ])
        .setup(move |app| {
            setup_tray(app.handle())?;

            if let Some(win) = app.get_webview_window("main") {
                let _ = snap_to_top_right(win);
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
