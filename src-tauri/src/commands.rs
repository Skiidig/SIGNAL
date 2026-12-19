//! Typed frontend commands. Every parameter is validated here or by the core
//! schema before it can reach the runtime or the filesystem.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use signal_core::config::{
    validate_config, ArtworkConfig, AutoShowVisibility, Config, CustomProfile, IssueSeverity,
    PresenceButton, PriorityMove, UniversalApp, MAX_CUSTOM_PROFILES, MAX_UNIVERSAL_APPS,
};
use signal_core::identity::is_valid_app_key;
use signal_core::model::{Category, SelectionMode};
use tauri::State;

use crate::config_store::issue_message;
use crate::logging::LogEntry;
use crate::state::{AppState, DashboardState, EngineMsg};

#[tauri::command]
pub fn get_dashboard_state(state: State<'_, Arc<AppState>>) -> DashboardState {
    state.dashboard()
}

/// Offline local activity recap for the current local date. Contains
/// only app IDs, display labels, dates and active seconds.
#[tauri::command]
pub fn get_activity_recap(
    state: State<'_, Arc<AppState>>,
) -> Result<signal_core::recap::RecapView, String> {
    state.activity_recap_view()
}

/// Clears persisted local recap history (persisted empty) and returns
/// the fresh, empty view for today.
#[tauri::command]
pub fn clear_activity_recap(
    state: State<'_, Arc<AppState>>,
) -> Result<signal_core::recap::RecapView, String> {
    state.clear_activity_recap()
}

#[tauri::command]
pub fn update_config(
    state: State<'_, Arc<AppState>>,
    config: Value,
) -> Result<DashboardState, String> {
    let next = parse_runtime_config(config)?;
    state.edit_config(|current| replace_runtime_config(current, next))
}

fn parse_runtime_config(config: Value) -> Result<Config, String> {
    if !config.is_object()
        || config
            .get("privacy")
            .is_some_and(|value| !value.is_object())
    {
        return Err("Invalid settings format. Reload Settings in SIGNAL and try again.".into());
    }
    // Only the disk loader migrates saved preferences. A running settings
    // transaction must preserve the current publication policy if rejected.
    if config.pointer("/privacy/showAppNames").is_some() {
        return Err("These settings contain the obsolete application-name preference. Reload Settings in SIGNAL, use Pause to withhold activity, then reapply your changes.".into());
    }
    serde_json::from_value(config)
        .map_err(|_| "Invalid settings format. Reload Settings in SIGNAL and try again.".into())
}

#[tauri::command]
pub fn set_selection_mode(
    state: State<'_, Arc<AppState>>,
    mode: SelectionMode,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        if mode == SelectionMode::Pinned && config.selection.pinned_profile_id.is_none() {
            return Err("Choose an application to pin first.".to_string());
        }
        config.selection.mode = mode;
        Ok(())
    })
}

#[tauri::command]
pub fn pin_profile(
    state: State<'_, Arc<AppState>>,
    profile_id: Option<String>,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        match profile_id {
            Some(id) => {
                let registry = signal_core::registry::Registry::build(config);
                let profile = registry
                    .get(&id)
                    .ok_or_else(|| "Unknown application profile.".to_string())?;
                if !profile.enabled {
                    return Err("Enable the application before pinning it.".to_string());
                }
                config.selection.pinned_profile_id = Some(id);
                if config.selection.mode != SelectionMode::Paused {
                    config.selection.mode = SelectionMode::Pinned;
                }
            }
            None => {
                config.selection.pinned_profile_id = None;
                if config.selection.mode == SelectionMode::Pinned {
                    config.selection.mode = SelectionMode::Foreground;
                }
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub fn set_profile_enabled(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
    enabled: bool,
) -> Result<DashboardState, String> {
    state.edit_config(|config| apply_profile_enabled(config, &profile_id, enabled))
}

fn apply_profile_enabled(
    config: &mut Config,
    profile_id: &str,
    enabled: bool,
) -> Result<(), String> {
    let builtin = signal_core::model::BUILTIN_PROFILE_IDS.contains(&profile_id);
    if builtin {
        config.override_entry(profile_id).enabled = Some(enabled);
    } else if let Some(profile) = config
        .custom_profiles
        .iter_mut()
        .find(|profile| profile.id == profile_id)
    {
        profile.enabled = enabled;
    } else if let Some(app) = config
        .universal_apps
        .iter_mut()
        .find(|app| app.profile_id() == profile_id)
    {
        app.enabled = enabled;
    } else {
        return Err("Unknown application profile.".to_string());
    }
    // Toggling a configured app is always an explicit visibility decision:
    // record it so Smart Auto keeps honoring it (mute stays muted, allow
    // beats the browser/sensitive blocklist) across mode switches. Manual
    // mode continues to read only the stored enabled state above.
    config
        .set_auto_show_override(
            profile_id,
            Some(if enabled {
                AutoShowVisibility::Allow
            } else {
                AutoShowVisibility::Mute
            }),
        )
        .map(|_| ())?;
    if !enabled && config.selection.pinned_profile_id.as_deref() == Some(profile_id) {
        config.selection.pinned_profile_id = None;
        if config.selection.mode == SelectionMode::Pinned {
            config.selection.mode = SelectionMode::Foreground;
        }
    }
    Ok(())
}

/// Hides or restores an observed (unconfigured) app in the Running views.
/// Display-only: never touches sharing rules or publication.
#[tauri::command]
pub fn set_observed_app_muted(
    state: State<'_, Arc<AppState>>,
    key: String,
    muted: bool,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        if muted {
            config.mute_observed_app(&key).map(|_| ())
        } else {
            config.unmute_observed_app(&key).map(|_| ())
        }
    })
}

/// Records or clears one explicit Smart Auto decision for an observed
/// running app (by canonical key) or a configured profile (by profile id).
/// `visibility: null` clears the decision and returns the app to automatic
/// behavior. This is the write path for toggling unconfigured apps in
/// Smart Auto, where no stored `enabled` field exists yet.
#[tauri::command]
pub fn set_auto_show_override(
    state: State<'_, Arc<AppState>>,
    key: String,
    visibility: Option<AutoShowVisibility>,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        config
            .set_auto_show_override(&key, visibility)
            .map(|_| ())
    })
}

/// One-step deterministic priority reorder for a configured rule.
/// Persists through the normal validated config pipeline, so the
/// arbiter sees the new order on the same revision.
#[tauri::command]
pub fn move_profile_priority(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
    direction: PriorityMove,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        config
            .move_profile_priority(&profile_id, direction)
            .map(|_| ())
    })
}

#[tauri::command]
pub fn upsert_custom_profile(
    state: State<'_, Arc<AppState>>,
    profile: CustomProfile,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        let mut candidate = profile;
        candidate.id = candidate.id.trim().to_ascii_lowercase();
        candidate.customization.icon_url = candidate.customization.icon_url.take().filter(|url| !url.is_empty());
        if signal_core::model::BUILTIN_PROFILE_IDS.contains(&candidate.id.as_str()) {
            return Err("That identifier is reserved by a built-in profile.".to_string());
        }
        if let Some(existing) = config
            .custom_profiles
            .iter_mut()
            .find(|existing| existing.id == candidate.id)
        {
            *existing = candidate;
        } else {
            if config.custom_profiles.len() >= MAX_CUSTOM_PROFILES {
                return Err(format!(
                    "At most {MAX_CUSTOM_PROFILES} custom profiles are supported."
                ));
            }
            config.custom_profiles.push(candidate);
        }
        let issues = validate_config(config);
        if issues
            .iter()
            .any(|issue| issue.severity == IssueSeverity::Error)
        {
            return Err(issue_message(&issues));
        }
        Ok(())
    })
}

#[tauri::command]
pub fn sanitize_activity_preview(
    display_name: Option<String>,
    activity_label: Option<String>,
    details: Option<String>,
    state: Option<String>,
    large_text: Option<String>,
    small_text: Option<String>,
    // Optional for backwards compatibility: callers that omit `buttons`
    // (Tauri deserializes a missing `Option` argument as `None`) get exactly
    // the previous preview behaviour.
    buttons: Option<Vec<PresenceButton>>,
) -> Result<PreviewText, String> {
    let display_name = display_name.filter(|text| !text.trim().is_empty());
    let activity_label = activity_label.filter(|text| !text.trim().is_empty());
    let details = details.filter(|text| !text.trim().is_empty());
    let state = state.filter(|text| !text.trim().is_empty());
    let large_text = large_text.filter(|text| !text.trim().is_empty());
    let small_text = small_text.filter(|text| !text.trim().is_empty());

    for text in [
        &display_name,
        &activity_label,
        &details,
        &state,
        &large_text,
        &small_text,
    ]
    .into_iter()
    .flatten()
    {
        if text.chars().count() > 2048 {
            return Err("Draft text is too long to preview.".to_string());
        }
    }

    // Mirror build_presence: a display name shorter than two characters falls
    // back to the activity label, and blank details use the same label. Both
    // then pass through the one canonical redactor below.
    let name = display_name
        .filter(|text| text.trim().chars().count() >= 2)
        .or_else(|| activity_label.clone());
    let details = details.or(activity_label);
    let assets = if large_text.is_some() || small_text.is_some() {
        Some(signal_core::activity::ActivityAssets {
            large_image: None,
            large_text,
            small_image: None,
            small_text,
        })
    } else {
        None
    };

    // Keep only buttons whose URL is a strictly valid https URL that the
    // privacy redactor would not alter (no embedded path or credential-shaped
    // sub-segment). Unsafe buttons are dropped from the preview rather than
    // failing the whole draft preview; labels are redacted and truncated by
    // `redact_text_fields()` below. Discord allows at most two buttons.
    let activity_buttons: Vec<signal_core::activity::ActivityButton> = buttons
        .unwrap_or_default()
        .into_iter()
        .filter(|button| {
            signal_core::icon::is_valid_https_url(
                &button.url,
                signal_core::activity::MAX_BUTTON_URL_CHARS,
            ) && signal_core::privacy::redact_sensitive(&button.url) == button.url
        })
        .take(2)
        .map(|button| signal_core::activity::ActivityButton {
            label: button.label,
            url: button.url,
        })
        .collect();
    let activity_buttons = (!activity_buttons.is_empty()).then_some(activity_buttons);

    let mut activity = signal_core::activity::Activity {
        name,
        details,
        state,
        assets,
        buttons: activity_buttons,
        ..Default::default()
    };
    activity.redact_text_fields();
    let preview_buttons = activity
        .buttons
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter(|button| !button.label.trim().is_empty())
        .map(|button| PresenceButton {
            label: button.label,
            url: button.url,
        })
        .collect();
    Ok(PreviewText {
        display_name: activity.name,
        details: activity.details,
        state: activity.state,
        large_text: activity
            .assets
            .as_ref()
            .and_then(|assets| assets.large_text.clone()),
        small_text: activity
            .assets
            .as_ref()
            .and_then(|assets| assets.small_text.clone()),
        buttons: preview_buttons,
    })
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewText {
    pub display_name: Option<String>,
    pub details: Option<String>,
    pub state: Option<String>,
    pub large_text: Option<String>,
    pub small_text: Option<String>,
    /// Redacted preview buttons. Omitted from the serialized payload when
    /// empty so existing callers that never send buttons see no change.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<PresenceButton>,
}

#[tauri::command]
pub fn activate_live_publication(
    state: State<'_, Arc<AppState>>,
) -> Result<DashboardState, String> {
    state
        .enable_live_session()
        .map_err(|issues| issue_message(&issues))
}

#[tauri::command]
pub fn set_live_consent(
    state: State<'_, Arc<AppState>>,
    granted: bool,
) -> Result<DashboardState, String> {
    if granted {
        state.grant_live_consent()
    } else {
        state.revoke_live_consent()
    }
    .map_err(|issues| issue_message(&issues))
}

#[tauri::command]
pub fn pause_broadcasting(state: State<'_, Arc<AppState>>) -> Result<DashboardState, String> {
    state
        .pause_broadcasting()
        .map_err(|issues| issue_message(&issues))
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UniversalAppDraft {
    pub key: String,
    pub display_name: String,
    pub category: Category,
    pub activity_label: String,
    pub priority: i32,
    pub details: Option<String>,
    pub state: Option<String>,
    pub show_session_timer: bool,
    #[serde(default)]
    pub artwork: ArtworkConfig,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub buttons: Vec<PresenceButton>,
    pub enabled: bool,
    pub discord_app_id: Option<String>,
}

#[tauri::command]
pub fn upsert_universal_app(
    state: State<'_, Arc<AppState>>,
    app: UniversalAppDraft,
) -> Result<DashboardState, String> {
    let key = app.key.trim().to_ascii_lowercase();
    if !is_valid_app_key(&key) {
        return Err("That application identity is not valid.".to_string());
    }
    state.edit_config(|config| {
        let existing = config
            .universal_apps
            .iter()
            .position(|existing| existing.key == key);
        let observation = state.observation(&key);
        let now = crate::logging::now_ms();

        let mut rule = if let Some(index) = existing {
            config.universal_apps[index].clone()
        } else {
            if config.universal_apps.len() >= MAX_UNIVERSAL_APPS {
                return Err(format!(
                    "At most {MAX_UNIVERSAL_APPS} applications can be configured."
                ));
            }
            let Some(observation) = observation else {
                return Err(
                    "Open the application or scan Installed applications before adding it.".to_string(),
                );
            };
            let exe_name = observation.exe_name.trim().to_ascii_lowercase();
            if exe_name.is_empty() || !exe_name.ends_with(".exe") {
                return Err("SIGNAL could not verify an executable for that application.".to_string());
            }
            let install_hint =
                if observation.company.trim().is_empty() && observation.package_family.is_none() {
                    std::path::Path::new(&observation.exe_path)
                        .parent()
                        .map(|parent| parent.to_string_lossy().to_ascii_lowercase())
                        .filter(|parent| !parent.is_empty() && parent.chars().count() <= 260)
                } else {
                    None
                };
            if install_hint.is_none()
                && observation.company.trim().is_empty()
                && observation.package_family.is_none()
            {
                return Err(
                    "SIGNAL could not verify a stable location for this application. Open it or choose an installed entry with publisher metadata before adding it."
                        .to_string(),
                );
            }
            UniversalApp {
                key: key.clone(),
                display_name: observation.display_name.clone(),
                exe_names: vec![exe_name],
                package_family: observation.package_family.clone(),
                company: (!observation.company.trim().is_empty()).then(|| observation.company.clone()),
                install_dir_hint: install_hint,
                added_at_ms: now,
                ..Default::default()
            }
        };

        rule.display_name = app.display_name;
        rule.category = app.category;
        rule.activity_label = app.activity_label;
        rule.priority = app.priority;
        rule.details = app.details;
        rule.state = app.state;
        rule.show_session_timer = app.show_session_timer;
        rule.artwork = app.artwork;
        rule.icon_url = app.icon_url.filter(|url| !url.is_empty());
        rule.buttons = app.buttons;
        rule.enabled = app.enabled;
        rule.discord_app_id = app.discord_app_id;
        if rule.added_at_ms <= 0 {
            rule.added_at_ms = now;
        }

        if let Some(index) = existing {
            config.universal_apps[index] = rule;
        } else {
            config.universal_apps.push(rule);
        }
        if !app.enabled
            && config.selection.pinned_profile_id.as_deref()
                == Some(signal_core::identity::profile_id_for_key(&key).as_str())
        {
            config.selection.pinned_profile_id = None;
            if config.selection.mode == SelectionMode::Pinned {
                config.selection.mode = SelectionMode::Foreground;
            }
        }
        let issues = validate_config(config);
        if issues
            .iter()
            .any(|issue| issue.severity == IssueSeverity::Error)
        {
            return Err(issue_message(&issues));
        }
        Ok(())
    })
}

/// Deletes one configured custom or universal profile by its stable profile
/// id. Built-in profiles cannot be deleted; they can only be disabled or
/// reset to defaults.
#[tauri::command]
pub fn delete_profile(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        let removed_custom = if let Some(index) = config
            .custom_profiles
            .iter()
            .position(|profile| profile.id == profile_id)
        {
            config.custom_profiles.remove(index);
            true
        } else {
            false
        };
        let mut removed_key: Option<String> = None;
        let removed_universal = if removed_custom {
            false
        } else if let Some(index) = config
            .universal_apps
            .iter()
            .position(|app| app.profile_id() == profile_id)
        {
            removed_key = Some(config.universal_apps[index].key.clone());
            config.universal_apps.remove(index);
            true
        } else {
            false
        };
        if !removed_custom && !removed_universal {
            return Err("Unknown application profile.".to_string());
        }
        if config.selection.pinned_profile_id.as_deref() == Some(profile_id.as_str()) {
            config.selection.pinned_profile_id = None;
            if config.selection.mode == SelectionMode::Pinned {
                config.selection.mode = SelectionMode::Foreground;
            }
        }
        // Deleting a rule also drops its explicit Smart Auto decisions.
        config.auto_show_overrides.remove(profile_id.as_str());
        if let Some(key) = removed_key {
            config.auto_show_overrides.remove(&key);
        }
        Ok(())
    })
}

#[tauri::command]
pub async fn list_installed_apps(
    state: State<'_, Arc<AppState>>,
    force: Option<bool>,
) -> Result<crate::state::InstalledCatalogView, String> {
    let state = state.inner().clone();
    let force = force.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || state.installed_apps(force))
        .await
        .map_err(|_| "The installed application scan did not complete.".to_string())
}

#[tauri::command]
pub async fn get_app_icon(
    state: State<'_, Arc<AppState>>,
    key: String,
) -> Result<crate::state::AppIcon, String> {
    if key.is_empty() || key.chars().count() > signal_core::identity::MAX_APP_KEY_CHARS {
        return Err("Invalid application identity.".to_string());
    }
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.icon_for_key(&key))
        .await
        .map_err(|_| "The icon request did not complete.".to_string())
}

#[tauri::command]
pub fn resume_broadcasting(state: State<'_, Arc<AppState>>) -> Result<DashboardState, String> {
    state
        .resume_broadcasting()
        .map_err(|issues| issue_message(&issues))
}

#[tauri::command]
pub fn clear_activity(state: State<'_, Arc<AppState>>) -> Result<DashboardState, String> {
    state
        .clear_and_pause()
        .map_err(|issues| issue_message(&issues))
}

#[tauri::command]
pub fn reconnect_discord(state: State<'_, Arc<AppState>>) {
    state.send_engine(EngineMsg::Reconnect);
}

#[tauri::command]
pub fn set_startup_enabled(
    state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> Result<DashboardState, String> {
    state.set_startup_enabled(enabled)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogsPayload {
    pub entries: Vec<LogEntry>,
    pub file_display: String,
    pub log_level: signal_core::config::LogLevel,
}

/// Passive, read-only GitHub Releases update check.
/// Skips network requests when disabled (unless `force == true`) or when a
/// cached result is less than 6 hours old. Never downloads or runs binaries.
#[tauri::command]
pub async fn check_for_updates(
    state: State<'_, Arc<AppState>>,
    force: bool,
) -> Result<signal_core::update::UpdateCheckResult, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    if !force && !state.check_for_updates_enabled() {
        return Ok(signal_core::update::UpdateCheckResult::unavailable(
            current_version,
            None,
        ));
    }
    let now = crate::logging::now_ms();
    if !force {
        if let Some(cached) = state.cached_update_check(now) {
            return Ok(cached);
        }
    }

    let state_arc = Arc::clone(&*state);
    let version_for_req = current_version.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        fetch_latest_release(&version_for_req, crate::logging::now_ms())
    })
    .await
    .unwrap_or_else(|_| {
        signal_core::update::UpdateCheckResult::unavailable(
            current_version,
            Some(crate::logging::now_ms()),
        )
    });

    state_arc.store_update_check(result.clone());
    Ok(result)
}

/// Builds the `ureq` config for the passive update check.
///
/// The crate is compiled with `default-features = false` and only the
/// `native-tls` feature, but ureq's default TLS provider is Rustls —
/// requesting an `https://` URL with the default config panics because the
/// `rustls` feature is not enabled. Pin the provider to `NativeTls` and use
/// the platform verifier (the OS root store native-tls loads by default)
/// explicitly so the agent can only ever use the compiled-in provider.
fn update_checker_config() -> ureq::config::Config {
    ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(std::time::Duration::from_secs(5)))
        .https_only(true)
        .max_redirects(3)
        .build()
}

fn fetch_latest_release(
    current_version: &str,
    checked_at_ms: i64,
) -> signal_core::update::UpdateCheckResult {
    let agent: ureq::Agent = update_checker_config().into();
    let user_agent = format!("SIGNAL/{current_version}");
    let response = agent
        .get(signal_core::update::GITHUB_LATEST_RELEASE_API_URL)
        .header("User-Agent", &user_agent)
        .header("Accept", "application/vnd.github+json")
        .call();

    let mut response = match response {
        Ok(resp) => resp,
        Err(_) => {
            return signal_core::update::UpdateCheckResult::unavailable(
                current_version,
                Some(checked_at_ms),
            )
        }
    };

    let body = match response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
    {
        Ok(text) => text,
        Err(_) => {
            return signal_core::update::UpdateCheckResult::unavailable(
                current_version,
                Some(checked_at_ms),
            )
        }
    };

    signal_core::update::evaluate_release_json(current_version, &body, checked_at_ms)
}

#[tauri::command]
pub fn get_logs(state: State<'_, Arc<AppState>>, limit: Option<usize>) -> LogsPayload {
    let limit = limit.unwrap_or(200).clamp(1, 1000);
    LogsPayload {
        entries: state.recent_logs(limit),
        file_display: state
            .paths()
            .log_dir
            .join("signal.log")
            .display()
            .to_string(),
        log_level: state.config().diagnostics.log_level,
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpenTarget {
    Portal,
    Bridge,
    Logs,
}

#[tauri::command]
pub fn open_release(url: String) -> Result<(), String> {
    crate::platform::shell::open_release(&url)
}

#[tauri::command]
pub fn open_target(state: State<'_, Arc<AppState>>, target: OpenTarget) -> Result<(), String> {
    match target {
        OpenTarget::Portal => {
            if !signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED {
                return Err(
                    "Live Discord setup is not available in this preview build. No external page was opened."
                        .to_string(),
                );
            }
            crate::platform::shell::open_discord_portal()
        }
        OpenTarget::Bridge => crate::platform::shell::open_path(&state.paths().bridge_dir),
        OpenTarget::Logs => crate::platform::shell::open_path(&state.paths().log_dir),
    }
}

#[tauri::command]
pub fn quit_app(state: State<'_, Arc<AppState>>) {
    state.handle_window(crate::lifecycle::WindowIntent::Quit);
}

fn replace_runtime_config(current: &mut Config, config: Config) -> Result<(), String> {
    if config.universal_apps != current.universal_apps {
        return Err("Application rules changed. Reload settings before saving.".into());
    }
    let issues = validate_config(&config);
    if issues
        .iter()
        .any(|issue| issue.severity == IssueSeverity::Error)
    {
        return Err(issue_message(&issues));
    }
    // The bulk settings path must not *change* the startup preference —
    // only the dedicated toggle may, after its storage-mode gate. An
    // unchanged value (already enabled via the toggle) must not poison
    // unrelated settings saves.
    if config.startup.enabled != current.startup.enabled {
        return Err(
            "Startup registration can only be changed with the Start SIGNAL with Windows toggle."
                .into(),
        );
    }
    *current = config;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn muted_keys_and_priority_moves_persist_through_the_config_store() {
        let dir = std::env::temp_dir().join(format!(
            "signal-commands-mute-move-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let mut current = Config::default();
        current.custom_profiles.push(CustomProfile {
            id: "fixture-editor".to_string(),
            display_name: "Fixture Editor".to_string(),
            process_names: vec!["fixture.exe".to_string()],
            enabled: true,
            priority: 95,
            ..CustomProfile::default()
        });

        // Bulk saves reject a non-canonical muted key...
        let mut invalid = current.clone();
        invalid.muted_apps = vec![r"exe:C:\apps\terminal.exe".to_string()];
        assert!(replace_runtime_config(&mut current.clone(), invalid).is_err());

        // ...while the dedicated mute helper normalizes and dedupes.
        let mut next = current.clone();
        next.mute_observed_app("EXE:Terminal.EXE").unwrap();
        next.mute_observed_app("exe:terminal.exe").unwrap();
        next.move_profile_priority("fixture-editor", PriorityMove::Up)
            .unwrap();
        assert!(replace_runtime_config(&mut current, next.clone()).is_ok());
        crate::config_store::save(&path, &next).unwrap();
        let loaded = crate::config_store::load(&path).config;
        assert_eq!(loaded.muted_apps, vec!["exe:terminal.exe".to_string()]);
        assert!(loaded.is_muted_app("exe:terminal.exe"));
        let registry = signal_core::registry::Registry::build(&loaded);
        let ordered = loaded.ordered_profile_ids();
        let pos = ordered
            .iter()
            .position(|id| id == "fixture-editor")
            .unwrap();
        assert!(pos > 0);
        if pos + 1 < ordered.len() {
            assert!(
                registry.get("fixture-editor").unwrap().priority
                    > registry.get(&ordered[pos + 1]).unwrap().priority
            );
        }
        assert!(
            loaded
                .custom_profiles
                .iter()
                .find(|p| p.id == "fixture-editor")
                .unwrap()
                .priority
                > 95
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bulk_settings_cannot_change_startup_registration() {
        let mut current = Config::default();
        let mut attempted_registration = current.clone();
        attempted_registration.startup.enabled = true;
        assert_eq!(
            replace_runtime_config(&mut current, attempted_registration).unwrap_err(),
            "Startup registration can only be changed with the Start SIGNAL with Windows toggle."
        );
        // An unchanged already-enabled preference must not poison bulk saves.
        current.startup.enabled = true;
        let mut unchanged = current.clone();
        unchanged.selection.switch_debounce_ms = 2000;
        assert!(replace_runtime_config(&mut current, unchanged).is_ok());
        current.startup.enabled = false;
        assert!(!current.startup.enabled);
        // Legacy background preview / detectAmwin keys are ignored by serde.
        let legacy = json!({
            "backgroundPreview": {"version": 1, "background": true, "startup": true, "tray": true},
            "compatibility": {"detectAmwin": true, "autoPauseWithAmwin": false}
        });
        let parsed: Config = serde_json::from_value(legacy).unwrap();
        assert_eq!(parsed, Config::default());
    }

    #[test]
    fn settings_cannot_replace_saved_universal_rules() {
        let mut saved = Config::default();
        saved.universal_apps.push(UniversalApp {
            key: "pkg:fixture.editor_fixture123".into(),
            display_name: "Fixture editor".into(),
            exe_names: vec!["fixture.exe".into()],
            package_family: Some("fixture.editor_fixture123".into()),
            enabled: true,
            ..UniversalApp::default()
        });
        let original = saved.clone();
        let mut disabled = saved.clone();
        disabled.universal_apps[0].enabled = false;
        assert!(replace_runtime_config(&mut saved, disabled).is_err());
        let mut fabricated = saved.clone();
        fabricated.universal_apps[0].exe_names = vec!["other.exe".into()];
        assert!(replace_runtime_config(&mut saved, fabricated).is_err());
        assert_eq!(saved, original);
        let mut unrelated = saved.clone();
        unrelated.discovery.show_running_apps = false;
        replace_runtime_config(&mut saved, unrelated).unwrap();
        assert!(!saved.discovery.show_running_apps);
    }

    #[test]
    fn runtime_settings_reject_retired_preference_with_other_changes() {
        for legacy in [json!(false), json!(true), Value::Null, json!("false")] {
            let config = json!({
                "privacy": { "showAppNames": legacy },
                "discord": { "appId": "222222222222222222" },
                "selection": { "mode": "priority" }
            });
            let error = parse_runtime_config(config).unwrap_err();
            assert!(error.contains("obsolete application-name preference"));
            assert!(error.contains("Reload Settings"));
        }
    }

    #[test]
    fn disabling_a_custom_profile_clears_its_pin() {
        let mut config = Config::default();
        config.custom_profiles.push(CustomProfile {
            id: "custom-pinned".into(),
            display_name: "Custom Pinned".into(),
            process_names: vec!["custom-pinned.exe".into()],
            enabled: true,
            ..CustomProfile::default()
        });
        config.selection.pinned_profile_id = Some("custom-pinned".into());
        config.selection.mode = SelectionMode::Pinned;

        apply_profile_enabled(&mut config, "custom-pinned", false).unwrap();
        assert!(!config.custom_profiles[0].enabled);
        assert_eq!(config.selection.pinned_profile_id, None);
        assert_eq!(config.selection.mode, SelectionMode::Foreground);
        assert!(apply_profile_enabled(&mut config, "missing", false).is_err());
    }

    #[test]
    fn disabling_a_universal_profile_clears_its_pin() {
        let mut config = Config::default();
        let app = UniversalApp {
            key: "pkg:fixture.editor_fixture123".into(),
            display_name: "Fixture editor".into(),
            exe_names: vec!["fixture.exe".into()],
            package_family: Some("fixture.editor_fixture123".into()),
            enabled: true,
            ..UniversalApp::default()
        };
        let profile_id = app.profile_id();
        config.universal_apps.push(app);
        config.selection.pinned_profile_id = Some(profile_id.clone());
        config.selection.mode = SelectionMode::Pinned;

        apply_profile_enabled(&mut config, &profile_id, false).unwrap();
        assert!(!config.universal_apps[0].enabled);
        assert_eq!(config.selection.pinned_profile_id, None);
        assert_eq!(config.selection.mode, SelectionMode::Foreground);
    }

    #[test]
    fn preview_sanitizer_uses_the_canonical_redactor_on_every_field() {
        let preview = sanitize_activity_preview(
            Some(r#"C:\Fixture Root\App"#.into()),
            Some("Using C:\\Fixture Root\\App".into()),
            Some(r#"Working in "C:\Fixture Root\SyntheticProject\example.txt""#.into()),
            Some(r#"token=C:\Fixture Root\secret.txt"#.into()),
            Some(r#"C:\Fixture Root\large.txt"#.into()),
            Some(r#"C:\Fixture Root\small.txt"#.into()),
            None,
        )
        .unwrap();
        for value in [
            preview.display_name.as_deref(),
            preview.details.as_deref(),
            preview.state.as_deref(),
            preview.large_text.as_deref(),
            preview.small_text.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            assert!(!value.contains("Fixture Root"), "raw path leaked: {value}");
            assert!(
                value.contains("[path hidden]"),
                "redaction marker missing: {value}"
            );
        }
        assert!(preview
            .state
            .as_deref()
            .is_some_and(|value| value.contains("[path hidden]")));
    }

    #[test]
    fn preview_sanitizer_falls_back_to_the_activity_label() {
        let preview = sanitize_activity_preview(
            None,
            Some("Browsing the web".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(preview.display_name.as_deref(), Some("Browsing the web"));
        assert_eq!(preview.details.as_deref(), Some("Browsing the web"));
        assert_eq!(preview.state, None);
    }

    #[test]
    fn preview_sanitizer_rejects_oversized_drafts() {
        match sanitize_activity_preview(None, None, Some("a".repeat(2049)), None, None, None, None)
        {
            Ok(_) => panic!("oversized draft should be rejected"),
            Err(error) => assert!(error.contains("too long")),
        }
    }

    #[test]
    fn preview_sanitizer_redacts_button_labels_and_drops_unsafe_button_urls() {
        let secret = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        // Omitting buttons keeps the previous shape: empty, and omitted from JSON.
        let omitted =
            sanitize_activity_preview(None, None, None, None, None, None, None).unwrap();
        assert!(omitted.buttons.is_empty());
        let omitted_json = serde_json::to_value(&omitted).unwrap();
        assert!(omitted_json.get("buttons").is_none());
        let parsed: PreviewText =
            serde_json::from_value(json!({ "displayName": "OpenCode" })).unwrap();
        assert!(parsed.buttons.is_empty());

        let preview = sanitize_activity_preview(
            None,
            None,
            None,
            None,
            None,
            None,
            Some(vec![
                PresenceButton {
                    label: r"Open C:\Fixture Root\secret.txt".into(),
                    url: "https://example.com/open".into(),
                },
                PresenceButton {
                    label: "Token link".into(),
                    url: format!("https://example.com/open?token={secret}"),
                },
            ]),
        )
        .unwrap();
        // Unsafe (token-bearing) button is dropped; the safe button's label is
        // redacted by the canonical redactor.
        assert_eq!(preview.buttons.len(), 1);
        assert!(!preview.buttons[0].label.contains("Fixture Root"));
        assert!(preview.buttons[0].label.contains("[path hidden]"));
        assert_eq!(preview.buttons[0].url, "https://example.com/open");
        let json = serde_json::to_value(&preview).unwrap();
        assert_eq!(json["buttons"].as_array().unwrap().len(), 1);
        assert_eq!(json["buttons"][0]["url"], "https://example.com/open");
        assert!(
            !json["buttons"][0]["label"]
                .as_str()
                .unwrap()
                .contains("Fixture Root")
        );

        // Non-https, local-path, and private-IP button URLs are all dropped.
        let all_unsafe = sanitize_activity_preview(
            None,
            None,
            None,
            None,
            None,
            None,
            Some(vec![
                PresenceButton {
                    label: "Insecure".into(),
                    url: "http://example.com/open".into(),
                },
                PresenceButton {
                    label: "Local".into(),
                    url: "https://192.168.1.10/open".into(),
                },
                PresenceButton {
                    label: "File".into(),
                    url: "file:///C:/secret.txt".into(),
                },
            ]),
        )
        .unwrap();
        assert!(all_unsafe.buttons.is_empty());
    }

    #[test]
    fn runtime_settings_round_trip_all_rich_context_privacy_flags() {
        // Mixed values prove each of the four fields is preserved
        // independently (not collapsed to one master value).
        let parsed = parse_runtime_config(json!({
            "privacy": {
                "richContextEnabled": true,
                "showProjectName": true,
                "showFileName": false,
                "showActivityDetail": true
            }
        }))
        .unwrap();
        assert!(parsed.privacy.rich_context_enabled);
        assert!(parsed.privacy.show_project_name);
        assert!(!parsed.privacy.show_file_name);
        assert!(parsed.privacy.show_activity_detail);

        // Serializing emits the same camelCase wire names with the same values.
        let wire = serde_json::to_value(&parsed).unwrap();
        assert_eq!(wire["privacy"]["richContextEnabled"], json!(true));
        assert_eq!(wire["privacy"]["showProjectName"], json!(true));
        assert_eq!(wire["privacy"]["showFileName"], json!(false));
        assert_eq!(wire["privacy"]["showActivityDetail"], json!(true));

        // replace_runtime_config preserves them on the live config.
        let mut current = Config::default();
        replace_runtime_config(&mut current, parsed).unwrap();
        assert!(current.privacy.rich_context_enabled);
        assert!(current.privacy.show_project_name);
        assert!(!current.privacy.show_file_name);
        assert!(current.privacy.show_activity_detail);

        // The opposite mix round-trips just as faithfully.
        let parsed = parse_runtime_config(json!({
            "privacy": {
                "richContextEnabled": false,
                "showProjectName": false,
                "showFileName": true,
                "showActivityDetail": false
            }
        }))
        .unwrap();
        let mut current = Config::default();
        replace_runtime_config(&mut current, parsed).unwrap();
        assert!(!current.privacy.rich_context_enabled);
        assert!(!current.privacy.show_project_name);
        assert!(current.privacy.show_file_name);
        assert!(!current.privacy.show_activity_detail);
    }

    #[test]
    fn runtime_settings_default_missing_rich_context_keys_to_false_and_still_reject_retired_key() {
        // Legacy payloads without the rich-context keys default every
        // new flag to false (never opt the owner in implicitly).
        for payload in [
            json!({ "privacy": { "showReasoning": true } }),
            json!({ "privacy": {} }),
            json!({}),
        ] {
            let parsed = parse_runtime_config(payload).unwrap();
            assert!(!parsed.privacy.rich_context_enabled);
            assert!(!parsed.privacy.show_project_name);
            assert!(!parsed.privacy.show_file_name);
            assert!(!parsed.privacy.show_activity_detail);
        }

        // The retired showAppNames preference is still rejected, even
        // alongside otherwise-valid rich-context keys.
        let rejected = parse_runtime_config(json!({
            "privacy": {
                "showAppNames": true,
                "richContextEnabled": true,
                "showProjectName": true
            }
        }))
        .unwrap_err();
        assert!(rejected.contains("obsolete application-name preference"));
    }

    #[test]
    fn runtime_settings_accept_modern_objects_and_reject_positional_privacy() {
        let modern = json!({
            "privacy": { "showReasoning": true },
            "discord": { "appId": "222222222222222222" },
            "selection": { "mode": "priority" }
        });
        let config = parse_runtime_config(modern).unwrap();
        assert!(config.privacy.show_reasoning);
        assert_eq!(config.discord.app_id.as_deref(), Some("222222222222222222"));
        assert_eq!(config.selection.mode, SelectionMode::Priority);
        assert!(parse_runtime_config(json!({ "privacy": [false, true] })).is_err());
    }

    #[test]
    fn update_checker_agent_uses_native_tls_provider() {
        // Offline: building the config/agent must not panic, and the TLS
        // provider must be the compiled-in `native-tls` backend rather than
        // ureq's Rustls default (which panics on https:// without the
        // `rustls` feature).
        let config = update_checker_config();
        assert_eq!(
            config.tls_config().provider(),
            ureq::tls::TlsProvider::NativeTls
        );
        assert!(matches!(
            config.tls_config().root_certs(),
            ureq::tls::RootCerts::PlatformVerifier
        ));
        assert!(!config.tls_config().disable_verification());
        assert_eq!(
            config.timeouts().global,
            Some(std::time::Duration::from_secs(5))
        );
        assert!(config.https_only());
        assert_eq!(config.max_redirects(), 3);
        let agent: ureq::Agent = config.into();
        let _ = agent;
    }
}
