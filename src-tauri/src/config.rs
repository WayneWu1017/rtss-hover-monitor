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

/// Persisted dashboard layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutConfig {
    pub version: u32,
    pub locale: Locale,
    pub page1: Vec<LayoutItem>,
    pub page2: Vec<LayoutItem>,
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

/// Normalizes a config: resets the version, clamps spans to `1..=2`, and
/// deduplicates items by id within each page (keeping first-seen order).
pub fn sanitize_config(config: LayoutConfig) -> LayoutConfig {
    let LayoutConfig {
        version: _,
        locale,
        page1,
        page2,
    } = config;
    LayoutConfig {
        version: 1,
        locale,
        page1: sanitize_page(page1),
        page2: sanitize_page(page2),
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
}
