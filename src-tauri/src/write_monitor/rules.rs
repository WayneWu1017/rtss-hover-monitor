use serde::{Deserialize, Serialize};

/// A single monitored process rule. Empty strings mean "not set".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub process_name: String,
    pub path_contains: String,
}

/// Monitor settings: on/off switch, per-hour threshold and the rule list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorSettings {
    pub enabled: bool,
    pub threshold_gb: u32,
    pub rules: Vec<Rule>,
}

/// Default rules and settings.
pub fn default_settings() -> MonitorSettings {
    MonitorSettings {
        enabled: true,
        threshold_gb: 5,
        rules: vec![
            Rule {
                id: "antigravity".into(),
                label: "Antigravity".into(),
                enabled: true,
                process_name: String::new(),
                path_contains: r"\antigravity\".into(),
            },
            Rule {
                id: "agy".into(),
                label: "agy".into(),
                enabled: true,
                process_name: "agy.exe".into(),
                path_contains: String::new(),
            },
            Rule {
                id: "claude".into(),
                label: "Claude".into(),
                enabled: true,
                process_name: "claude.exe".into(),
                path_contains: String::new(),
            },
            Rule {
                id: "codex".into(),
                label: "Codex".into(),
                enabled: true,
                process_name: "codex.exe".into(),
                path_contains: String::new(),
            },
            Rule {
                id: "cursor".into(),
                label: "Cursor".into(),
                enabled: true,
                process_name: "Cursor.exe".into(),
                path_contains: String::new(),
            },
        ],
    }
}

fn normalize_exe(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    if name.to_ascii_lowercase().ends_with(".exe") {
        name.to_string()
    } else {
        format!("{name}.exe")
    }
}

fn normalize_path(path: &str) -> String {
    path.trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .trim()
        .replace('/', "\\")
}

/// Cleans user input: trims, strips surrounding quotes, converts `/` to `\`,
/// appends `.exe` to non-empty process names, drops empty rules, fixes
/// duplicate/empty ids and fills empty labels.
pub fn sanitize_settings(s: MonitorSettings) -> MonitorSettings {
    let mut out = MonitorSettings {
        enabled: s.enabled,
        threshold_gb: s.threshold_gb.clamp(1, 1000),
        rules: Vec::new(),
    };
    let mut used_ids: std::collections::HashSet<String> = std::collections::HashSet::new();

    for rule in s.rules {
        let process_name = normalize_exe(rule.process_name.trim());
        let path_contains = normalize_path(&rule.path_contains);
        if process_name.is_empty() && path_contains.is_empty() {
            continue;
        }

        let mut id = rule.id.trim().to_string();
        if id.is_empty() || !used_ids.insert(id.clone()) {
            let mut n = 1u32;
            while used_ids.contains(&format!("rule-{n}")) {
                n += 1;
            }
            id = format!("rule-{n}");
            used_ids.insert(id.clone());
        }

        let mut label = rule.label.trim().to_string();
        if label.is_empty() {
            label = if !process_name.is_empty() {
                process_name.clone()
            } else {
                path_contains.clone()
            };
        }

        out.rules.push(Rule {
            id,
            label,
            enabled: rule.enabled,
            process_name,
            path_contains,
        });
    }

    out
}

/// Returns the first enabled rule whose non-empty fields both match,
/// comparing case-insensitively. Empty fields impose no constraint.
pub fn match_rule<'a>(
    rules: &'a [Rule],
    exe_name: &str,
    path: Option<&str>,
) -> Option<&'a Rule> {
    let exe_lower = exe_name.to_lowercase();
    let path_lower = path.map(|p| p.to_lowercase());

    rules.iter().find(|rule| {
        if !rule.enabled {
            return false;
        }
        if !rule.process_name.is_empty()
            && !exe_lower.eq_ignore_ascii_case(&rule.process_name)
        {
            return false;
        }
        if !rule.path_contains.is_empty() {
            match &path_lower {
                Some(p) if p.contains(&rule.path_contains.to_lowercase()) => {}
                _ => return false,
            }
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(name: &str, path: Option<&str>) -> Option<String> {
        match_rule(&default_settings().rules, name, path).map(|r| r.id.clone())
    }

    #[test]
    fn defaults_match_real_install_paths() {
        let base = r"C:\Users\u\AppData\Local\Programs\antigravity";
        assert_eq!(id("language_server.exe", Some(&format!(r"{base}\resources\bin\language_server.exe"))).as_deref(), Some("antigravity"));
        assert_eq!(id("agy.exe", Some(r"C:\Users\u\AppData\Local\agy\bin\agy.exe")).as_deref(), Some("agy"));
        assert_eq!(id("claude.exe", None).as_deref(), Some("claude"));
        assert_eq!(id("codex.exe", None).as_deref(), Some("codex"));
        assert_eq!(id("Cursor.exe", None).as_deref(), Some("cursor"));
        assert_eq!(id("language_server.exe", Some(r"C:\other\language_server.exe")), None);
        assert_eq!(id("language_server.exe", None), None);
    }

    #[test]
    fn matching_tolerates_how_people_type_rules() {
        let rule = |name: &str, path: &str| Rule { id: "x".into(), label: "X".into(), enabled: true,
            process_name: name.into(), path_contains: path.into() };
        let s = sanitize_settings(MonitorSettings { enabled: true, threshold_gb: 5,
            rules: vec![rule(" cursor ", ""), ] });
        assert!(match_rule(&s.rules, "Cursor.exe", None).is_some());
        let s = sanitize_settings(MonitorSettings { enabled: true, threshold_gb: 5,
            rules: vec![rule("", "\"C:/Tools/MyAI/\"")] });
        assert!(match_rule(&s.rules, "a.exe", Some(r"c:\tools\myai\a.exe")).is_some());
    }

    #[test]
    fn both_fields_must_match_disabled_rules_are_skipped_and_first_wins() {
        let mut s = default_settings();
        s.rules[1].enabled = false;
        assert!(match_rule(&s.rules, "agy.exe", None).is_none());
        s.rules[0].process_name = "language_server.exe".into();
        assert!(match_rule(&s.rules, "Antigravity.exe", Some(r"C:\antigravity\Antigravity.exe")).is_none());
    }

    #[test]
    fn odd_input_neither_panics_nor_leaves_an_empty_looking_rule() {
        let rule = |name: &str, path: &str| Rule { id: "x".into(), label: "X".into(), enabled: true,
            process_name: name.into(), path_contains: path.into() };
        let out = sanitize_settings(MonitorSettings { rules: vec![rule("中文", "")], ..default_settings() });
        assert_eq!(out.rules[0].process_name, "中文.exe");
        let out = sanitize_settings(MonitorSettings { rules: vec![rule("", "\"\"")], ..default_settings() });
        assert!(out.rules.is_empty());
    }

    #[test]
    fn sanitize_clamps_and_drops() {
        let mut s = default_settings();
        s.threshold_gb = 0;
        s.rules.push(Rule { id: "".into(), label: "".into(), enabled: true, process_name: "".into(), path_contains: "  ".into() });
        s.rules.push(Rule { id: "agy".into(), label: "".into(), enabled: true, process_name: "foo.exe".into(), path_contains: "".into() });
        let out = sanitize_settings(s);
        assert_eq!(out.threshold_gb, 1);
        assert_eq!(out.rules.len(), 6);
        assert_ne!(out.rules[5].id, "agy");
        assert_eq!(out.rules[5].label, "foo.exe");
        assert_eq!(sanitize_settings(MonitorSettings { threshold_gb: 5000, ..default_settings() }).threshold_gb, 1000);
    }
}