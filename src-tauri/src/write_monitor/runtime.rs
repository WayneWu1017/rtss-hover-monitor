//! The Tauri execution layer: a background thread that samples and steps the
//! [`Engine`](crate::write_monitor::engine::Engine) once per second, the
//! notifications for alerts and the commands and events the UI uses.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use crate::config::Locale;
use crate::write_monitor::accounting::{Alert, Clock, DayRecord, MonitorView};
use crate::write_monitor::engine::Engine;
use crate::write_monitor::rules::{default_settings, MonitorSettings};

/// Listing every process costs about 10 ms, so sampling every second would put
/// the monitor over its CPU budget of 1% of a core.
const TICK_MS: u64 = 2000;
const VIEW_EVENT: &str = "write-monitor";
const SETTINGS_EVENT: &str = "write-monitor-settings-changed";

/// The engine shared between the commands and the sampling thread.
type SharedEngine = Arc<Mutex<Engine>>;

/// Formats one alert as `(title, body)` in `locale`.
pub fn alert_text(locale: Locale, alert: &Alert) -> (String, String) {
    let gb = alert.bytes_1h as f64 / crate::write_monitor::GIB as f64;
    let text = if gb < 100.0 {
        format!("{gb:.1}")
    } else {
        format!("{gb:.0}")
    };
    match locale {
        Locale::En => (
            "High AI write volume".to_string(),
            format!(
                "{} wrote {text} GB in the last hour (limit {} GB)",
                alert.label, alert.threshold_gb
            ),
        ),
        Locale::ZhTw => (
            "AI 寫入量偏高".to_string(),
            format!(
                "{} 最近 1 小時寫入 {text} GB（門檻 {} GB）",
                alert.label, alert.threshold_gb
            ),
        ),
    }
}

/// Current UI language, read from the managed [`AppState`](crate::AppState).
fn locale_of(app: &AppHandle) -> Locale {
    match app.try_state::<crate::AppState>() {
        Some(state) => state
            .layout
            .lock()
            .map(|layout| layout.locale)
            .unwrap_or_default(),
        None => Locale::default(),
    }
}

/// Sends one notification, logging failures instead of propagating them.
fn notify(app: &AppHandle, alert: &Alert) {
    let (title, body) = alert_text(locale_of(app), alert);
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("[write-monitor] notification failed: {e}");
    }
}

/// Unix time in milliseconds on every platform.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The current clock. On Windows the local date comes from `GetLocalTime`;
/// elsewhere the UTC date is used (the feature is Windows-only anyway).
fn current_clock() -> Clock {
    #[cfg(windows)]
    let today = crate::write_monitor::sampler::local_date();
    #[cfg(not(windows))]
    let today = {
        use std::time::{SystemTime, UNIX_EPOCH};
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        // Days-from-civil for the UTC date; good enough for a hidden feature.
        let (y, m, d) = ymd_from_days((secs / 86_400) as i64);
        format!("{y:04}-{m:02}-{d:02}")
    };
    Clock {
        unix_ms: now_ms(),
        today,
    }
}

/// Howard Hinnant's civil_from_days: days since 1970-01-01 to (y, m, d).
#[cfg(not(windows))]
fn ymd_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The view with `supported` reflecting this platform. The engine always
/// reports `supported: true`; non-Windows builds hide the feature instead.
fn platform_view(engine: &Engine) -> MonitorView {
    let mut view = engine.view(now_ms());
    if !cfg!(windows) {
        view.supported = false;
    }
    view
}

/// The view when the engine is unavailable (poisoned lock); the feature is
/// simply hidden.
fn unsupported_view() -> MonitorView {
    MonitorView {
        supported: false,
        enabled: false,
        threshold_gb: 0,
        today: String::new(),
        rows: Vec::new(),
        unreadable_count: 0,
        any_own_over: false,
    }
}

/// Registers the engine and, on Windows, starts the per-second sampling
/// thread. `dir` is the app config directory holding the write-monitor files.
pub fn start(app: &AppHandle, dir: PathBuf) {
    let engine = Arc::new(Mutex::new(Engine::load(dir, now_ms())));
    app.manage(engine.clone());
    let initial = match engine.lock() {
        Ok(e) => platform_view(&e),
        Err(_) => unsupported_view(),
    };
    let _ = app.emit(VIEW_EVENT, &initial);

    #[cfg(windows)]
    {
        let handle = app.clone();
        std::thread::spawn(move || {
            let mut last_view: Option<MonitorView> = None;
            // The sampler holds Windows process handles, so it is created
            // inside this thread (handles are not `Send`).
            let mut sampler = crate::write_monitor::sampler::Sampler::new();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(TICK_MS));

                let Some(engine) = handle.try_state::<SharedEngine>() else {
                    continue;
                };
                let enabled = engine
                    .lock()
                    .map(|e| e.settings().enabled)
                    .unwrap_or(false);
                // Sample WITHOUT holding the engine lock.
                let samples = if enabled { sampler.sample() } else { Vec::new() };
                let clock = current_clock();
                let alerts = match engine.lock() {
                    Ok(mut e) => e.step(&samples, &clock),
                    Err(_) => continue,
                };
                let view = match engine.lock() {
                    Ok(e) => platform_view(&e),
                    Err(_) => continue,
                };

                if enabled {
                    for alert in &alerts {
                        notify(&handle, alert);
                    }
                    let _ = handle.emit(VIEW_EVENT, &view);
                } else if last_view.as_ref() != Some(&view) {
                    let _ = handle.emit(VIEW_EVENT, &view);
                }
                last_view = Some(view);
            }
        });
    }
}

/// Persists everything that is not on disk yet (app exit).
pub fn flush(app: &AppHandle) {
    if let Some(engine) = app.try_state::<SharedEngine>() {
        if let Ok(mut e) = engine.lock() {
            e.flush();
        }
    }
}

/// Emits the settings event and the new view; shared by the two commands
/// that change the settings.
fn emit_after_change(app: &AppHandle, engine: &SharedEngine, saved: &MonitorSettings) {
    let _ = app.emit(SETTINGS_EVENT, saved);
    if let Ok(e) = engine.lock() {
        let _ = app.emit(VIEW_EVENT, &platform_view(&e));
    }
}

#[tauri::command]
pub fn get_write_monitor_view(engine: State<'_, SharedEngine>) -> MonitorView {
    engine.lock().map(|e| platform_view(&e)).unwrap_or_else(|_| unsupported_view())
}

#[tauri::command]
pub fn get_write_monitor_settings(engine: State<'_, SharedEngine>) -> MonitorSettings {
    engine
        .lock()
        .map(|e| e.settings().clone())
        .unwrap_or_else(|_| default_settings())
}

#[tauri::command]
pub fn save_write_monitor_settings(
    app: AppHandle,
    engine: State<'_, SharedEngine>,
    settings: MonitorSettings,
) -> Result<MonitorSettings, String> {
    let now_ms = now_ms();
    let saved = {
        let mut e = engine.lock().map_err(|_| "write monitor is busy")?;
        e.apply_settings(settings, now_ms)?
    };
    let shared: SharedEngine = engine.inner().clone();
    emit_after_change(&app, &shared, &saved);
    Ok(saved)
}

#[tauri::command]
pub fn reset_write_monitor_rules(
    app: AppHandle,
    engine: State<'_, SharedEngine>,
) -> Result<MonitorSettings, String> {
    let now_ms = now_ms();
    let saved = {
        let mut e = engine.lock().map_err(|_| "write monitor is busy")?;
        // Restore only the rule list; keep enabled and threshold.
        let mut settings = e.settings().clone();
        settings.rules = default_settings().rules;
        e.apply_settings(settings, now_ms)?
    };
    let shared: SharedEngine = engine.inner().clone();
    emit_after_change(&app, &shared, &saved);
    Ok(saved)
}

#[tauri::command]
pub fn get_write_monitor_history(engine: State<'_, SharedEngine>) -> Vec<DayRecord> {
    engine.lock().map(|e| e.history()).unwrap_or_default()
}

#[tauri::command]
pub fn test_write_notification(app: AppHandle) -> Result<(), String> {
    let alert = Alert {
        rule_id: "test".into(),
        label: "Hover Monitor".into(),
        bytes_1h: 15_246_000_000,
        threshold_gb: 5,
    };
    let (title, body) = alert_text(locale_of(&app), &alert);
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_text_is_localized() {
        let a = Alert { rule_id: "agy".into(), label: "agy".into(), bytes_1h: 15_246_000_000, threshold_gb: 5 };
        assert_eq!(alert_text(Locale::ZhTw, &a),
            ("AI 寫入量偏高".into(), "agy 最近 1 小時寫入 14.2 GB（門檻 5 GB）".into()));
        assert_eq!(alert_text(Locale::En, &a),
            ("High AI write volume".into(), "agy wrote 14.2 GB in the last hour (limit 5 GB)".into()));
    }
}