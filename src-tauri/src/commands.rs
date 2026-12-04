//! Typed frontend commands. Every parameter is validated here or by the core
//! schema before it can reach the runtime or the filesystem.

use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use signal_core::config::{
    validate_config, Config, ConfigIssue, CustomProfile, IssueSeverity, MAX_CUSTOM_PROFILES,
    MAX_PRIORITY, MIN_PRIORITY,
};
use signal_core::model::SelectionMode;
use tauri::State;

use crate::logging::LogEntry;
use crate::state::{AppState, DashboardState, EngineMsg};

#[tauri::command]
pub fn get_dashboard_state(state: State<'_, Arc<AppState>>) -> DashboardState {
    state.dashboard()
}

#[tauri::command]
pub fn update_config(
    state: State<'_, Arc<AppState>>,
    config: Value,
) -> Result<DashboardState, String> {
    apply_config_with_startup(state.inner(), parse_runtime_config(config)?)?;
    Ok(state.dashboard())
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
    let mut config = state.config();
    if mode == SelectionMode::Pinned && config.selection.pinned_profile_id.is_none() {
        return Err("Choose an application to pin first.".to_string());
    }
    config.selection.mode = mode;
    state
        .save_config(config)
        .map_err(|issues| issue_message(&issues))?;
    Ok(state.dashboard())
}

#[tauri::command]
pub fn pin_profile(
    state: State<'_, Arc<AppState>>,
    profile_id: Option<String>,
) -> Result<DashboardState, String> {
    let paused = state.is_paused();
    let mut config = state.config();
    match profile_id {
        Some(id) => {
            let registry = signal_core::registry::Registry::build(&config);
            let profile = registry
                .get(&id)
                .ok_or_else(|| "Unknown application profile.".to_string())?;
            if !profile.enabled {
                return Err("Enable the application before pinning it.".to_string());
            }
            config.selection.pinned_profile_id = Some(id);
            if !paused {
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
    state
        .save_config(config)
        .map_err(|issues| issue_message(&issues))?;
    Ok(state.dashboard())
}

#[tauri::command]
pub fn set_profile_enabled(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
    enabled: bool,
) -> Result<DashboardState, String> {
    let mut config = state.config();
    let builtin = signal_core::model::BUILTIN_PROFILE_IDS.contains(&profile_id.as_str());
    if builtin {
        config.override_entry(&profile_id).enabled = Some(enabled);
        if !enabled && config.selection.pinned_profile_id.as_deref() == Some(&profile_id) {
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
    } else {
        return Err("Unknown application profile.".to_string());
    }
    state
        .save_config(config)
        .map_err(|issues| issue_message(&issues))?;
    Ok(state.dashboard())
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
    let mut config = state.config();
    if signal_core::model::BUILTIN_PROFILE_IDS.contains(&profile_id.as_str()) {
        config.override_entry(&profile_id).priority = Some(priority);
    } else if let Some(profile) = config
        .custom_profiles
        .iter_mut()
        .find(|profile| profile.id == profile_id)
    {
        profile.priority = priority;
    } else {
        return Err("Unknown application profile.".to_string());
    }
    state
        .save_config(config)
        .map_err(|issues| issue_message(&issues))?;
    Ok(state.dashboard())
}

#[tauri::command]
pub fn upsert_custom_profile(
    state: State<'_, Arc<AppState>>,
    profile: CustomProfile,
) -> Result<DashboardState, String> {
    let mut config = state.config();
    let mut candidate = profile;
    candidate.id = candidate.id.trim().to_ascii_lowercase();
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
    let issues = validate_config(&config);
    if issues
        .iter()
        .any(|issue| issue.severity == IssueSeverity::Error)
    {
        return Err(issue_message(&issues));
    }
    state
        .save_config(config)
        .map_err(|issues| issue_message(&issues))?;
    Ok(state.dashboard())
}

#[tauri::command]
pub fn delete_custom_profile(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
) -> Result<DashboardState, String> {
    let mut config = state.config();
    let before = config.custom_profiles.len();
    config
        .custom_profiles
        .retain(|profile| profile.id != profile_id);
    if config.custom_profiles.len() == before {
        return Err("Unknown custom profile.".to_string());
    }
    if config.selection.pinned_profile_id.as_deref() == Some(&profile_id) {
        config.selection.pinned_profile_id = None;
        if config.selection.mode == SelectionMode::Pinned {
            config.selection.mode = SelectionMode::Foreground;
        }
    }
    state
        .save_config(config)
        .map_err(|issues| issue_message(&issues))?;
    Ok(state.dashboard())
}

#[tauri::command]
pub fn set_bridge_enabled(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
    enabled: bool,
) -> Result<DashboardState, String> {
    let config = state.config();
    let registry = signal_core::registry::Registry::build(&config);
    let profile = registry
        .get(&profile_id)
        .ok_or_else(|| "Unknown application profile.".to_string())?;
    if !profile.bridge_supported {
        return Err("This application has no verified metadata bridge.".to_string());
    }
    let mut config = config;
    config.override_entry(&profile_id).bridge_enabled = enabled;
    state
        .save_config(config)
        .map_err(|issues| issue_message(&issues))?;
    Ok(state.dashboard())
}

#[tauri::command]
pub fn pause_broadcasting(state: State<'_, Arc<AppState>>) -> Result<DashboardState, String> {
    state
        .pause_broadcasting()
        .map_err(|issues| issue_message(&issues))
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
    let mut config = state.config();
    config.startup.enabled = enabled;
    apply_config_with_startup(state.inner(), config)?;
    Ok(state.dashboard())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogsPayload {
    pub entries: Vec<LogEntry>,
    pub file_display: String,
    pub log_level: signal_core::config::LogLevel,
}

#[tauri::command]
pub fn get_logs(state: State<'_, Arc<AppState>>, limit: Option<usize>) -> LogsPayload {
    let limit = limit.unwrap_or(200).clamp(1, 1000);
    LogsPayload {
        entries: state.recent_logs(limit),
        file_display: "%LOCALAPPDATA%\\SIGNAL\\logs\\signal.log".to_string(),
        log_level: state.config().diagnostics.log_level,
    }
}

#[tauri::command]
pub fn open_discord_portal() -> Result<(), String> {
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
pub fn show_window(state: State<'_, Arc<AppState>>) {
    state.show_window();
}

#[tauri::command]
pub fn quit_app(state: State<'_, Arc<AppState>>) {
    state.quit();
}

fn apply_config_with_startup(state: &AppState, config: Config) -> Result<(), String> {
    let issues = validate_config(&config);
    if issues
        .iter()
        .any(|issue| issue.severity == IssueSeverity::Error)
    {
        return Err(issue_message(&issues));
    }
    let previous = state.config();
    let startup_changed = config.startup.enabled != previous.startup.enabled;
    if startup_changed {
        crate::platform::startup::apply(config.startup.enabled)?;
    }
    match state.save_config(config) {
        Ok(saved) => {
            state.update_dashboard(|dashboard| {
                dashboard.environment.startup_registered = saved.startup.enabled;
            });
            state.emit_state();
            Ok(())
        }
        Err(issues) => {
            if startup_changed {
                let _ = crate::platform::startup::apply(previous.startup.enabled);
            }
            Err(issue_message(&issues))
        }
    }
}

fn issue_message(issues: &[ConfigIssue]) -> String {
    let errors: Vec<&ConfigIssue> = issues
        .iter()
        .filter(|issue| issue.severity == IssueSeverity::Error)
        .collect();
    let source: Vec<&ConfigIssue> = if errors.is_empty() {
        issues.iter().collect()
    } else {
        errors
    };
    let mut parts: Vec<String> = source
        .iter()
        .take(3)
        .map(|issue| format!("{}: {}", issue.field, issue.message))
        .collect();
    if source.len() > 3 {
        parts.push(format!("and {} more issue(s)", source.len() - 3));
    }
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
}
