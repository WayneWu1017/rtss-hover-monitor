use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::telemetry::types::TelemetrySnapshot;

/// UI language selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Locale {
    #[default]
    #[serde(rename = "en")]
    En,
    #[serde(rename = "zh-TW")]
    ZhTw,
}

/// A single tile in the dashboard grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutItem {
    pub id: String,
    pub span: u8,
}

/// Theme colors and effects persisted alongside the layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeConfig {
    pub bg_tint: String,
    pub bg_opacity: f64,
    pub sheen_intensity: f64,
    pub grain_intensity: f64,
    pub border_color: String,
    pub border_opacity: f64,
    pub text_primary: String,
    pub text_label: String,
    pub text_halo_color: String,
    pub text_halo_intensity: f64,
    pub accent_gpu: String,
    pub accent_cpu: String,
    pub accent_power: String,
    pub surface_btn_opacity: f64,
    pub font_scale: f64,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            bg_tint: "#101520".to_string(),
            bg_opacity: 0.56,
            sheen_intensity: 0.20,
            grain_intensity: 0.045,
            border_color: "#ffffff".to_string(),
            border_opacity: 0.25,
            text_primary: "#f4f4f5".to_string(),
            text_label: "#a1a1aa".to_string(),
            text_halo_color: "#000000".to_string(),
            text_halo_intensity: 0.72,
            accent_gpu: "#6ee7b7".to_string(),
            accent_cpu: "#67e8f9".to_string(),
            accent_power: "#fbbf24".to_string(),
            surface_btn_opacity: 0.08,
            font_scale: 1.0,
        }
    }
}

/// Persisted dashboard layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutConfig {
    pub version: u32,
    pub locale: Locale,
    pub page1: Vec<LayoutItem>,
    pub page2: Vec<LayoutItem>,
    #[serde(default)]
    pub theme: ThemeConfig,
}

const PAGE1_IDS: [&str; 12] = [
    "gpu_clock",
    "cpu_clock",
    "gpu_temp",
    "cpu_temp",
    "gpu_power",
    "cpu_power",
    "gpu_usage",
    "cpu_usage",
    "vram",
    "ram",
    "gpu_mc",
    "total_power",
];

/// Builds the default layout from the hardware detected in `snap`.
pub fn default_layout_from_snapshot(snap: &TelemetrySnapshot, locale: Locale) -> LayoutConfig {
    let page1 = PAGE1_IDS
        .iter()
        .map(|id| LayoutItem {
            id: (*id).to_string(),
            span: 1,
        })
        .collect();

    let mut page2: Vec<LayoutItem> = Vec::new();
    page2.push(LayoutItem {
        id: "gpu_fan".to_string(),
        span: 2,
    });
    for (idx, _fan) in snap.fans.iter().take(2).enumerate() {
        page2.push(LayoutItem {
            id: format!("fan:{idx}"),
            span: 1,
        });
    }
    if snap.disks.is_empty() {
        page2.push(LayoutItem {
            id: "disk:C:".to_string(),
            span: 2,
        });
    } else {
        for disk in snap.disks.iter().take(2) {
            page2.push(LayoutItem {
                id: format!("disk:{}", disk.letter),
                span: 2,
            });
        }
    }
    page2.push(LayoutItem {
        id: "network".to_string(),
        span: 2,
    });
    page2.push(LayoutItem {
        id: "gpu_enc_dec".to_string(),
        span: 2,
    });
    page2.push(LayoutItem {
        id: "uptime".to_string(),
        span: 1,
    });

    LayoutConfig {
        version: 1,
        locale,
        page1,
        page2,
        theme: ThemeConfig::default(),
    }
}

fn sanitize_page(page: Vec<LayoutItem>) -> Vec<LayoutItem> {
    let mut seen: HashSet<String> = HashSet::new();
    page.into_iter()
        .filter(|item| !item.id.trim().is_empty() && seen.insert(item.id.clone()))
        .map(|mut item| {
            item.span = item.span.clamp(1, 2);
            item
        })
        .collect()
}

fn sanitize_hex(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or("");
    if trimmed.len() == 7
        && hex.len() == 6
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        trimmed.to_lowercase()
    } else {
        fallback.to_string()
    }
}

fn clamp_finite(v: f64, min: f64, max: f64, fallback: f64) -> f64 {
    if !v.is_finite() {
        fallback
    } else {
        v.clamp(min, max)
    }
}

/// Normalizes theme colors to lowercase `#rrggbb` and clamps opacities/intensities.
pub fn sanitize_theme(theme: ThemeConfig) -> ThemeConfig {
    let defaults = ThemeConfig::default();
    ThemeConfig {
        bg_tint: sanitize_hex(&theme.bg_tint, &defaults.bg_tint),
        bg_opacity: clamp_finite(theme.bg_opacity, 0.05, 0.95, defaults.bg_opacity),
        sheen_intensity: clamp_finite(theme.sheen_intensity, 0.0, 0.50, defaults.sheen_intensity),
        grain_intensity: clamp_finite(theme.grain_intensity, 0.0, 0.18, defaults.grain_intensity),
        border_color: sanitize_hex(&theme.border_color, &defaults.border_color),
        border_opacity: clamp_finite(theme.border_opacity, 0.0, 0.80, defaults.border_opacity),
        text_primary: sanitize_hex(&theme.text_primary, &defaults.text_primary),
        text_label: sanitize_hex(&theme.text_label, &defaults.text_label),
        text_halo_color: sanitize_hex(&theme.text_halo_color, &defaults.text_halo_color),
        text_halo_intensity: clamp_finite(theme.text_halo_intensity, 0.0, 1.0, defaults.text_halo_intensity),
        accent_gpu: sanitize_hex(&theme.accent_gpu, &defaults.accent_gpu),
        accent_cpu: sanitize_hex(&theme.accent_cpu, &defaults.accent_cpu),
        accent_power: sanitize_hex(&theme.accent_power, &defaults.accent_power),
        surface_btn_opacity: clamp_finite(theme.surface_btn_opacity, 0.0, 0.35, defaults.surface_btn_opacity),
        font_scale: clamp_finite(theme.font_scale, 0.85, 1.35, defaults.font_scale),
    }
}

/// Normalizes a config: resets the version, clamps spans to `1..=2`, and
/// deduplicates items by id within each page (keeping first-seen order).
pub fn sanitize_config(config: LayoutConfig) -> LayoutConfig {
    let LayoutConfig {
        version: _,
        locale,
        page1,
        page2,
        theme,
    } = config;
    LayoutConfig {
        version: 1,
        locale,
        page1: sanitize_page(page1),
        page2: sanitize_page(page2),
        theme: sanitize_theme(theme),
    }
}

/// Loads the layout from `path`, falling back to snapshot-derived defaults.
pub fn load_or_init_config(path: &Path, snap: &TelemetrySnapshot) -> LayoutConfig {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<LayoutConfig>(&raw).ok())
        .map(sanitize_config)
        .unwrap_or_else(|| default_layout_from_snapshot(snap, Locale::En))
}

/// Persists a sanitized layout to `path`, creating parent directories if needed.
pub fn save_config(path: &Path, config: &LayoutConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create config directory: {e}"))?;
    }
    let sanitized = sanitize_config(config.clone());
    let json =
        serde_json::to_string_pretty(&sanitized).map_err(|e| format!("failed to serialize config: {e}"))?;
    std::fs::write(path, json).map_err(|e| format!("failed to write config: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::types::{DiskDriveStat, FanReading, TelemetrySnapshot};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_config_path(name: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir()
            .join(format!("rtss_hm_test_{}_{}", std::process::id(), id))
            .join(name)
    }

    fn sample_snapshot() -> TelemetrySnapshot {
        TelemetrySnapshot {
            disks: vec![
                DiskDriveStat {
                    letter: "C:".to_string(),
                    ..Default::default()
                },
                DiskDriveStat {
                    letter: "E:".to_string(),
                    ..Default::default()
                },
            ],
            fans: vec![FanReading {
                label: "CPU Fan".to_string(),
                rpm: 1120.0,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn test_roundtrip_config_json() {
        let path = temp_config_path("nested/layout.json");
        let cfg = LayoutConfig {
            version: 1,
            locale: Locale::ZhTw,
            page1: vec![
                LayoutItem {
                    id: "gpu_temp".to_string(),
                    span: 1,
                },
                LayoutItem {
                    id: "rtss_fps".to_string(),
                    span: 2,
                },
            ],
            page2: vec![LayoutItem {
                id: "disk:C:".to_string(),
                span: 2,
            }],
            theme: ThemeConfig::default(),
        };

        save_config(&path, &cfg).expect("save_config should succeed");
        let loaded = load_or_init_config(&path, &TelemetrySnapshot::default());
        assert_eq!(loaded, cfg);

        if let Some(parent) = path.parent().and_then(|p| p.parent()) {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn test_missing_or_corrupt_file_falls_back_to_snapshot_default() {
        let snap = sample_snapshot();
        let missing_path = temp_config_path("missing/layout.json");
        let from_missing = load_or_init_config(&missing_path, &snap);

        assert_eq!(from_missing.version, 1);
        assert_eq!(from_missing.locale, Locale::En);
        assert_eq!(from_missing.page1.len(), 12);
        assert!(from_missing.page1.iter().all(|item| item.span == 1));
        let p2_ids: Vec<&str> = from_missing.page2.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            p2_ids,
            vec![
                "gpu_fan",
                "fan:0",
                "disk:C:",
                "disk:E:",
                "network",
                "gpu_enc_dec",
                "uptime"
            ]
        );

        let corrupt_path = temp_config_path("corrupt/layout.json");
        std::fs::create_dir_all(corrupt_path.parent().unwrap()).unwrap();
        std::fs::write(&corrupt_path, "{bad json").unwrap();
        let from_corrupt = load_or_init_config(&corrupt_path, &snap);
        assert_eq!(from_corrupt, from_missing);

        if let Some(parent) = corrupt_path.parent().and_then(|p| p.parent()) {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn test_default_seeds_disk_c_fallback_when_no_disks_or_fans() {
        let cfg = default_layout_from_snapshot(&TelemetrySnapshot::default(), Locale::En);
        let p2_ids: Vec<&str> = cfg.page2.iter().map(|i| i.id.as_str()).collect();
        assert!(p2_ids.contains(&"disk:C:"));
        assert!(!p2_ids.contains(&"disk:D:"));
        assert!(!p2_ids.iter().any(|id| id.starts_with("fan:")));
    }

    #[test]
    fn test_sanitize_clamps_span_and_dedups_per_page() {
        let dirty = LayoutConfig {
            version: 99,
            locale: Locale::En,
            page1: vec![
                LayoutItem {
                    id: "gpu_temp".to_string(),
                    span: 9,
                },
                LayoutItem {
                    id: "cpu_temp".to_string(),
                    span: 0,
                },
                LayoutItem {
                    id: "gpu_temp".to_string(),
                    span: 1,
                },
            ],
            page2: vec![
                LayoutItem {
                    id: "network".to_string(),
                    span: 2,
                },
                LayoutItem {
                    id: "network".to_string(),
                    span: 1,
                },
            ],
            theme: ThemeConfig::default(),
        };

        let clean = sanitize_config(dirty);
        assert_eq!(clean.version, 1);
        assert_eq!(
            clean.page1,
            vec![
                LayoutItem {
                    id: "gpu_temp".to_string(),
                    span: 2
                },
                LayoutItem {
                    id: "cpu_temp".to_string(),
                    span: 1
                },
            ]
        );
        assert_eq!(
            clean.page2,
            vec![LayoutItem {
                id: "network".to_string(),
                span: 2
            }]
        );
    }

    #[test]
    fn test_legacy_config_without_theme_loads_defaults() {
        let legacy_path = temp_config_path("legacy/layout.json");
        std::fs::create_dir_all(legacy_path.parent().unwrap()).unwrap();
        std::fs::write(
            &legacy_path,
            r#"{
                "version": 1,
                "locale": "zh-TW",
                "page1": [{"id": "gpu_temp", "span": 1}],
                "page2": [{"id": "network", "span": 2}]
            }"#,
        )
        .unwrap();

        let loaded = load_or_init_config(&legacy_path, &TelemetrySnapshot::default());
        assert_eq!(loaded.locale, Locale::ZhTw);
        assert_eq!(loaded.page1.len(), 1);
        assert_eq!(loaded.page2.len(), 1);
        assert_eq!(loaded.theme, ThemeConfig::default());

        let partial_path = temp_config_path("partial/layout.json");
        std::fs::create_dir_all(partial_path.parent().unwrap()).unwrap();
        std::fs::write(
            &partial_path,
            r##"{
                "version": 1,
                "locale": "en",
                "page1": [{"id": "gpu_temp", "span": 1}],
                "page2": [],
                "theme": { "bgTint": "#abcdef" }
            }"##,
        )
        .unwrap();

        let partial = load_or_init_config(&partial_path, &TelemetrySnapshot::default());
        assert_eq!(partial.theme.bg_tint, "#abcdef");
        assert_eq!(partial.theme.bg_opacity, ThemeConfig::default().bg_opacity);
        assert_eq!(partial.theme.accent_gpu, ThemeConfig::default().accent_gpu);
        assert_eq!(partial.theme.font_scale, 1.0);

        if let Some(parent) = legacy_path.parent().and_then(|p| p.parent()) {
            let _ = std::fs::remove_dir_all(parent);
        }
        if let Some(parent) = partial_path.parent().and_then(|p| p.parent()) {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn test_sanitize_theme_normalizes_hex_and_clamps_floats() {
        let dirty = ThemeConfig {
            bg_tint: "  #AbC123  ".to_string(),
            bg_opacity: 2.5,
            sheen_intensity: -0.4,
            grain_intensity: f64::NAN,
            border_color: "invalid".to_string(),
            border_opacity: 1.5,
            text_primary: "#F4F4F5".to_string(),
            text_label: "#12".to_string(),
            text_halo_color: "#123".to_string(),
            text_halo_intensity: -1.0,
            accent_gpu: "#GGGGGG".to_string(),
            accent_cpu: " #67E8F9 ".to_string(),
            accent_power: "".to_string(),
            surface_btn_opacity: 0.9,
            font_scale: 2.0,
        };

        let clean = sanitize_theme(dirty);
        assert_eq!(clean.bg_tint, "#abc123");
        assert_eq!(clean.bg_opacity, 0.95);
        assert_eq!(clean.sheen_intensity, 0.0);
        assert_eq!(clean.grain_intensity, 0.045);
        assert_eq!(clean.border_color, "#ffffff");
        assert_eq!(clean.border_opacity, 0.80);
        assert_eq!(clean.text_primary, "#f4f4f5");
        assert_eq!(clean.text_label, "#a1a1aa");
        assert_eq!(clean.text_halo_color, "#000000");
        assert_eq!(clean.text_halo_intensity, 0.0);
        assert_eq!(clean.accent_gpu, "#6ee7b7");
        assert_eq!(clean.accent_cpu, "#67e8f9");
        assert_eq!(clean.accent_power, "#fbbf24");
        assert_eq!(clean.surface_btn_opacity, 0.35);
        assert_eq!(clean.font_scale, 1.35);
        assert_eq!(
            sanitize_theme(ThemeConfig {
                font_scale: 0.1,
                ..ThemeConfig::default()
            })
            .font_scale,
            0.85
        );
    }
}
