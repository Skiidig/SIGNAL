//! Shared application state. Commands read snapshots; the engine writes them.
//! All mutations are typed and every command validates before persisting.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{mpsc::Sender, Arc, Mutex, OnceLock};

use serde::Serialize;
use signal_core::activity::PresenceSnapshot;
use signal_core::config::{Config, ConfigIssue, LogLevel, TransportMode};
use signal_core::discord::publisher::ClearCause;
use signal_core::discovery::DiscoverySnapshot;
use signal_core::model::{
    ConnectionState, DetectedApp, DynamicNameStatus, SelectionMode, SelectionSource,
};
use tauri::{AppHandle, Emitter, Manager};

use crate::config_store;
use crate::logging::{now_ms, LogEntry, LogStore};
use crate::platform;
use crate::publication::PublicationGate;

pub const STATE_EVENT: &str = "signal:state";

#[derive(Clone, Debug)]
pub enum EngineMsg {
    /// A new policy revision is effective. The engine reads the authoritative
    /// configuration from `AppState` rather than trusting a queued snapshot.
    ConfigChanged,
    Discovery(DiscoverySnapshot),
    Reconnect,
    ClearNow {
        cause: ClearCause,
        /// When the owner registered the request, used to correlate the
        /// acknowledgement with this exact click/action.
        requested_at: i64,
        /// Monotonic token. Resume or a newer clear invalidates a queued
        /// ClearNow so it cannot clear a presence the user has resumed.
        token: u64,
    },
    Shutdown,
}

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub config_file: PathBuf,
    pub log_dir: PathBuf,
    pub bridge_dir: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Result<Self, String> {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| "APPDATA is not available".to_string())?;
        let localappdata = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| "LOCALAPPDATA is not available".to_string())?;
        let config_dir = appdata.join("SIGNAL");
        let data_dir = localappdata.join("SIGNAL");
        let log_dir = data_dir.join("logs");
        let bridge_dir = data_dir.join("bridge");
        for dir in [&config_dir, &data_dir, &log_dir, &bridge_dir] {
            std::fs::create_dir_all(dir)
                .map_err(|_| "could not create SIGNAL data directories".to_string())?;
        }
        Ok(Self {
            config_file: config_dir.join("config.json"),
            log_dir,
            bridge_dir,
        })
    }

    pub fn bridge_file(&self, profile_id: &str) -> PathBuf {
        self.bridge_dir.join(format!("{profile_id}.json"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub state: ConnectionState,
    pub mode: TransportMode,
    pub app_id_configured: bool,
    pub connected_app_id: Option<String>,
    pub last_error: Option<String>,
    pub next_attempt_at: Option<i64>,
    pub queued: bool,
    pub rate_limited: bool,
    pub reconnect_attempt: u32,
    pub last_sent_at: Option<i64>,
    /// A clear was requested but Discord has not confirmed it yet.
    pub clear_pending: bool,
    /// The clear cannot currently be confirmed; the UI must offer a retry.
    pub clear_unconfirmed: bool,
    /// When the outstanding clear was requested.
    pub clear_requested_at: Option<i64>,
    /// When a clear was last acknowledged by the transport.
    pub clear_ack_at: Option<i64>,
    /// When a user clear was a no-op because nothing was published.
    pub clear_noop_at: Option<i64>,
    /// The current policy revision is not yet reconciled with Discord.
    pub publication_pending: bool,
    /// Whether the undocumented dynamic activity title has been acknowledged.
    pub dynamic_name: DynamicNameStatus,
}

impl ConnectionInfo {
    fn initial(config: &Config) -> Self {
        Self {
            state: ConnectionState::Disconnected,
            mode: config.discord.mode,
            app_id_configured: config.discord.app_id.is_some(),
            connected_app_id: None,
            last_error: None,
            next_attempt_at: None,
            queued: false,
            rate_limited: false,
            reconnect_attempt: 0,
            last_sent_at: None,
            clear_pending: false,
            clear_unconfirmed: false,
            clear_requested_at: None,
            clear_ack_at: None,
            clear_noop_at: None,
            publication_pending: false,
            dynamic_name: DynamicNameStatus::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionInfo {
    pub mode: SelectionMode,
    pub pinned_profile_id: Option<String>,
    pub current_profile_id: Option<String>,
    pub source: Option<SelectionSource>,
    pub reason: String,
    pub idle: bool,
    pub amwin_auto_paused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentInfo {
    pub discord_detected: bool,
    pub amwin_detected: bool,
    pub startup_registered: bool,
    pub bridge_directory_display: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timestamps {
    pub last_detection_at: Option<i64>,
    pub last_update_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardState {
    // Field order is the serialized contract used by the React dashboard.
    // Keep it stable when adding fields; TypeScript mirrors this shape.
    pub config: Config,
    pub config_issues: Vec<ConfigIssue>,
    pub connection: ConnectionInfo,
    pub presence: Option<PresenceSnapshot>,
    pub selection: SelectionInfo,
    pub detected: Vec<DetectedApp>,
    pub environment: EnvironmentInfo,
    pub timestamps: Timestamps,
}

impl DashboardState {
    fn initial(config: Config, issues: Vec<ConfigIssue>) -> Self {
        let selection = SelectionInfo {
            mode: config.selection.mode,
            pinned_profile_id: config.selection.pinned_profile_id.clone(),
            current_profile_id: None,
            source: None,
            reason: "Starting up".to_string(),
            idle: false,
            amwin_auto_paused: false,
        };
        Self {
            connection: ConnectionInfo::initial(&config),
            config,
            config_issues: issues,
            presence: None,
            selection,
            detected: Vec::new(),
            environment: EnvironmentInfo {
                discord_detected: false,
                amwin_detected: false,
                startup_registered: platform::startup::is_registered(),
                bridge_directory_display: "%LOCALAPPDATA%\\SIGNAL\\bridge".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
            },
            timestamps: Timestamps {
                last_detection_at: None,
                last_update_at: None,
            },
        }
    }
}

pub struct AppState {
    app: AppHandle,
    paths: AppPaths,
    logs: LogStore,
    inner: Mutex<Inner>,
    engine_tx: OnceLock<Sender<EngineMsg>>,
    window_hidden: AtomicBool,
    /// In-memory inhibit. Pause must stop publication even if the config file
    /// cannot be written, and it is not derived from a selection policy.
    paused: AtomicBool,
    /// Orders policy revisions against transport dispatch. See `publication.rs`.
    publication: Arc<PublicationGate>,
    /// Click time of the most recent user clear. Kept independently of the
    /// publisher so the UI never reports a no-op merely because a status tick
    /// arrived before the engine processed the request. It is cleared as soon
    /// as the engine accepts the request, and invalidated by Resume.
    clear_requested_at: AtomicI64,
    /// Monotonic identity for the local clear request. A queued ClearNow with a
    /// stale token is ignored.
    clear_request_token: AtomicU64,
    /// Serializes configuration persistence, pause/resume, and clear-and-pause
    /// so a stale settings snapshot cannot write an active mode while the
    /// emergency inhibit is set.
    config_write: Mutex<()>,
    resume_mode: Mutex<SelectionMode>,
    /// Set after the first config save so the status bar can show a brief
    /// confirmation without inventing data.
    pub last_saved_at: Mutex<Option<i64>>,
}

struct Inner {
    config: Config,
    dashboard: DashboardState,
    last_emitted: Option<DashboardState>,
}

impl AppState {
    pub fn bootstrap(app: AppHandle) -> Result<Arc<Self>, String> {
        let paths = AppPaths::discover()?;
        let loaded = config_store::load(&paths.config_file);
        let logs = LogStore::new(
            &paths.log_dir,
            loaded.config.diagnostics.log_level,
            loaded.config.diagnostics.retain_entries,
        );
        let mut issues = loaded.issues;
        if let Some(backup) = &loaded.recovered_from {
            logs.log(
                LogLevel::Warn,
                "config",
                &format!(
                    "invalid configuration was preserved as {}",
                    backup
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("backup")
                ),
            );
            issues.push(ConfigIssue {
                field: "config".into(),
                message: "SIGNAL restored defaults after a configuration problem".into(),
                severity: signal_core::config::IssueSeverity::Warning,
            });
        }
        logs.log(LogLevel::Info, "app", "SIGNAL starting");

        let dashboard = DashboardState::initial(loaded.config.clone(), issues);
        let paused = loaded.config.selection.mode == SelectionMode::Paused;
        Ok(Arc::new(Self {
            app,
            paths,
            logs,
            inner: Mutex::new(Inner {
                config: loaded.config,
                dashboard,
                last_emitted: None,
            }),
            engine_tx: OnceLock::new(),
            window_hidden: AtomicBool::new(false),
            paused: AtomicBool::new(paused),
            publication: PublicationGate::new(),
            clear_requested_at: AtomicI64::new(0),
            clear_request_token: AtomicU64::new(0),
            config_write: Mutex::new(()),
            resume_mode: Mutex::new(SelectionMode::Foreground),
            last_saved_at: Mutex::new(None),
        }))
    }

    pub fn app_handle(&self) -> AppHandle {
        self.app.clone()
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn config_revision(&self) -> u64 {
        self.publication.revision()
    }

    pub fn publication_gate(&self) -> Arc<PublicationGate> {
        self.publication.clone()
    }

    pub fn take_publication_dirty(&self) -> bool {
        self.publication.take_dirty()
    }

    pub fn publication_dirty(&self) -> bool {
        self.publication.is_dirty()
    }

    pub fn mark_publication_settled(&self, revision: u64) {
        self.publication.mark_applied(revision);
    }

    pub fn publication_pending(&self) -> bool {
        self.publication.pending()
    }

    fn lock_config_write(&self) -> std::sync::MutexGuard<'_, ()> {
        self.config_write
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Registers a clear click before any config event is dispatched. The token
    /// keeps a later Resume from being overwritten by a queued ClearNow.
    fn begin_clear_request(&self, at: i64) -> u64 {
        let token = self
            .clear_request_token
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        self.clear_requested_at.store(at, Ordering::SeqCst);
        token
    }

    pub fn clear_request_is_current(&self, token: u64) -> bool {
        self.clear_request_token.load(Ordering::SeqCst) == token
            && self.clear_requested_at.load(Ordering::SeqCst) > 0
    }

    /// The engine has accepted this request into the publisher. Keep the
    /// timestamp only through the handoff so a superseded request cannot leave
    /// the dashboard permanently busy.
    pub fn finish_clear_request(&self, token: u64) {
        if self.clear_request_token.load(Ordering::SeqCst) == token {
            self.clear_requested_at.store(0, Ordering::SeqCst);
            self.clear_request_token.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Explicit Resume invalidates any locally queued clear. A clear already
    /// owned by the publisher is superseded by the replacement activity's
    /// acknowledgement, not by pretending it completed.
    fn cancel_clear_request(&self) {
        self.clear_requested_at.store(0, Ordering::SeqCst);
        self.clear_request_token.fetch_add(1, Ordering::SeqCst);
    }

    pub fn last_clear_requested_at(&self) -> Option<i64> {
        let at = self.clear_requested_at.load(Ordering::SeqCst);
        (at > 0).then_some(at)
    }

    /// Pause/resume the single authoritative selection. Applies in memory and to
    /// the running engine before touching disk, so a failed config write cannot
    /// leave broadcasting enabled. A persistence failure is returned to the
    /// caller while the in-memory inhibit stays active.
    pub fn toggle_pause(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        self.apply_pause(!self.is_paused())
    }

    pub fn pause_broadcasting(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        self.apply_pause(true)
    }

    pub fn resume_broadcasting(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        self.apply_pause(false)
    }

    /// Clear SIGNAL's own activity and keep it paused. The dashboard reports the
    /// clear as pending until the transport acknowledges it.
    pub fn clear_and_pause(&self) -> Result<DashboardState, Vec<ConfigIssue>> {
        let _write = self.lock_config_write();
        let mut config = self.config();
        self.paused.store(true, Ordering::SeqCst);
        config.selection.mode = SelectionMode::Paused;
        let requested_at = now_ms();
        // Register and dispatch the user request before `commit_config` sends
        // ConfigChanged. The user cause therefore owns the clear; an earlier
        // policy rebuild cannot acknowledge it with a stale timestamp or turn
        // it into a contradictory no-op.
        let token = self.begin_clear_request(requested_at);
        self.update_dashboard(|dashboard| {
            dashboard.presence = None;
            dashboard.connection.clear_pending = true;
            dashboard.connection.clear_unconfirmed = false;
            dashboard.connection.clear_requested_at = Some(requested_at);
            dashboard.connection.publication_pending = true;
        });
        self.send_engine(EngineMsg::ClearNow {
            cause: ClearCause::User,
            requested_at,
            token,
        });
        self.commit_config(config.clone());
        let persistence = self.persist_best_effort(&config);
        self.emit_state();
        self.log(
            LogLevel::Info,
            "presence",
            "clear requested; waiting for Discord to confirm",
        );
        match persistence {
            Ok(()) => Ok(self.dashboard()),
            Err(issues) => Err(issues),
        }
    }

    fn apply_pause(&self, paused: bool) -> Result<DashboardState, Vec<ConfigIssue>> {
        let _write = self.lock_config_write();
        let mut config = self.config();
        if paused {
            self.paused.store(true, Ordering::SeqCst);
            config.selection.mode = SelectionMode::Paused;
        } else {
            // Only this explicit path releases the inhibit. A queued clear is
            // invalidated before the new revision rebuilds.
            self.paused.store(false, Ordering::SeqCst);
            self.cancel_clear_request();
            let resume = *self
                .resume_mode
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            config.selection.mode = if resume == SelectionMode::Paused {
                SelectionMode::Foreground
            } else {
                resume
            };
        }
        self.commit_config(config.clone());
        let persistence = self.persist_best_effort(&config);
        self.emit_state();
        self.log(
            LogLevel::Info,
            "selection",
            if paused {
                "broadcasting paused"
            } else {
                "broadcasting resumed"
            },
        );
        match persistence {
            Ok(()) => Ok(self.dashboard()),
            Err(issues) => Err(issues),
        }
    }

    /// Best-effort persistence for safety controls. The in-memory state is
    /// already authoritative; a failure is visible and documented as run-only.
    fn persist_best_effort(&self, config: &Config) -> Result<(), Vec<ConfigIssue>> {
        match config_store::save(&self.paths.config_file, config) {
            Ok(()) => {
                if let Ok(mut saved) = self.last_saved_at.lock() {
                    *saved = Some(now_ms());
                }
                Ok(())
            }
            Err(issues) => {
                let message = format!(
                    "{} item(s) could not be saved; the change is active for this run only",
                    issues.len()
                );
                self.log(LogLevel::Warn, "config", &message);
                self.update_dashboard(|dashboard| {
                    dashboard.config_issues = issues.clone();
                });
                Err(issues)
            }
        }
    }

    pub fn config(&self) -> Config {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .config
            .clone()
    }

    pub fn dashboard(&self) -> DashboardState {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dashboard
            .clone()
    }

    pub fn log(&self, level: LogLevel, scope: &str, message: &str) {
        self.logs.log(level, scope, message);
    }

    pub fn recent_logs(&self, limit: usize) -> Vec<LogEntry> {
        self.logs.entries(limit)
    }

    pub fn register_engine(&self, tx: Sender<EngineMsg>) {
        let _ = self.engine_tx.set(tx);
    }

    pub fn send_engine(&self, message: EngineMsg) {
        if let Some(tx) = self.engine_tx.get() {
            let _ = tx.send(message);
        }
    }

    pub fn is_window_hidden(&self) -> bool {
        self.window_hidden.load(Ordering::Relaxed)
    }

    pub fn note_window_hidden(&self) {
        self.window_hidden.store(true, Ordering::Relaxed);
    }

    pub fn note_window_visible(&self) {
        self.window_hidden.store(false, Ordering::Relaxed);
        self.emit_state();
    }

    pub fn update_dashboard<F>(&self, update: F)
    where
        F: FnOnce(&mut DashboardState),
    {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        update(&mut inner.dashboard);
    }

    /// Persist and apply a fully formed configuration. The emergency inhibit is
    /// authoritative: clamp the mode before writing, under the same write lock
    /// that pause/resume use, so disk and memory always describe the same
    /// effective policy. Returns validation errors without touching state.
    pub fn save_config(&self, mut next: Config) -> Result<Config, Vec<ConfigIssue>> {
        let _write = self.lock_config_write();
        next.selection.mode =
            effective_selection_mode(self.paused.load(Ordering::SeqCst), next.selection.mode);
        config_store::save(&self.paths.config_file, &next)?;
        self.commit_config(next);
        if let Ok(mut saved) = self.last_saved_at.lock() {
            *saved = Some(now_ms());
        }
        self.log(LogLevel::Info, "config", "configuration saved");
        Ok(self.config())
    }

    /// Applies a configuration to memory and to the engine without touching or
    /// requiring the config file. Callers hold `config_write`. The in-memory
    /// inhibit is authoritative: a stale settings snapshot cannot lift a pause
    /// by carrying a non-paused selection mode. This method may set the inhibit
    /// (when the effective mode is Paused) but never clears it; only an
    /// authorized `apply_pause(false)` does that.
    fn commit_config(&self, mut next: Config) {
        let effective =
            effective_selection_mode(self.paused.load(Ordering::SeqCst), next.selection.mode);
        if effective == SelectionMode::Paused {
            self.paused.store(true, Ordering::SeqCst);
        }
        next.selection.mode = effective;
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let previous_mode = inner.dashboard.selection.mode;
        if next.selection.mode == SelectionMode::Paused && previous_mode != SelectionMode::Paused {
            *self.resume_mode.lock().unwrap_or_else(|e| e.into_inner()) = previous_mode;
        } else if next.selection.mode != SelectionMode::Paused {
            *self.resume_mode.lock().unwrap_or_else(|e| e.into_inner()) = next.selection.mode;
        }
        inner.config = next.clone();
        inner.dashboard.config = next.clone();
        inner.dashboard.config_issues.clear();
        inner.dashboard.connection.mode = next.discord.mode;
        inner.dashboard.connection.app_id_configured = next.discord.app_id.is_some();
        inner.dashboard.selection.mode = next.selection.mode;
        inner.dashboard.selection.pinned_profile_id = next.selection.pinned_profile_id.clone();
        // The save is applied locally now, but the outbound presence may still
        // be the previous policy until the engine reconciles it.
        inner.dashboard.connection.publication_pending = true;
        self.logs
            .configure(next.diagnostics.log_level, next.diagnostics.retain_entries);
        drop(inner);
        // Publish the new config to the engine first, then make its revision
        // effective. A dispatch that started before this bump is corrected; a
        // dispatch that starts after cannot acquire the old revision.
        self.publication.bump();
        self.send_engine(EngineMsg::ConfigChanged);
        self.emit_state();
    }

    pub fn emit_state(&self) {
        if self.is_window_hidden() {
            return;
        }
        let state = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.last_emitted.as_ref() == Some(&inner.dashboard) {
                return;
            }
            inner.last_emitted = Some(inner.dashboard.clone());
            inner.dashboard.clone()
        };
        let _ = self.app.emit(STATE_EVENT, state);
    }

    pub fn show_window(&self) {
        if let Some(window) = self.app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        self.note_window_visible();
    }

    pub fn hide_window(&self) {
        if let Some(window) = self.app.get_webview_window("main") {
            let _ = window.hide();
        }
        self.note_window_hidden();
    }

    pub fn quit(&self) {
        crate::tray::request_quit(&self.app);
    }

    /// Placeholder used by the tray to render a meaningful tooltip without
    /// exposing application details.
    pub fn tray_summary(&self) -> String {
        let state = self.dashboard();
        if state.selection.mode == SelectionMode::Paused {
            return "SIGNAL — paused".to_string();
        }
        if state.selection.amwin_auto_paused {
            return "SIGNAL — paused for another Discord Rich Presence client".to_string();
        }
        match state.presence.as_ref() {
            Some(presence) => format!("SIGNAL — {}", presence.display_name),
            None => "SIGNAL — no active selection".to_string(),
        }
    }
}

/// The emergency inhibit is independent of the persisted selection policy. A
/// configuration snapshot may request anything; while inhibited, the effective
/// mode is always `Paused`. Only `apply_pause(false)` clears the atomic first,
/// which is what makes an explicit resume the sole release path.
fn effective_selection_mode(inhibited: bool, requested: SelectionMode) -> SelectionMode {
    if inhibited || requested == SelectionMode::Paused {
        SelectionMode::Paused
    } else {
        requested
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_snapshot_cannot_lift_the_emergency_inhibit() {
        for requested in [
            SelectionMode::Foreground,
            SelectionMode::Pinned,
            SelectionMode::ActiveAgent,
            SelectionMode::Priority,
        ] {
            assert_eq!(
                effective_selection_mode(true, requested),
                SelectionMode::Paused,
                "an inhibited app must stay paused for {requested:?}"
            );
        }
    }

    #[test]
    fn explicit_pause_is_also_an_inhibit() {
        assert_eq!(
            effective_selection_mode(false, SelectionMode::Paused),
            SelectionMode::Paused
        );
    }

    #[test]
    fn only_a_cleared_inhibit_allows_a_new_selection_mode() {
        assert_eq!(
            effective_selection_mode(false, SelectionMode::Pinned),
            SelectionMode::Pinned
        );
    }

    #[test]
    fn persisted_mode_stays_paused_for_every_stale_active_mode() {
        let dir = std::env::temp_dir().join(format!(
            "signal-state-persist-{}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        for requested in [
            SelectionMode::Foreground,
            SelectionMode::ActiveAgent,
            SelectionMode::Priority,
        ] {
            let mut config = Config::default();
            config.selection.mode = requested;
            config.selection.mode = effective_selection_mode(true, config.selection.mode);
            config_store::save(&path, &config).unwrap();
            let saved: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(
                saved["selection"]["mode"], "paused",
                "a stale {requested:?} snapshot must persist the emergency pause"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
