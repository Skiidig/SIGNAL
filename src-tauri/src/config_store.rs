//! Atomic local configuration persistence with corruption recovery.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use signal_core::config::{
    sanitize_config, validate_config, BackgroundPreviewPreference, BackgroundPreviewPreferences,
    Config, ConfigIssue, DurableConsent, IssueSeverity, CONSENT_VERSION,
};
use signal_core::SelectionMode;

const MAX_CONFIG_BYTES: u64 = 512 * 1024;

fn paused_defaults() -> Config {
    let mut config = Config::default();
    config.selection.mode = SelectionMode::Paused;
    config
}

pub fn issue_message(issues: &[ConfigIssue]) -> String {
    let errors: Vec<_> = issues
        .iter()
        .filter(|issue| issue.severity == IssueSeverity::Error)
        .collect();
    let source = if errors.is_empty() {
        issues.iter().collect()
    } else {
        errors
    };
    let mut parts: Vec<_> = source
        .iter()
        .take(3)
        .map(|issue| format!("{}: {}", issue.field, issue.message))
        .collect();
    if source.len() > 3 {
        parts.push(format!("and {} more issue(s)", source.len() - 3));
    }
    parts.join("\n")
}

#[derive(Clone, Debug)]
pub struct LoadResult {
    pub config: Config,
    pub issues: Vec<ConfigIssue>,
    /// Set when a corrupt file was moved aside.
    pub recovered_from: Option<PathBuf>,
}

pub fn load(path: &Path) -> LoadResult {
    match File::open(path).and_then(|file| read_bounded(&file)) {
        Ok(bytes) if bytes.len() as u64 > MAX_CONFIG_BYTES => {
            recover_corrupt(path, "configuration file was too large")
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
            Err(_) => recover_corrupt(path, "configuration file was invalid"),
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
            let (config, more) = sanitize_config(paused_defaults());
            issues.extend(more);
            LoadResult {
                config,
                issues,
                recovered_from: None,
            }
        }
    }
}

fn read_bounded(file: &File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(MAX_CONFIG_BYTES + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn verify_preview_version(file: &File) -> Result<(), String> {
    let bytes = read_bounded(file).map_err(|_| "Could not inspect preview configuration.")?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err("Preview configuration is too large for safe version inspection.".into());
    }
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
        if value.get("version").is_some_and(|version| {
            version.as_u64() != Some(u64::from(signal_core::config::CONFIG_VERSION))
        }) {
            return Err("Preview configuration requires an explicit version migration.".into());
        }
    }
    Ok(())
}

fn recover_corrupt(path: &Path, diagnosis: &str) -> LoadResult {
    let backup = backup_corrupt(path);
    let message = if backup.is_some() {
        format!("{diagnosis}; original preserved and paused defaults loaded")
    } else {
        format!("{diagnosis}; paused defaults loaded in memory because preservation failed")
    };
    let (config, mut issues) = sanitize_config(paused_defaults());
    issues.push(ConfigIssue {
        field: "config".into(),
        message,
        severity: IssueSeverity::Warning,
    });
    if backup.is_some() {
        if let Err(save_issues) = save(path, &config) {
            issues.extend(save_issues);
        }
    }
    LoadResult {
        config,
        issues,
        recovered_from: backup,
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

/// Called with the app's config-write lock. The caller only applies a returned
/// value after the atomic replacement succeeds.
pub fn save_background_preview(
    path: &Path,
    current: &Config,
    preference: BackgroundPreviewPreference,
    enabled: bool,
) -> Result<BackgroundPreviewPreferences, Vec<ConfigIssue>> {
    let mut next = current.clone();
    next.background_preview.set(preference, enabled);
    save(path, &next)?;
    Ok(next.background_preview)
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
    atomic_write(path, &bytes, "configuration", "config")
}

/// Atomic replace via a per-process temp file, `sync_all`, and rename.
/// The caller only applies a returned value after this succeeds, so a
/// write fault leaves both the previous file and in-memory state intact.
fn atomic_write(
    path: &Path,
    bytes: &[u8],
    noun: &str,
    field: &str,
) -> Result<(), Vec<ConfigIssue>> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    let write_issue = || {
        vec![ConfigIssue {
            field: field.into(),
            message: format!("could not write the {noun} file"),
            severity: IssueSeverity::Error,
        }]
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|_| write_issue())?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
        return Err(write_issue());
    }
    std::fs::rename(&temp, path).map_err(|_| {
        let _ = std::fs::remove_file(&temp);
        vec![ConfigIssue {
            field: field.into(),
            message: format!("could not replace the {noun} file"),
            severity: IssueSeverity::Error,
        }]
    })?;
    Ok(())
}

/// The durable-consent file lives beside `config.json` in the profile's
/// `config/` directory, independent of the main configuration version.
pub fn consent_path(config_file: &Path) -> PathBuf {
    config_file
        .parent()
        .map(|parent| parent.join("consent.json"))
        .unwrap_or_else(|| PathBuf::from("consent.json"))
}

#[derive(Clone, Debug)]
pub struct ConsentLoadResult {
    pub consent: DurableConsent,
    pub issues: Vec<ConfigIssue>,
    /// Set when a corrupt/unsupported file was moved aside.
    pub recovered_from: Option<PathBuf>,
}

/// Loads durable consent fail-closed: absent, unreadable, corrupt, or
/// unsupported files all resolve to not granted. A well-formed record at
/// the current version is returned as-is; semantic validity (stale
/// revision, identity match) is decided by `DurableConsent::valid_pair`.
pub fn load_consent(path: &Path) -> ConsentLoadResult {
    match File::open(path).and_then(|file| read_bounded(&file)) {
        Ok(bytes) if bytes.len() as u64 > MAX_CONFIG_BYTES => {
            recover_consent(path, "consent file was too large")
        }
        Ok(bytes) => match serde_json::from_slice::<DurableConsent>(&bytes) {
            Ok(parsed) if parsed.version == CONSENT_VERSION => ConsentLoadResult {
                consent: parsed,
                issues: Vec::new(),
                recovered_from: None,
            },
            Ok(_) => recover_consent(path, "consent file has an unsupported version"),
            Err(_) => recover_consent(path, "consent file was invalid"),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => ConsentLoadResult {
            consent: DurableConsent::default(),
            issues: Vec::new(),
            recovered_from: None,
        },
        Err(_) => ConsentLoadResult {
            consent: DurableConsent::default(),
            issues: vec![ConfigIssue {
                field: "liveConsent".into(),
                message: "live consent could not be read; live publication remains off".into(),
                severity: IssueSeverity::Warning,
            }],
            recovered_from: None,
        },
    }
}

fn recover_consent(path: &Path, diagnosis: &str) -> ConsentLoadResult {
    let backup = backup_corrupt_file(path, "consent");
    let message = if backup.is_some() {
        format!("{diagnosis}; original preserved and consent reset to off")
    } else {
        format!("{diagnosis}; consent reset to off in memory because preservation failed")
    };
    let mut issues = vec![ConfigIssue {
        field: "liveConsent".into(),
        message,
        severity: IssueSeverity::Warning,
    }];
    if backup.is_some() {
        if let Err(save_issues) = save_consent(path, &DurableConsent::default()) {
            issues.extend(save_issues);
        }
    }
    ConsentLoadResult {
        consent: DurableConsent::default(),
        issues,
        recovered_from: backup,
    }
}

/// Persists consent atomically. Refuses unsupported versions and invalid
/// grants outright, so a persisted record can never be a malformed grant.
pub fn save_consent(path: &Path, consent: &DurableConsent) -> Result<(), Vec<ConfigIssue>> {
    let refuse = |message: &str| {
        Err(vec![ConfigIssue {
            field: "liveConsent".into(),
            message: message.into(),
            severity: IssueSeverity::Error,
        }])
    };
    if consent.version != CONSENT_VERSION {
        return refuse("refusing to persist an unsupported consent version");
    }
    if consent.granted && consent.valid_pair(None).is_none() {
        return refuse("refusing to persist an invalid live consent grant");
    }
    let Ok(bytes) = serde_json::to_vec_pretty(consent) else {
        return refuse("live consent could not be serialized");
    };
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return refuse("live consent is unexpectedly large");
    }
    atomic_write(path, &bytes, "consent", "liveConsent")
}

fn backup_corrupt(path: &Path) -> Option<PathBuf> {
    backup_corrupt_file(path, "config")
}

fn backup_corrupt_file(path: &Path, stem: &str) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let backup = path.with_file_name(format!("{stem}.corrupt-{stamp}.json"));
    if crate::preview_profile::move_to_unused(path, &backup).is_ok() {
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
        assert_eq!(loaded.config, paused_defaults());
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

    #[test]
    fn approved_app_preference_is_default_off_and_round_trips_with_no_live_arm() {
        let dir = temp_dir("automation-roundtrip");
        let path = dir.join("config.json");
        legacy_config(&path, true, "foreground");
        let mut config = load(&path).config;
        assert!(!config.automation.enabled);
        config.automation.enabled = true;
        config
            .automation
            .excluded_package_keys
            .insert("pkg:fixture.editor_fixture123".into());
        save(&path, &config).unwrap();
        let restarted = load(&path).config;
        assert_eq!(restarted.automation, config.automation);
        assert_eq!(
            crate::state::session_transport(false, restarted.discord.mode),
            signal_core::TransportMode::Mock
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejected_automation_save_preserves_policy_on_restart() {
        let dir = temp_dir("automation-write-failure");
        let path = dir.join("config.json");
        let saved = Config::default();
        save(&path, &saved).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let mut next = saved.clone();
        next.automation.enabled = true;
        let blocking_temp = path.with_extension(format!("tmp-{}", std::process::id()));
        std::fs::create_dir(&blocking_temp).unwrap();
        assert!(save(&path, &next).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(load(&path).config, saved);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_saved_automation_pauses_instead_of_falling_back_to_legacy_selection() {
        let dir = temp_dir("automation-invalid");
        let path = dir.join("config.json");
        for bytes in [
            br#"{"automation":{"enabled":"true"}}"#.as_slice(),
            br#"{"automation":{"enabled":true,"excludedPackageKeys":["exe:unresolved.exe"]}}"#
                .as_slice(),
            br#"{"version":99,"automation":{"enabled":true}}"#.as_slice(),
        ] {
            std::fs::write(&path, bytes).unwrap();
            let recovered = load(&path);
            assert!(!recovered.config.automation.enabled);
            assert_eq!(recovered.config.selection.mode, SelectionMode::Paused);
            assert!(!recovered.issues.is_empty());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recoverable_automation_config_keeps_valid_exclusions() {
        let dir = temp_dir("automation-retains-exclusions");
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            br#"{"automation":{"enabled":true,"excludedPackageKeys":["pkg:fixture.editor_fixture123","broken"]}}"#,
        ).unwrap();
        let repaired = load(&path).config;
        assert_eq!(repaired.selection.mode, SelectionMode::Paused);
        assert!(!repaired.automation.enabled);
        assert_eq!(
            repaired.automation.excluded_package_keys,
            ["pkg:fixture.editor_fixture123".into()].into()
        );
        assert_eq!(load(&path).config, repaired);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn background_preview_repair_keeps_approved_rules_and_exclusions() {
        let dir = temp_dir("background-preview-repair");
        let path = dir.join("config.json");
        let mut original = Config::default();
        let key = "pkg:fixture.editor_fixture123".to_owned();
        original.automation.enabled = true;
        original
            .automation
            .excluded_package_keys
            .insert(key.clone());
        original
            .universal_apps
            .push(signal_core::config::UniversalApp {
                key,
                display_name: "Fixture editor".into(),
                exe_names: vec!["fixture.exe".into()],
                package_family: Some("fixture.editor_fixture123".into()),
                enabled: true,
                ..Default::default()
            });
        let mut base = serde_json::to_value(&original).unwrap();
        base.as_object_mut().unwrap().remove("backgroundPreview");
        let base = serde_json::to_string(&base).unwrap();
        for section in [
            "null",
            r#"{"startup":true}"#,
            r#"{"version":2,"startup":true}"#,
            r#"{"version":1,"startup":"true"}"#,
            r#"{"version":1,"startup":true,"startup":false}"#,
            r#"{"version":1,"liveArmed":true}"#,
        ] {
            std::fs::write(
                &path,
                format!("{{\"backgroundPreview\":{section},{}", &base[1..]),
            )
            .unwrap();
            let loaded = load(&path);
            assert!(loaded
                .issues
                .iter()
                .any(|issue| issue.field == "backgroundPreview"));
            assert_eq!(loaded.config, original);
            assert_eq!(load(&path).config, original);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn background_preview_round_trips_opt_in_and_opt_out_without_arming() {
        let dir = temp_dir("background-preview-restart");
        let path = dir.join("config.json");
        let fresh = load(&path).config;
        assert_eq!(
            fresh.background_preview,
            BackgroundPreviewPreferences::default()
        );
        std::fs::write(&path, br#"{"tray":{"closeToTray":true,"startMinimized":true},"startup":{"enabled":true},"discord":{"mode":"live","appId":"111111111111111111"}}"#).unwrap();
        let mut legacy = load(&path).config;
        assert_eq!(legacy.background_preview, fresh.background_preview);
        legacy.startup.enabled = false; // Preview background writes never grant startup.
        legacy.background_preview =
            save_background_preview(&path, &legacy, BackgroundPreviewPreference::Startup, true)
                .unwrap();
        let restarted = load(&path).config;
        assert_eq!(restarted, legacy);
        assert!(restarted.background_preview.startup);
        assert!(!restarted.background_preview.tray);
        assert_eq!(
            crate::state::session_transport(false, restarted.discord.mode),
            signal_core::config::TransportMode::Mock
        );
        save_background_preview(
            &path,
            &restarted,
            BackgroundPreviewPreference::Startup,
            false,
        )
        .unwrap();
        assert_eq!(
            load(&path).config.background_preview,
            fresh.background_preview
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn background_preview_failed_save_keeps_authoritative_preferences() {
        let dir = temp_dir("background-preview-write-failure");
        let path = dir.join("config.json");
        let saved = load(&path).config;
        let bytes = std::fs::read(&path).unwrap();
        std::fs::create_dir(path.with_extension(format!("tmp-{}", std::process::id()))).unwrap();
        assert!(
            save_background_preview(&path, &saved, BackgroundPreviewPreference::Tray, true)
                .is_err()
        );
        assert!(!saved.background_preview.tray);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(load(&path).config, saved);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn consent_absent_file_loads_default_off_without_creating_it() {
        let dir = temp_dir("consent-absent");
        let path = consent_path(&dir.join("config.json"));
        let loaded = load_consent(&path);
        assert_eq!(loaded.consent, DurableConsent::default());
        assert!(!loaded.consent.granted);
        assert!(loaded.issues.is_empty());
        assert!(loaded.recovered_from.is_none());
        assert!(!path.exists(), "absent consent must not be created on load");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn consent_grant_roundtrips_and_revocation_clears_it() {
        let dir = temp_dir("consent-roundtrip");
        let path = consent_path(&dir.join("config.json"));
        let grant = DurableConsent::granted_for("111111111111111111", 1_700_000_000_000);
        save_consent(&path, &grant).unwrap();
        let loaded = load_consent(&path);
        assert_eq!(loaded.consent, grant);
        assert!(loaded.consent.is_valid_for(Some("111111111111111111")));
        assert!(!loaded.consent.is_valid_for(Some("222222222222222222")));

        save_consent(&path, &DurableConsent::revoked()).unwrap();
        let loaded = load_consent(&path);
        assert!(!loaded.consent.granted);
        assert_eq!(loaded.consent.valid_pair(None), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn consent_corrupt_and_unsupported_files_fail_closed_with_backup() {
        let dir = temp_dir("consent-corrupt");
        let path = consent_path(&dir.join("config.json"));

        std::fs::write(&path, br#"{"version":1,"gran"#).unwrap();
        let loaded = load_consent(&path);
        assert!(!loaded.consent.granted);
        assert!(
            loaded.recovered_from.is_some(),
            "corrupt consent must be preserved"
        );
        assert!(loaded
            .recovered_from
            .as_ref()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains("consent.corrupt-"));
        assert_eq!(load_consent(&path).consent, DurableConsent::default());

        // Unsupported version: even a well-formed future grant is reset off.
        let future = serde_json::json!({
            "version": CONSENT_VERSION + 1,
            "granted": true,
            "appId": "111111111111111111",
            "policyRevision": 1,
            "grantedAt": 100
        });
        std::fs::write(&path, serde_json::to_vec(&future).unwrap()).unwrap();
        let loaded = load_consent(&path);
        assert!(!loaded.consent.granted);
        assert!(loaded.recovered_from.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn consent_stale_revision_loads_but_never_pairs() {
        let dir = temp_dir("consent-stale");
        let path = consent_path(&dir.join("config.json"));
        let mut stale = DurableConsent::granted_for("111111111111111111", 100);
        stale.policy_revision = signal_core::config::CURRENT_CONSENT_POLICY_REVISION - 1;
        // Stale records are refused at save time when granted...
        assert!(save_consent(&path, &stale).is_err());
        // ...and a hand-written stale file still never resolves to granted.
        std::fs::write(&path, serde_json::to_vec(&stale).unwrap()).unwrap();
        let loaded = load_consent(&path);
        assert_eq!(loaded.consent.valid_pair(Some("111111111111111111")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn consent_write_fault_leaves_previous_record_intact() {
        let dir = temp_dir("consent-write-failure");
        let path = consent_path(&dir.join("config.json"));
        let grant = DurableConsent::granted_for("111111111111111111", 100);
        save_consent(&path, &grant).unwrap();
        let forced = DurableConsent::granted_for("222222222222222222", 200);
        std::fs::create_dir(path.with_extension(format!("tmp-{}", std::process::id()))).unwrap();
        assert!(save_consent(&path, &forced).is_err());
        assert_eq!(load_consent(&path).consent, grant);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
