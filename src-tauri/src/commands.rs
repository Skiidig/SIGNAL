//! Typed frontend commands. Every parameter is validated here or by the core
//! schema before it can reach the runtime or the filesystem.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use signal_core::config::{
    validate_config, ArtworkConfig, BackgroundPreviewPreference, Config, CustomProfile,
    IssueSeverity, PresenceButton, PriorityMove, UniversalApp, MAX_CUSTOM_PROFILES, MAX_PRIORITY,
    MAX_UNIVERSAL_APPS, MIN_PRIORITY,
};
use signal_core::identity::{is_automatic_package_key, is_valid_app_key};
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
                if config.automation.enabled
                    && signal_core::automation::approved_rule(config, &id).is_none()
                {
                    return Err("This profile is unavailable for approved-app preview.".into());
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
    state.edit_config(|config| {
        let builtin = signal_core::model::BUILTIN_PROFILE_IDS.contains(&profile_id.as_str());
        let mut universal_disabled = false;
        if builtin {
            config.override_entry(&profile_id).enabled = Some(enabled);
            if !config.automation.enabled
                && !enabled
                && config.selection.pinned_profile_id.as_deref() == Some(&profile_id)
            {
                config.selection.pinned_profile_id = None;
                if config.selection.mode == SelectionMode::Pinned {
                    config.selection.mode = SelectionMode::Foreground;
                }
            }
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
            universal_disabled = !enabled;
        } else {
            return Err("Unknown application profile.".to_string());
        }
        if !config.automation.enabled
            && universal_disabled
            && config.selection.pinned_profile_id.as_deref() == Some(&profile_id)
        {
            config.selection.pinned_profile_id = None;
            if config.selection.mode == SelectionMode::Pinned {
                config.selection.mode = SelectionMode::Foreground;
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub fn set_profile_priority(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
    priority: i32,
) -> Result<DashboardState, String> {
    if !(MIN_PRIORITY..=MAX_PRIORITY).contains(&priority) {
        return Err(format!(
            "Priority must be between {MIN_PRIORITY} and {MAX_PRIORITY}."
        ));
    }
    state.edit_config(|config| {
        if config.set_profile_priority(&profile_id, priority) {
            Ok(())
        } else {
            Err("Unknown application profile.".to_string())
        }
    })
}

/// One-click Hide for an observed (unconfigured) app in the Running
/// views. Display-only: never touches sharing rules or publication.
#[tauri::command]
pub fn mute_observed_app(
    state: State<'_, Arc<AppState>>,
    key: String,
) -> Result<DashboardState, String> {
    state.edit_config(|config| config.mute_observed_app(&key).map(|_| ()))
}

/// Restores a previously hidden observed app to the Running views.
#[tauri::command]
pub fn unmute_observed_app(
    state: State<'_, Arc<AppState>>,
    key: String,
) -> Result<DashboardState, String> {
    state.edit_config(|config| config.unmute_observed_app(&key).map(|_| ()))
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
        candidate.icon_url = candidate.icon_url.filter(|url| !url.is_empty());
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
pub fn delete_custom_profile(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        let before = config.custom_profiles.len();
        config
            .custom_profiles
            .retain(|profile| profile.id != profile_id);
        if config.custom_profiles.len() == before {
            return Err("Unknown custom profile.".to_string());
        }
        if !config.automation.enabled
            && config.selection.pinned_profile_id.as_deref() == Some(&profile_id)
        {
            config.selection.pinned_profile_id = None;
            if config.selection.mode == SelectionMode::Pinned {
                config.selection.mode = SelectionMode::Foreground;
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub fn set_bridge_enabled(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
    enabled: bool,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        let registry = signal_core::registry::Registry::build(config);
        let profile = registry
            .get(&profile_id)
            .ok_or_else(|| "Unknown application profile.".to_string())?;
        if !profile.bridge_supported {
            return Err("This application has no verified metadata bridge.".to_string());
        }
        config.override_entry(&profile_id).bridge_enabled = enabled;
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

    let mut activity = signal_core::activity::Activity {
        name,
        details,
        state,
        assets,
        ..Default::default()
    };
    activity.redact_text_fields();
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
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewText {
    pub display_name: Option<String>,
    pub details: Option<String>,
    pub state: Option<String>,
    pub large_text: Option<String>,
    pub small_text: Option<String>,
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
pub fn grant_live_consent(state: State<'_, Arc<AppState>>) -> Result<DashboardState, String> {
    state
        .grant_live_consent()
        .map_err(|issues| issue_message(&issues))
}

#[tauri::command]
pub fn revoke_live_consent(state: State<'_, Arc<AppState>>) -> Result<DashboardState, String> {
    state
        .revoke_live_consent()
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
    pub existing_enabled: Option<bool>,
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
        check_universal_edit(config, &key, app.existing_enabled)?;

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
        if !config.automation.enabled && !app.enabled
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

fn check_universal_edit(config: &Config, key: &str, expected: Option<bool>) -> Result<(), String> {
    if is_automatic_package_key(key) && config.universal_app(key).map(|app| app.enabled) != expected
    {
        return Err("Application approval changed. Reload the rule before saving.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn set_approved_app_automation(
    state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        config.automation.enabled = enabled;
        Ok(())
    })
}

#[tauri::command]
pub fn set_automatic_exclusion(
    state: State<'_, Arc<AppState>>,
    key: String,
    excluded: bool,
) -> Result<DashboardState, String> {
    state.edit_config(|config| edit_automatic_exclusion(config, key, excluded))
}

fn edit_automatic_exclusion(
    config: &mut Config,
    key: String,
    excluded: bool,
) -> Result<(), String> {
    if !is_automatic_package_key(&key) || (excluded && config.universal_app(&key).is_none()) {
        return Err("Choose a saved application package.".into());
    }
    if excluded {
        config.automation.excluded_package_keys.insert(key);
    } else {
        config.automation.excluded_package_keys.remove(&key);
    }
    Ok(())
}

#[tauri::command]
pub fn delete_universal_app(
    state: State<'_, Arc<AppState>>,
    key: String,
) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        let profile_id = signal_core::identity::profile_id_for_key(&key);
        let before = config.universal_apps.len();
        config.universal_apps.retain(|app| app.key != key);
        if config.universal_apps.len() == before {
            return Err("Unknown application.".to_string());
        }
        if !config.automation.enabled
            && config.selection.pinned_profile_id.as_deref() == Some(profile_id.as_str())
        {
            config.selection.pinned_profile_id = None;
            if config.selection.mode == SelectionMode::Pinned {
                config.selection.mode = SelectionMode::Foreground;
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub fn complete_onboarding(state: State<'_, Arc<AppState>>) -> Result<DashboardState, String> {
    state.edit_config(|config| {
        config.experience.onboarding_completed = true;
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

#[tauri::command]
pub fn set_background_preview(
    state: State<'_, Arc<AppState>>,
    preference: BackgroundPreviewPreference,
    enabled: bool,
) -> Result<DashboardState, String> {
    state.save_background_preview(preference, enabled)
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

#[tauri::command]
pub fn open_discord_portal() -> Result<(), String> {
    if !signal_core::capabilities::LIVE_PUBLICATION_AUTHORIZED {
        return Err(
            "Live Discord setup is not available in this preview build. No external page was opened."
                .to_string(),
        );
    }
    crate::platform::shell::open_discord_portal()
}

#[tauri::command]
pub fn open_bridge_folder(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    crate::platform::shell::open_path(&state.paths().bridge_dir)
}

#[tauri::command]
pub fn open_log_folder(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    crate::platform::shell::open_path(&state.paths().log_dir)
}

#[tauri::command]
pub fn quit_app(state: State<'_, Arc<AppState>>) {
    state.handle_window(crate::lifecycle::WindowIntent::Quit);
}

fn replace_runtime_config(current: &mut Config, config: Config) -> Result<(), String> {
    if config.automation != current.automation || config.universal_apps != current.universal_apps {
        return Err(
            "Application rules or preview policy changed. Reload settings before saving.".into(),
        );
    }
    if current.background_preview != config.background_preview {
        return Err(
            "Background preview preferences changed. Reload settings before saving.".into(),
        );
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
    fn bulk_settings_cannot_set_or_reinstate_background_intent() {
        let mut current = Config::default();
        let stale = current.clone();
        current.background_preview.startup = true;
        assert!(replace_runtime_config(&mut current, stale).is_err());
        assert!(current.background_preview.startup);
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
        assert!(serde_json::from_value::<BackgroundPreviewPreference>(json!("live")).is_err());
        for name in ["background", "startup", "tray"] {
            let parsed: BackgroundPreviewPreference = serde_json::from_value(json!(name)).unwrap();
            let mut preferences = signal_core::config::BackgroundPreviewPreferences::default();
            preferences.set(parsed, true);
            assert_eq!(serde_json::to_value(preferences).unwrap()[name], true);
        }
    }

    #[test]
    fn settings_cannot_reinstate_stale_approval_or_replace_its_matcher() {
        let mut saved = Config::default();
        saved.automation.enabled = true;
        saved.universal_apps.push(UniversalApp {
            key: "pkg:fixture.editor_fixture123".into(),
            display_name: "Fixture editor".into(),
            exe_names: vec!["fixture.exe".into()],
            package_family: Some("fixture.editor_fixture123".into()),
            enabled: true,
            ..UniversalApp::default()
        });
        let before_revocation = saved.clone();
        saved.universal_apps[0].enabled = false;
        let revoked = saved.clone();
        assert!(replace_runtime_config(&mut saved, before_revocation).is_err());
        assert!(check_universal_edit(&saved, &revoked.universal_apps[0].key, Some(true)).is_err());
        let mut fabricated = revoked.clone();
        fabricated.universal_apps[0].exe_names = vec!["other.exe".into()];
        assert!(replace_runtime_config(&mut saved, fabricated).is_err());
        let mut policy_edit = revoked.clone();
        policy_edit.automation.enabled = false;
        assert!(replace_runtime_config(&mut saved, policy_edit).is_err());
        assert_eq!(saved, revoked);
        let mut unrelated = saved.clone();
        unrelated.discovery.show_running_apps = false;
        replace_runtime_config(&mut saved, unrelated).unwrap();
        assert!(!saved.discovery.show_running_apps);
    }

    #[test]
    fn automatic_exclusion_keeps_a_pin_unavailable_until_explicitly_cleared() {
        let mut config = Config::default();
        config.automation.enabled = true;
        let key = "pkg:fixture.editor_fixture123".to_string();
        let profile_id = signal_core::identity::profile_id_for_key(&key);
        config.universal_apps.push(UniversalApp {
            key: key.clone(),
            display_name: "Fixture editor".into(),
            exe_names: vec!["fixture.exe".into()],
            package_family: Some("fixture.editor_fixture123".into()),
            enabled: true,
            ..UniversalApp::default()
        });
        config.selection.pinned_profile_id = Some(profile_id.clone());
        config.selection.mode = SelectionMode::Pinned;
        edit_automatic_exclusion(&mut config, key.clone(), true).unwrap();
        assert!(signal_core::automation::approved_rule(&config, &profile_id).is_none());
        assert_eq!(config.selection.mode, SelectionMode::Pinned);
        assert_eq!(
            config.selection.pinned_profile_id.as_deref(),
            Some(profile_id.as_str())
        );
        edit_automatic_exclusion(&mut config, key, false).unwrap();
        assert!(signal_core::automation::approved_rule(&config, &profile_id).is_some());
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
    fn preview_sanitizer_uses_the_canonical_redactor_on_every_field() {
        let preview = sanitize_activity_preview(
            Some(r#"C:\Fixture Root\App"#.into()),
            Some("Using C:\\Fixture Root\\App".into()),
            Some(r#"Working in "C:\Fixture Root\SyntheticProject\example.txt""#.into()),
            Some(r#"token=C:\Fixture Root\secret.txt"#.into()),
            Some(r#"C:\Fixture Root\large.txt"#.into()),
            Some(r#"C:\Fixture Root\small.txt"#.into()),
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
        )
        .unwrap();
        assert_eq!(preview.display_name.as_deref(), Some("Browsing the web"));
        assert_eq!(preview.details.as_deref(), Some("Browsing the web"));
        assert_eq!(preview.state, None);
    }

    #[test]
    fn preview_sanitizer_rejects_oversized_drafts() {
        match sanitize_activity_preview(None, None, Some("a".repeat(2049)), None, None, None) {
            Ok(_) => panic!("oversized draft should be rejected"),
            Err(error) => assert!(error.contains("too long")),
        }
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
        let agent: ureq::Agent = config.into();
        let _ = agent;
    }
}
