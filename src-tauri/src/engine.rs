//! The single background runtime: consumes discovery snapshots, tracks sessions,
//! arbitrates exactly one activity, and drives the Discord publisher.
//!
//! Adapters cannot publish. The frontend cannot reach the transport. Every
//! update is derived from a verified snapshot or a validated bridge file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use signal_core::activity::PresenceSnapshot;
use signal_core::arbitration::{Arbiter, ArbitrationInput, Candidate};
use signal_core::bridge::{parse_bridge_report, BridgeError, BridgeMetadata, BridgeStatus};
use signal_core::config::{Config, LogLevel, TransportMode};
use signal_core::discord::publisher::{ClearCause, Publisher, PublisherState};
use signal_core::discovery::DiscoverySnapshot;
use signal_core::model::{
    CapabilityLevel, ConnectionState, DetectedApp, DynamicNameStatus, SelectionMode,
    SelectionSource,
};
use signal_core::presence::{build_presence, BuildInput};
use signal_core::registry::{Registry, ResolvedProfile};
use signal_core::session::SessionTracker;
use tauri::{AppHandle, Manager};

use crate::logging::now_ms;
use crate::monitor::Monitor;
use crate::presence_transport::{AppTransport, TransportTelemetry};
use crate::state::{
    AppState, ConnectionInfo, EngineMsg, EnvironmentInfo, SelectionInfo, Timestamps,
};

const MOCK_APP_ID: &str = "000000000000000000";

pub struct Engine {
    tx: Sender<EngineMsg>,
    monitor: Mutex<Option<Monitor>>,
    join: Mutex<Option<JoinHandle<()>>>,
    app: AppHandle,
    shutdown_report: std::sync::OnceLock<ShutdownReport>,
}

impl Engine {
    pub fn start(app: AppHandle, state: Arc<AppState>) -> Result<Self, String> {
        let config = state.config();
        let registry = Registry::build(&config);
        let watched = watched_names(&registry);
        let (tx, rx) = std::sync::mpsc::channel();

        let monitor = Monitor::start(state.clone(), tx.clone(), watched.clone())?;
        state.register_engine(tx.clone());
        let watched_handle = monitor.watched_handle();
        let join = std::thread::Builder::new()
            .name("signal-engine".into())
            .spawn(move || {
                let mut engine = EngineLoop::new(state, config, registry, watched_handle);
                engine.run(rx);
            })
            .map_err(|_| "could not start the SIGNAL engine".to_string())?;

        Ok(Self {
            tx,
            monitor: Mutex::new(Some(monitor)),
            join: Mutex::new(Some(join)),
            app,
            shutdown_report: std::sync::OnceLock::new(),
        })
    }

    /// Signals the worker, joins monitor and engine within one total budget and
    /// records the outcome exactly once. Safe to call from any thread; callers
    /// on the UI path use `tray::request_quit`, which runs this off the UI thread.
    pub fn shutdown(&self) -> ShutdownReport {
        *self.shutdown_report.get_or_init(|| self.shutdown_once())
    }

    fn shutdown_once(&self) -> ShutdownReport {
        let started = Instant::now();
        let _ = self.tx.send(EngineMsg::Shutdown);
        let mut monitor_joined = true;
        if let Some(mut monitor) = self.monitor.lock().ok().and_then(|mut guard| guard.take()) {
            monitor_joined = monitor.stop_with_timeout(SHUTDOWN_GRACE);
        }
        let remaining = SHUTDOWN_GRACE.saturating_sub(started.elapsed());
        let engine_joined = match self.join.lock().ok().and_then(|mut guard| guard.take()) {
            Some(join) => join_with_timeout(join, remaining),
            None => true,
        };
        let clean = monitor_joined && engine_joined;
        if let Some(state) = self.app.try_state::<Arc<AppState>>() {
            if clean {
                state.log(
                    LogLevel::Info,
                    "app",
                    "engine shutdown complete; monitor and worker joined",
                );
            } else {
                state.log(
                    LogLevel::Warn,
                    "app",
                    "engine shutdown incomplete within the grace period; the process will exit",
                );
            }
        }
        ShutdownReport {
            clean,
            monitor_joined,
            engine_joined,
            elapsed_ms: started.elapsed().as_millis(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShutdownReport {
    pub clean: bool,
    pub monitor_joined: bool,
    pub engine_joined: bool,
    pub elapsed_ms: u128,
}

impl ShutdownReport {
    pub fn summary(&self) -> String {
        format!(
            "clean={} monitor_joined={} engine_joined={} elapsed={}ms",
            self.clean, self.monitor_joined, self.engine_joined, self.elapsed_ms
        )
    }
}

const SHUTDOWN_GRACE: Duration = Duration::from_secs(6);

/// Waits for a worker thread without letting the shutdown thread block past the
/// deadline. Returns false when the worker had to be abandoned; the caller logs
/// that outcome and exits the process, so no UI thread is ever left waiting.
fn join_with_timeout(handle: std::thread::JoinHandle<()>, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while !handle.is_finished() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = handle.join();
    true
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.tx.send(EngineMsg::Shutdown);
    }
}

struct EngineLoop {
    state: Arc<AppState>,
    config: Config,
    revision: u64,
    registry: Registry,
    watched: Arc<std::sync::RwLock<BTreeSet<String>>>,
    tracker: SessionTracker,
    arbiter: Arbiter,
    publisher: Publisher<AppTransport>,
    last_snapshot: Option<DiscoverySnapshot>,
    last_foreground_profile: Option<String>,
    last_selection_log: Option<String>,
    last_connection_log: Option<String>,
    last_presence: Option<PresenceSnapshot>,
    last_tray_summary: Option<String>,
    last_dynamic_name: DynamicNameStatus,
}

impl EngineLoop {
    fn new(
        state: Arc<AppState>,
        config: Config,
        registry: Registry,
        watched: Arc<std::sync::RwLock<BTreeSet<String>>>,
    ) -> Self {
        let telemetry = Arc::new(Mutex::new(TransportTelemetry::default()));
        let transport = AppTransport::new(config.discord.mode, telemetry.clone());
        let publisher = Publisher::new(
            transport,
            std::process::id(),
            &config.reconnect,
            state.publication_gate(),
        );
        let revision = state.config_revision();
        Self {
            state,
            tracker: SessionTracker::default(),
            arbiter: Arbiter::new(),
            publisher,
            config,
            revision,
            registry,
            watched,
            last_snapshot: None,
            last_foreground_profile: None,
            last_selection_log: None,
            last_connection_log: None,
            last_presence: None,
            last_tray_summary: None,
            last_dynamic_name: DynamicNameStatus::Unknown,
        }
    }

    fn run(&mut self, rx: Receiver<EngineMsg>) {
        let mut last_emit = Instant::now() - Duration::from_secs(5);
        loop {
            let received = rx.recv_timeout(Duration::from_millis(500));
            let correction = self.state.take_publication_dirty();
            match received {
                Ok(EngineMsg::ConfigChanged) => self.sync_policy(correction),
                Ok(EngineMsg::Discovery(snapshot)) => {
                    self.sync_policy(correction);
                    self.handle_discovery(snapshot);
                }
                Ok(EngineMsg::Reconnect) => {
                    self.publisher.force_reconnect(now_ms());
                    self.state
                        .log(LogLevel::Info, "discord", "manual reconnect requested");
                    self.rebuild_from_last_snapshot();
                }
                Ok(EngineMsg::ClearNow {
                    cause,
                    requested_at,
                    token,
                }) => {
                    // A Resume or newer clear invalidates a queued request. The
                    // publisher request is retained on a revision race and is
                    // re-driven by the next tick under the current revision.
                    if self.state.clear_request_is_current(token) {
                        self.publish_clear_at(cause, requested_at, now_ms());
                        self.state.finish_clear_request(token);
                    }
                }
                Ok(EngineMsg::Shutdown) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    break;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }

            let correction = self.state.take_publication_dirty();
            self.sync_policy(correction);
            let now = now_ms();
            self.drive_tick(now);
            self.publish_status(now);
            if last_emit.elapsed() >= Duration::from_millis(500) {
                self.state.emit_state();
                let summary = self.state.tray_summary();
                if self.last_tray_summary.as_deref() != Some(&summary) {
                    self.last_tray_summary = Some(summary);
                    crate::tray::post_sync(&self.state.app_handle());
                }
                last_emit = Instant::now();
            }
        }

        self.state
            .log(LogLevel::Info, "app", "SIGNAL engine shutting down");
        let clear = self.config.discord.clear_on_exit;
        self.publisher.shutdown(clear, now_ms());
        self.publish_status(now_ms());
    }

    /// Applies the authoritative configuration whenever its revision moved.
    /// Reading it from `AppState` (rather than trusting a queued copy) removes
    /// the old message-order hole: an older discovery or config notification
    /// can never install an older policy.
    fn sync_policy(&mut self, correction: bool) {
        let current = self.state.config_revision();
        if current == self.revision {
            if correction {
                // A late dirty flag for a revision already applied. The rebuild
                // that applied the revision is the correction; do not resend a
                // second copy.
                self.state.log(
                    LogLevel::Debug,
                    "discord",
                    "late policy-race flag ignored; revision already applied",
                );
            }
            return;
        }
        let config = self.state.config();
        let publication_changed = self.apply_config(config, current);
        if publication_changed {
            // Drop any rate-queued intent built under the previous policy. The
            // rebuild runs under the new revision; the publication gate prevents
            // an old-revision write from starting after the boundary.
            self.publisher.invalidate();
            self.rebuild_from_last_snapshot();
        }
        if correction && publication_changed {
            self.state.log(
                LogLevel::Warn,
                "discord",
                "policy changed during an in-flight publication; corrective rebuild issued",
            );
        }
    }

    fn apply_config(&mut self, config: Config, revision: u64) -> bool {
        let publication_changed = publication_inputs_changed(&self.config, &config);
        let mode_changed = config.discord.mode != self.config.discord.mode;
        let app_id_changed = config.discord.app_id != self.config.discord.app_id;
        self.config = config;
        self.revision = revision;
        self.registry = Registry::build(&self.config);
        if let Ok(mut watched) = self.watched.write() {
            *watched = watched_names(&self.registry);
        }
        self.publisher.set_reconnect(&self.config.reconnect);
        let mode = self.config.discord.mode;
        let switched = self.publisher.transport_mut().set_mode(mode, now_ms());
        if switched || mode_changed || app_id_changed {
            self.publisher.force_reconnect(now_ms());
            self.state.log(
                LogLevel::Info,
                "discord",
                if mode == TransportMode::Mock {
                    "transport switched to simulated mode"
                } else {
                    "transport switched to live Discord"
                },
            );
        }
        self.state
            .log(LogLevel::Info, "config", "runtime configuration applied");
        publication_changed
    }

    fn rebuild_from_last_snapshot(&mut self) {
        if let Some(mut snapshot) = self.last_snapshot.clone() {
            // The retained snapshot may be up to a sampling interval old. Its
            // session/arbitration facts stay, but the publication clock must be
            // current so a clear acknowledgement can never precede the request
            // that caused it.
            snapshot.taken_at_ms = now_ms().max(snapshot.taken_at_ms);
            self.handle_discovery(snapshot);
        } else if self.state.is_paused() {
            self.publish_clear(ClearCause::Policy);
        }
    }

    fn drive_tick(&mut self, now: i64) {
        // The publisher acquires its policy permit after any connection work
        // and immediately before dispatch. Holding a permit across `connect()`
        // is what allowed a revoked payload to be sent after the boundary.
        self.publisher.tick_at_revision(now, self.revision);
        let dynamic_name = self.publisher.dynamic_name_status();
        if dynamic_name != self.last_dynamic_name {
            self.last_dynamic_name = dynamic_name;
            if dynamic_name == DynamicNameStatus::Unsupported {
                self.state.log(
                    signal_core::config::LogLevel::Warn,
                    "discord",
                    "dynamic activity title rejected; using the registered Discord application",
                );
                // Rebuild the preview and payload with the field omitted so the
                // dashboard never claims a title that Discord refused.
                self.rebuild_from_last_snapshot();
            }
        }
    }

    fn publish_clear(&mut self, cause: ClearCause) {
        let now = now_ms();
        self.publish_clear_at(cause, now, now);
    }

    fn publish_clear_at(&mut self, cause: ClearCause, requested_at: i64, now: i64) {
        self.publisher
            .clear_at(cause, requested_at, now, self.revision);
    }

    fn handle_discovery(&mut self, snapshot: DiscoverySnapshot) {
        self.last_snapshot = Some(snapshot.clone());
        let now = snapshot.taken_at_ms.max(1);
        if snapshot.resumed_from_sleep {
            self.tracker.mark_resumed(now);
            self.arbiter.reset();
            self.publisher.force_reconnect(now);
            self.state.log(
                LogLevel::Info,
                "lifecycle",
                "resumed from sleep; reconnecting",
            );
        }

        let (groups, foreground_profile, amwin_running) = snapshot.group(&self.registry);
        let own_pid = std::process::id();
        let external_foreground = if snapshot.foreground_pid == Some(own_pid) {
            self.last_foreground_profile.clone()
        } else {
            self.last_foreground_profile = foreground_profile.clone();
            foreground_profile
        };

        let expired = self.tracker.update(&groups, now);
        for profile_id in expired {
            self.state.log(
                LogLevel::Debug,
                "session",
                &format!("session ended: {profile_id}"),
            );
        }

        let mut bridge_metadata: BTreeMap<String, BridgeMetadata> = BTreeMap::new();
        let mut bridge_status: BTreeMap<String, BridgeStatus> = BTreeMap::new();
        for group in &groups {
            let Some(profile) = self.registry.get(&group.profile_id) else {
                continue;
            };
            let (status, metadata) = self.read_bridge(profile, now);
            bridge_status.insert(profile.id.clone(), status);
            if let Some(metadata) = metadata {
                bridge_metadata.insert(profile.id.clone(), metadata);
            }
        }

        let idle = self.config.idle.enabled
            && snapshot.idle_ms >= self.config.idle.timeout_secs.saturating_mul(1_000);
        let paused = self.state.is_paused();

        let candidates = self
            .tracker
            .sessions()
            .filter_map(|session| {
                let profile = self.registry.get(&session.profile_id)?;
                if !profile.enabled {
                    return None;
                }
                Some(Candidate {
                    profile_id: profile.id.clone(),
                    category: profile.category,
                    priority: profile.priority,
                    session_start_ms: session.start_ms,
                })
            })
            .collect();

        let decision = self.arbiter.evaluate(&ArbitrationInput {
            now_ms: now,
            mode: if paused {
                SelectionMode::Paused
            } else {
                self.config.selection.mode
            },
            pinned_profile_id: self.config.selection.pinned_profile_id.clone(),
            idle,
            amwin_running,
            auto_pause_with_amwin: self.config.compatibility.auto_pause_with_amwin,
            fallback_to_priority: self.config.selection.fallback_to_priority,
            debounce_ms: self.config.selection.switch_debounce_ms,
            foreground_profile_id: external_foreground.clone(),
            candidates,
        });

        let mut presence: Option<PresenceSnapshot> = None;
        if paused {
            // The in-memory inhibit is authoritative: never build or publish
            // activity while it is set, even if an older config arrived later.
            self.publish_clear(ClearCause::Policy);
        } else if let Some(profile_id) = decision.profile_id.as_deref() {
            if let (Some(profile), Some(session)) =
                (self.registry.get(profile_id), self.tracker.get(profile_id))
            {
                let metadata = bridge_metadata.get(profile_id);
                let real_app_id = self.config.discord_app_id_for(profile_id);
                let build = build_presence(BuildInput {
                    profile,
                    session_start_ms: session.start_ms,
                    metadata,
                    privacy: &self.config.privacy,
                    discord_app_id: real_app_id.clone(),
                    neutral_artwork: &self.config.discord.neutral_artwork,
                    allow_dynamic_name: self.publisher.dynamic_name_status()
                        != DynamicNameStatus::Unsupported,
                    source: decision.source,
                    now_ms: now,
                });
                match build {
                    Ok(built) => {
                        let publish_id = real_app_id.clone().or_else(|| {
                            if self.config.discord.mode == TransportMode::Mock {
                                Some(MOCK_APP_ID.to_string())
                            } else {
                                None
                            }
                        });
                        if let Some(app_id) = publish_id {
                            // The publisher acquires the policy permit after
                            // any connection work. Passing this revision makes
                            // a config change during a handshake abort the
                            // revoked payload instead of sending it once.
                            self.publisher.set_activity_at_revision(
                                &app_id,
                                Some(built.snapshot.activity.clone()),
                                now_ms().max(now),
                                self.revision,
                            );
                            let mut snapshot = built.snapshot;
                            // Preserve the build timestamp when nothing users can
                            // see changed, so the UI does not receive a redundant
                            // event twice per second.
                            if let Some(previous) = &self.last_presence {
                                if previous.profile_id == snapshot.profile_id
                                    && previous.display_name == snapshot.display_name
                                    && previous.activity == snapshot.activity
                                    && previous.discord_app_id == snapshot.discord_app_id
                                    && previous.source == snapshot.source
                                    && previous.capability == snapshot.capability
                                {
                                    snapshot.updated_at_ms = previous.updated_at_ms;
                                }
                            }
                            presence = Some(snapshot);
                        } else {
                            self.publish_clear(ClearCause::Policy);
                            presence = Some(built.snapshot);
                            self.state.update_dashboard(|dashboard| {
                                dashboard.connection.last_error = Some(
                                    "Add a Discord application ID to publish presence".to_string(),
                                );
                            });
                        }
                    }
                    Err(error) => {
                        self.state.log(
                            LogLevel::Warn,
                            "activity",
                            &format!("activity build rejected for {profile_id}: {error}"),
                        );
                        self.publish_clear(ClearCause::Policy);
                    }
                }
            }
        } else {
            self.publish_clear(ClearCause::Policy);
        }

        let detected = self.build_detected(
            &groups,
            external_foreground.as_deref(),
            &bridge_status,
            &bridge_metadata,
        );
        let selection = SelectionInfo {
            mode: if paused {
                SelectionMode::Paused
            } else {
                self.config.selection.mode
            },
            pinned_profile_id: self.config.selection.pinned_profile_id.clone(),
            current_profile_id: if paused {
                None
            } else {
                decision.profile_id.clone()
            },
            source: if paused {
                Some(SelectionSource::Paused)
            } else {
                decision.profile_id.as_ref().map(|_| decision.source)
            },
            reason: if paused {
                "Publishing is paused".to_string()
            } else {
                decision.reason.clone()
            },
            idle,
            amwin_auto_paused: self.config.compatibility.auto_pause_with_amwin && amwin_running,
        };

        let selection_log = format!(
            "{}:{:?}:{}",
            decision.profile_id.clone().unwrap_or_default(),
            decision.source,
            decision.reason
        );
        if self.last_selection_log.as_deref() != Some(&selection_log) {
            self.state.log(
                LogLevel::Info,
                "arbiter",
                &format!(
                    "selection -> {} ({})",
                    decision.profile_id.as_deref().unwrap_or("none"),
                    decision.reason
                ),
            );
            self.last_selection_log = Some(selection_log);
        }

        let discord_running = snapshot.processes.iter().any(|process| {
            let name = process.exe_name.to_ascii_lowercase();
            name.starts_with("discord") && name.ends_with(".exe")
        });
        let startup_registered = self.state.dashboard().environment.startup_registered;

        self.state.update_dashboard(|dashboard| {
            dashboard.presence = presence.clone();
            dashboard.detected = detected;
            dashboard.selection = selection.clone();
            dashboard.environment = EnvironmentInfo {
                discord_detected: discord_running,
                amwin_detected: amwin_running,
                startup_registered,
                bridge_directory_display: "%LOCALAPPDATA%\\SIGNAL\\bridge".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
            };
            dashboard.timestamps = Timestamps {
                last_detection_at: Some(now),
                last_update_at: self.publisher.status().last_sent_at,
            };
        });
        self.last_presence = presence;

        if !self.state.is_window_hidden() {
            self.state.emit_state();
        }
    }

    fn read_bridge(
        &self,
        profile: &ResolvedProfile,
        now: i64,
    ) -> (BridgeStatus, Option<BridgeMetadata>) {
        if !profile.bridge_supported
            || !profile.bridge_enabled
            || !self.config.privacy.allow_bridge_metadata
        {
            return (BridgeStatus::Disabled, None);
        }
        let path = self.state.paths().bridge_file(&profile.id);
        match read_bounded(&path) {
            Ok(None) => (BridgeStatus::NotConfigured, None),
            Ok(Some(bytes)) => match parse_bridge_report(&bytes, &profile.id, now) {
                Ok(metadata) => (BridgeStatus::Fresh, Some(metadata)),
                Err(BridgeError::Stale) => (BridgeStatus::Stale, None),
                Err(_) => (BridgeStatus::Invalid, None),
            },
            Err(_) => (BridgeStatus::Invalid, None),
        }
    }

    fn build_detected(
        &self,
        groups: &[signal_core::session::ProfileProcesses],
        foreground: Option<&str>,
        bridge_status: &BTreeMap<String, BridgeStatus>,
        bridge_metadata: &BTreeMap<String, BridgeMetadata>,
    ) -> Vec<DetectedApp> {
        let mut detected = Vec::new();
        for profile in self.registry.all() {
            let group = groups.iter().find(|group| group.profile_id == profile.id);
            let running = group.is_some();
            let session = self.tracker.get(&profile.id);
            let status =
                bridge_status
                    .get(&profile.id)
                    .copied()
                    .unwrap_or(if profile.bridge_enabled {
                        BridgeStatus::NotConfigured
                    } else {
                        BridgeStatus::Disabled
                    });
            let metadata = bridge_metadata.get(&profile.id);
            let capability = metadata
                .map(BridgeMetadata::available_capability)
                .unwrap_or(CapabilityLevel::L1);
            detected.push(DetectedApp {
                profile_id: profile.id.clone(),
                display_name: profile.display_name.clone(),
                category: profile.category,
                activity_label: profile.activity_label.clone(),
                capability,
                bridge_supported: profile.bridge_supported,
                bridge_enabled: profile.bridge_enabled,
                enabled: profile.enabled,
                priority: profile.priority,
                running,
                process_count: group.map(|group| group.processes.len() as u32).unwrap_or(0),
                session_start_ms: session.as_ref().map(|session| session.start_ms),
                foreground: foreground == Some(profile.id.as_str()) && running,
                bridged: status == BridgeStatus::Fresh,
                bridge_status: bridge_status_key(status).to_string(),
                integration: integration_label(profile).to_string(),
                integration_configured: profile.bridge_enabled,
                recommended_artwork_key: profile.recommended_artwork_key.clone(),
            });
        }
        detected
    }

    fn publish_status(&mut self, now: i64) {
        let status = self.publisher.status();
        let mode = self.config.discord.mode;
        let state = match (mode, status.state) {
            (_, PublisherState::Error) => ConnectionState::Error,
            (_, PublisherState::Backoff) => ConnectionState::Backoff,
            (TransportMode::Mock, PublisherState::Ready) => ConnectionState::MockReady,
            (TransportMode::Mock, PublisherState::Connecting) => ConnectionState::Connecting,
            (TransportMode::Mock, _) => ConnectionState::Disconnected,
            (TransportMode::Live, PublisherState::Ready) => ConnectionState::Ready,
            (TransportMode::Live, PublisherState::Connecting) => ConnectionState::Connecting,
            (TransportMode::Live, _) => ConnectionState::Disconnected,
        };
        // Only mark the revision settled when the transport has nothing
        // outstanding. The dirty check is authoritative; a policy race forces a
        // corrective publication first.
        if !status.publication_pending && !self.state.publication_dirty() {
            self.state.mark_publication_settled(self.revision);
        }
        let publication_pending = status.publication_pending
            || self.state.publication_pending()
            || self.state.last_clear_requested_at().is_some();
        // The publisher owns the authoritative clear request. The local
        // timestamp is only a handoff for the short interval between the click
        // and the engine accepting it; it is cleared on handoff, on Resume and
        // when a replacement activity supersedes the request.
        let local_clear_requested_at = self.state.last_clear_requested_at();
        let clear_requested_at = status.clear_requested_at.or(local_clear_requested_at);
        let clear_pending = status.clear_pending || local_clear_requested_at.is_some();
        let connection = ConnectionInfo {
            state,
            mode,
            app_id_configured: self.config.discord.app_id.is_some(),
            connected_app_id: status.connected_app_id.clone(),
            last_error: status.last_error.clone(),
            next_attempt_at: status.next_attempt_at,
            queued: status.queued,
            rate_limited: status.rate_limited,
            reconnect_attempt: status.reconnect_attempt,
            last_sent_at: status.last_sent_at,
            clear_pending,
            clear_unconfirmed: status.clear_unconfirmed,
            clear_requested_at,
            clear_ack_at: status.clear_ack_at,
            clear_noop_at: status.clear_noop_at,
            publication_pending,
            dynamic_name: status.dynamic_name,
        };
        let key = format!(
            "{:?}:{:?}:{}:{}",
            connection.state,
            connection.last_error,
            connection.clear_pending,
            connection.publication_pending
        );
        if self.last_connection_log.as_deref() != Some(&key) {
            self.state.log(
                LogLevel::Info,
                "discord",
                &format!(
                    "connection {:?}{}{}",
                    connection.state,
                    connection
                        .last_error
                        .as_ref()
                        .map(|error| format!(" — {error}"))
                        .unwrap_or_default(),
                    if connection.clear_pending {
                        " — clear awaiting acknowledgement"
                    } else {
                        ""
                    }
                ),
            );
            self.last_connection_log = Some(key);
        }
        let last_sent_at = status.last_sent_at;
        self.state.update_dashboard(|dashboard| {
            dashboard.connection = connection;
            dashboard.timestamps.last_detection_at =
                dashboard.timestamps.last_detection_at.or(Some(now));
            dashboard.timestamps.last_update_at = last_sent_at;
        });
    }
}

fn publication_inputs_changed(previous: &Config, next: &Config) -> bool {
    previous.discord != next.discord
        || previous.selection != next.selection
        || previous.idle != next.idle
        || previous.privacy != next.privacy
        || previous.compatibility != next.compatibility
        || previous.profile_overrides != next.profile_overrides
        || previous.custom_profiles != next.custom_profiles
}

fn read_bounded(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if metadata.len() > signal_core::bridge::MAX_BRIDGE_BYTES as u64 {
        return Ok(Some(Vec::new()));
    }
    let bytes = std::fs::read(path)?;
    if bytes.len() > signal_core::bridge::MAX_BRIDGE_BYTES {
        return Ok(Some(Vec::new()));
    }
    Ok(Some(bytes))
}

fn watched_names(registry: &Registry) -> BTreeSet<String> {
    registry
        .all()
        .iter()
        .flat_map(|profile| profile.process_names.iter().cloned())
        .map(|name| name.to_ascii_lowercase())
        .collect()
}

fn bridge_status_key(status: BridgeStatus) -> &'static str {
    match status {
        BridgeStatus::Disabled => "disabled",
        BridgeStatus::NotConfigured => "notConfigured",
        BridgeStatus::Missing => "missing",
        BridgeStatus::Stale => "stale",
        BridgeStatus::Invalid => "invalid",
        BridgeStatus::Fresh => "fresh",
    }
}

fn integration_label(profile: &ResolvedProfile) -> &'static str {
    if !profile.bridge_supported {
        return "Process detection";
    }
    match profile.adapter {
        signal_core::model::AdapterKind::OpenCode => "OpenCode plugin bridge",
        signal_core::model::AdapterKind::ClaudeCode => "Claude Code hooks",
        signal_core::model::AdapterKind::Codex => "Codex hooks",
        signal_core::model::AdapterKind::GenericBridge => "Event bridge",
        signal_core::model::AdapterKind::ProcessOnly => "Process detection",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn shutdown_wait_is_bounded_when_the_worker_is_stuck() {
        let handle = std::thread::spawn(|| std::thread::sleep(Duration::from_millis(400)));
        let started = Instant::now();
        assert!(!join_with_timeout(handle, Duration::from_millis(40)));
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn finished_worker_is_joined() {
        let handle = std::thread::spawn(|| {});
        assert!(join_with_timeout(handle, Duration::from_secs(2)));
    }

    #[test]
    fn publication_inputs_ignore_diagnostics_and_tray_changes() {
        let base = Config::default();
        let mut next = base.clone();
        next.diagnostics.log_level = LogLevel::Debug;
        next.tray.close_to_tray = !next.tray.close_to_tray;
        assert!(!publication_inputs_changed(&base, &next));

        let mut privacy = base.clone();
        privacy.privacy.show_reasoning = !privacy.privacy.show_reasoning;
        assert!(publication_inputs_changed(&base, &privacy));

        let mut selection = base.clone();
        selection.selection.mode = SelectionMode::Pinned;
        assert!(publication_inputs_changed(&base, &selection));

        let mut artwork = base.clone();
        artwork.discord.neutral_artwork.large_image = Some("signal_neutral".into());
        assert!(publication_inputs_changed(&base, &artwork));
    }

    #[test]
    fn shutdown_report_is_explicit_about_each_join() {
        let clean = ShutdownReport {
            clean: true,
            monitor_joined: true,
            engine_joined: true,
            elapsed_ms: 42,
        };
        assert!(clean.summary().contains("clean=true"));
        let incomplete = ShutdownReport {
            clean: false,
            monitor_joined: true,
            engine_joined: false,
            elapsed_ms: 4_000,
        };
        assert!(incomplete.summary().contains("engine_joined=false"));
    }
}
