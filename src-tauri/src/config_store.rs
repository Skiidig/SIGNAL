//! Atomic local configuration persistence with corruption recovery.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use signal_core::config::{sanitize_config, validate_config, Config, ConfigIssue, IssueSeverity};
use signal_core::SelectionMode;

const MAX_CONFIG_BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug)]
pub struct LoadResult {
    pub config: Config,
    pub issues: Vec<ConfigIssue>,
    /// Set when a corrupt file was moved aside.
    pub recovered_from: Option<PathBuf>,
}

pub fn load(path: &Path) -> LoadResult {
    match std::fs::read(path) {
        Ok(bytes) if bytes.len() as u64 > MAX_CONFIG_BYTES => {
            let backup = backup_corrupt(path);
            let mut issues = vec![ConfigIssue {
                field: "config".into(),
                message: "configuration file was too large and was reset".into(),
                severity: IssueSeverity::Warning,
            }];
            let (config, more) = sanitize_config(Config::default());
            issues.extend(more);
            let _ = save(path, &config);
            LoadResult {
                config,
                issues,
                recovered_from: backup,
            }
        }
        Ok(bytes) => match parse_config(&bytes) {
            Ok((parsed, needs_pause)) => {
                let (mut config, mut issues) = sanitize_config(parsed);
                if needs_pause {
                    // Bootstrap consumes this config before the engine starts. Keep
                    // the pause even when the legacy file cannot be replaced.
                    config.selection.mode = SelectionMode::Paused;
                    issues.push(ConfigIssue {
                        field: "selection.mode".into(),
                        message: "Broadcasting was paused after updating your privacy settings. Choose Resume when you want to share application identity.".into(),
                        severity: IssueSeverity::Warning,
                    });
                    if let Err(save_issues) = save(path, &config) {
                        issues.extend(save_issues);
                    }
                } else if !issues.is_empty() {
                    let _ = save(path, &config);
                }
                LoadResult {
                    config,
                    issues,
                    recovered_from: None,
                }
            }
            Err(_) => {
                let backup = backup_corrupt(path);
                let mut issues = vec![ConfigIssue {
                    field: "config".into(),
                    message: "configuration file was invalid JSON; defaults restored".into(),
                    severity: IssueSeverity::Warning,
                }];
                let (config, more) = sanitize_config(Config::default());
                issues.extend(more);
                let _ = save(path, &config);
                LoadResult {
                    config,
                    issues,
                    recovered_from: backup,
                }
            }
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let (config, issues) = sanitize_config(Config::default());
            let _ = save(path, &config);
            LoadResult {
                config,
                issues,
                recovered_from: None,
            }
        }
        Err(_) => {
            let mut issues = vec![ConfigIssue {
                field: "config".into(),
                message: "configuration could not be read; using in-memory defaults".into(),
                severity: IssueSeverity::Warning,
            }];
            let (config, more) = sanitize_config(Config::default());
            issues.extend(more);
            LoadResult {
                config,
                issues,
                recovered_from: None,
            }
        }
    }
}

fn parse_config(bytes: &[u8]) -> serde_json::Result<(Config, bool)> {
    #[derive(serde::Deserialize)]
    struct LegacyConfig {
        privacy: Option<LegacyPrivacy>,
    }

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct LegacyPrivacy {
        show_app_names: Option<bool>,
    }

    let legacy: LegacyConfig = serde_json::from_slice(bytes)?;
    let needs_pause = legacy.privacy.and_then(|privacy| privacy.show_app_names) == Some(false);
    let config = serde_json::from_slice(bytes)?;
    Ok((config, needs_pause))
}

pub fn save(path: &Path, config: &Config) -> Result<(), Vec<ConfigIssue>> {
    let issues = validate_config(config);
    if issues
        .iter()
        .any(|issue| issue.severity == IssueSeverity::Error)
    {
        return Err(issues);
    }
    let Ok(bytes) = serde_json::to_vec_pretty(config) else {
        return Err(vec![ConfigIssue {
            field: "config".into(),
            message: "configuration could not be serialized".into(),
            severity: IssueSeverity::Error,
        }]);
    };
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err(vec![ConfigIssue {
            field: "config".into(),
            message: "configuration is unexpectedly large".into(),
            severity: IssueSeverity::Error,
        }]);
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&temp, &bytes).map_err(|_| {
        vec![ConfigIssue {
            field: "config".into(),
            message: "could not write the configuration file".into(),
            severity: IssueSeverity::Error,
        }]
    })?;
    std::fs::rename(&temp, path).map_err(|_| {
        let _ = std::fs::remove_file(&temp);
        vec![ConfigIssue {
            field: "config".into(),
            message: "could not replace the configuration file".into(),
            severity: IssueSeverity::Error,
        }]
    })?;
    Ok(())
}

fn backup_corrupt(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let backup = path.with_file_name(format!("config.corrupt-{stamp}.json"));
    if std::fs::rename(path, &backup).is_ok() {
        Some(backup)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy_config(path: &Path, show_names: bool, selection: &str) {
        let value = serde_json::json!({
            "discord": {"mode": "live", "appId": "111111111111111111"},
            "privacy": {"showAppNames": show_names, "showReasoning": true},
            "selection": {"mode": selection, "pinnedProfileId": "opencode"}
        });
        std::fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
    }

    #[test]
    fn legacy_hidden_config_persists_pause_across_restart() {
        let dir = temp_dir("legacy-hidden");
        let path = dir.join("config.json");
        legacy_config(&path, false, "pinned");
        let loaded = load(&path);
        assert_eq!(
            loaded.config.selection.mode,
            signal_core::SelectionMode::Paused
        );
        assert_eq!(loaded.config.discord.mode, signal_core::TransportMode::Live);
        assert_eq!(
            loaded.config.selection.pinned_profile_id.as_deref(),
            Some("opencode")
        );
        assert!(loaded.config.privacy.show_reasoning);
        assert!(!std::fs::read_to_string(&path)
            .unwrap()
            .contains("showAppNames"));
        assert_eq!(load(&path).config, loaded.config);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_hidden_config_remains_paused_when_migration_write_fails() {
        let dir = temp_dir("legacy-write-failure");
        let path = dir.join("config.json");
        legacy_config(&path, false, "foreground");
        let before = std::fs::read(&path).unwrap();
        std::fs::create_dir(path.with_extension(format!("tmp-{}", std::process::id()))).unwrap();
        for _ in 0..2 {
            let loaded = load(&path);
            assert_eq!(
                loaded.config.selection.mode,
                signal_core::SelectionMode::Paused
            );
            assert!(loaded
                .issues
                .iter()
                .any(|issue| issue.severity == IssueSeverity::Error));
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_visible_config_preserves_publication_mode() {
        let dir = temp_dir("legacy-visible");
        let path = dir.join("config.json");
        for (mode, expected) in [
            ("pinned", signal_core::SelectionMode::Pinned),
            ("paused", signal_core::SelectionMode::Paused),
        ] {
            legacy_config(&path, true, mode);
            assert_eq!(load(&path).config.selection.mode, expected);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "signal-config-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trips_configuration() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("config.json");
        let config = Config::default();
        save(&path, &config).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.config, config);
        assert!(loaded.recovered_from.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovers_from_invalid_json() {
        let dir = temp_dir("corrupt");
        let path = dir.join("config.json");
        std::fs::write(&path, b"{not json").unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.config, Config::default());
        assert!(loaded.recovered_from.is_some());
        assert!(loaded.recovered_from.unwrap().exists());
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repairs_invalid_values() {
        let dir = temp_dir("repair");
        let path = dir.join("config.json");
        let mut config = Config::default();
        config.selection.switch_debounce_ms = 1;
        std::fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.config.selection.switch_debounce_ms, 250);
        assert!(!loaded.issues.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_invalid_live_config() {
        let dir = temp_dir("validate");
        let path = dir.join("config.json");
        let mut config = Config::default();
        config.discord.mode = signal_core::config::TransportMode::Live;
        assert!(save(&path, &config).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
