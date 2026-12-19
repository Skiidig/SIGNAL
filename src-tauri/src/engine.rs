//! The single background runtime: consumes discovery snapshots, tracks sessions,
//! arbitrates exactly one activity, and drives the Discord publisher.
//!
//! Adapters cannot publish. The frontend cannot reach the transport. Every
//! update is derived from a verified snapshot or a validated bridge file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::logging::now_ms;
use crate::monitor::Monitor;
use crate::presence_transport::AppTransport;
use crate::state::{AppState, ConnectionInfo, EngineMsg, SelectionInfo, Timestamps};
use signal_core::activity::PresenceSnapshot;
use signal_core::arbitration::{Arbiter, ArbitrationInput, Candidate};
use signal_core::bridge::{parse_bridge_report, BridgeError, BridgeMetadata, BridgeStatus};
use signal_core::config::{AutoShowMode, Config, LogLevel, PrivacyConfig, TransportMode};
use signal_core::discord::publisher::{
    ClearCause, Publisher, PublisherState, PublisherStatus, ShutdownClear,
};
use signal_core::discovery::DiscoverySnapshot;
use signal_core::model::{
    CapabilityLevel, Category, ConnectionState, DetectedApp, DynamicNameStatus, SelectionMode,
    SelectionSource,
};
use signal_core::presence::{build_presence, BuildInput};
use signal_core::registry::{Registry, ResolvedProfile};
use signal_core::identity::canonical_key;
use signal_core::session::{ProcessIdentity, ProfileProcesses, SessionTracker};
use signal_core::universal::{resolve_root, RunningApp};

const MOCK_APP_ID: &str = "000000000000000000";

pub struct Engine {
    tx: Sender<EngineMsg>,
    monitor: Mutex<Option<Monitor>>,
    join: Mutex<Option<JoinHandle<ShutdownClear>>>,
    stopping: Arc<AtomicBool>,
    publication: Arc<crate::publication::PublicationGate>,
    shutdown_report: std::sync::OnceLock<ShutdownReport>,
}

impl Engine {
    pub fn start(state: Arc<AppState>) -> Result<Self, String> {
        let (config, revision) = state.config_with_revision();
        let registry = Registry::build(&config);
        let watched = watched_names(&registry);
        let (tx, rx) = std::sync::mpsc::channel();
        let publication = state.publication_gate();
        let stopping = Arc::new(AtomicBool::new(false));
        let worker_stop = stopping.clone();

        // Registration is exclusive, including a failed partial start.
        // Tauri setup exits on failure and no second worker can take over it.
        state.register_engine(tx.clone())?;
        let monitor = Monitor::start(state.clone(), tx.clone(), watched.clone())?;
        let watched_handle = monitor.watched_handle();
        let join = std::thread::Builder::new()
            .name("signal-engine".into())
            .spawn(move || {
                let mut engine = EngineLoop::new(state, config, revision, registry, watched_handle);
                engine.run(rx, &worker_stop)
            })
            .map_err(|_| "could not start the SIGNAL engine".to_string())?;

        Ok(Self {
            tx,
            monitor: Mutex::new(Some(monitor)),
            join: Mutex::new(Some(join)),
            stopping,
            publication,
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
        self.publication.close();
        self.stopping.store(true, Ordering::Release);
        let _ = self.tx.send(EngineMsg::Shutdown);
        let mut monitor_joined = true;
        if let Some(mut monitor) = self.monitor.lock().ok().and_then(|mut guard| guard.take()) {
            monitor_joined = monitor.stop_with_timeout(SHUTDOWN_GRACE);
        }
        let remaining = SHUTDOWN_GRACE.saturating_sub(started.elapsed());
        let clear = self
            .join
            .lock()
            .ok()
            .and_then(|mut guard| guard.take())
            .and_then(|join| join_with_timeout(join, remaining));
        let engine_joined = clear.is_some();
        let clean = monitor_joined && engine_joined;
        ShutdownReport {
            clean,
            monitor_joined,
            engine_joined,
            clear,
            elapsed_ms: started.elapsed().as_millis(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShutdownReport {
    pub clean: bool,
    pub monitor_joined: bool,
    pub engine_joined: bool,
    pub clear: Option<ShutdownClear>,
    pub elapsed_ms: u128,
}

impl ShutdownReport {
    pub fn summary(&self) -> String {
        format!(
            "clean={} monitor_joined={} engine_joined={} clear={:?} elapsed={}ms",
            self.clean, self.monitor_joined, self.engine_joined, self.clear, self.elapsed_ms
        )
    }
}

const SHUTDOWN_GRACE: Duration = Duration::from_secs(6);

/// Recap intervals longer than this are treated as tracking gaps (sleep,
/// stalls) and earn no credit, rather than being back-filled.
const RECAP_MAX_CREDIT_GAP_MS: i64 = 120_000;

/// Waits for a worker thread without letting the shutdown thread block past the
/// deadline. Returns false when the worker had to be abandoned; the caller logs
/// that outcome and exits the process, so no UI thread is ever left waiting.
fn join_with_timeout<T>(handle: JoinHandle<T>, timeout: Duration) -> Option<T> {
    let deadline = Instant::now() + timeout;
    while !handle.is_finished() {
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    handle.join().ok()
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.publication.close();
        self.stopping.store(true, Ordering::Release);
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
    discovery: DiscoveryCursor,
    last_foreground_profile: Option<String>,
    last_selection_log: Option<String>,
    last_connection_log: Option<String>,
    last_presence: Option<PresenceSnapshot>,
    last_tray_summary: Option<String>,
    last_dynamic_name: DynamicNameStatus,
    revocation_clear: bool,
    own_exe_path: Option<String>,
    /// Set between the suspend and resume power broadcasts. While set, the
    /// tick does not dispatch, so reconnect retries cannot churn (or race a
    /// half-frozen Discord IPC socket) during the suspend window.
    suspended: bool,
    /// Last credited recap instant (ms) and the app selected at that
    /// instant; see `accumulate_recap`.
    recap_last_at_ms: Option<i64>,
    recap_last_app: Option<(String, String)>,
}

#[derive(Default)]
struct DiscoveryCursor {
    generation: u64,
    sequence: u64,
    snapshot: Option<DiscoverySnapshot>,
}

impl DiscoveryCursor {
    fn awaiting(&self, generation: u64) -> bool {
        self.generation != generation
    }

    /// Returns whether an accepted observation consumes a distinct resume.
    fn accept(
        &mut self,
        current: u64,
        generation: u64,
        sequence: u64,
        snapshot: DiscoverySnapshot,
    ) -> Option<bool> {
        if generation != current || sequence <= self.sequence {
            return None;
        }
        let resumed = self.awaiting(generation);
        self.generation = generation;
        self.sequence = sequence;
        self.snapshot = Some(snapshot);
        Some(resumed)
    }

    fn take_current(&mut self, generation: u64) -> Option<DiscoverySnapshot> {
        if self.awaiting(generation) {
            return None;
        }
        self.snapshot.take()
    }
}

impl EngineLoop {
    fn new(
        state: Arc<AppState>,
        config: Config,
        revision: u64,
        registry: Registry,
        watched: Arc<std::sync::RwLock<BTreeSet<String>>>,
    ) -> Self {
        let transport = AppTransport::new(config.discord.mode);
        let publisher = Publisher::new(
            transport,
            std::process::id(),
            &config.reconnect,
            state.publication_gate(),
        );
        Self {
            state,
            tracker: SessionTracker::default(),
            arbiter: Arbiter::new(),
            publisher,
            config,
            revision,
            registry,
            watched,
            discovery: DiscoveryCursor::default(),
            last_foreground_profile: None,
            last_selection_log: None,
            last_connection_log: None,
            last_presence: None,
            last_tray_summary: None,
            last_dynamic_name: DynamicNameStatus::Unknown,
            revocation_clear: false,
            suspended: false,
            recap_last_at_ms: None,
            recap_last_app: None,
            own_exe_path: std::env::current_exe()
                .ok()
                .map(|path| path.to_string_lossy().into_owned()),
        }
    }

    fn run(&mut self, rx: Receiver<EngineMsg>, stopping: &AtomicBool) -> ShutdownClear {
        let mut last_emit = Instant::now() - Duration::from_secs(5);
        while !stopping.load(Ordering::Acquire) {
            let received = rx.recv_timeout(Duration::from_millis(500));
            if stopping.load(Ordering::Acquire) {
                break;
            }
            let correction = self.state.take_publication_dirty();
            match received {
                Ok(EngineMsg::ConfigChanged) => self.sync_policy(correction),
                Ok(EngineMsg::Discovery {
                    generation,
                    sequence,
                    snapshot,
                }) => {
                    self.sync_policy(correction);
                    let current = self.state.discovery_generation();
                    let now = now_ms().max(snapshot.taken_at_ms).max(1);
                    if let Some(resumed) = self
                        .discovery
                        .accept(current, generation, sequence, snapshot)
                    {
                        if resumed {
                            self.tracker.mark_resumed(now);
                            // Sleep time earns no recap credit.
                            self.recap_last_at_ms = None;
                            self.recap_last_app = None;
                            self.arbiter.reset();
                            self.publisher.force_reconnect(now);
                            self.state.log(
                                LogLevel::Info,
                                "lifecycle",
                                "resumed from sleep; reconnecting",
                            );
                        }
                        self.rebuild_from_last_snapshot();
                    }
                }
                Ok(EngineMsg::Reconnect) => {
                    if !self.awaiting_discovery() {
                        self.publisher.force_reconnect(now_ms());
                        self.state
                            .log(LogLevel::Info, "discord", "manual reconnect requested");
                        self.rebuild_from_last_snapshot();
                    }
                }
                Ok(EngineMsg::Suspended) => {
                    self.suspended = true;
                    self.state.log(
                        LogLevel::Info,
                        "power",
                        "system suspending; publication ticks paused until resume",
                    );
                }
                Ok(EngineMsg::PowerResume) => {
                    self.suspended = false;
                    self.sync_policy(correction);
                    // Bypass the manual-reconnect awaiting gate on purpose:
                    // the listener already advanced the discovery generation,
                    // and force_reconnect drops retained intent (it can never
                    // replay stale activity), so resetting now only clears
                    // stale backoff. rebuild no-ops while awaiting; the fresh
                    // snapshot for the new generation rebuilds current state.
                    self.publisher.force_reconnect(now_ms());
                    self.state.log(
                        LogLevel::Info,
                        "power",
                        "resumed from sleep; reconnecting Discord IPC",
                    );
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
                    self.sync_policy(correction);
                    if self.state.clear_request_is_current(token) {
                        self.publish_clear_at(cause, requested_at, now_ms());
                        self.state.finish_clear_request(token);
                    }
                }
                Ok(EngineMsg::RevokeConsent) => {
                    // Consent revocation: clear on the still-live transport
                    // before the disarm commit (queued behind this message)
                    // clamps the mode to Mock. Revocation is a safety
                    // clear, so it bypasses the cosmetic rate gap.
                    self.sync_policy(correction);
                    let now = now_ms();
                    self.publish_clear_at(ClearCause::Revocation, now, now);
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
            let delivery_changed = self.publish_status();
            // Debounced recap flush (60s inside the store): the common
            // case performs no file I/O at all.
            if let Err(error) = self.state.flush_recap_if_due() {
                self.state.log(
                    LogLevel::Warn,
                    "recap",
                    &format!("recap flush failed: {error}"),
                );
            }
            if delivery_changed && !self.state.is_window_hidden() {
                // A delivery-state transition (queued/rate-limited flushed,
                // acknowledged identity changed) must reach the frontend
                // immediately, not up to 500 ms later with the debounce.
                self.state.emit_state();
                let summary = self.state.tray_summary();
                if self.last_tray_summary.as_deref() != Some(&summary) {
                    self.last_tray_summary = Some(summary);
                    crate::tray::post_sync(&self.state.app_handle());
                }
                last_emit = Instant::now();
            } else if last_emit.elapsed() >= Duration::from_millis(500) {
                self.state.emit_state();
                let summary = self.state.tray_summary();
                if self.last_tray_summary.as_deref() != Some(&summary) {
                    self.last_tray_summary = Some(summary);
                    crate::tray::post_sync(&self.state.app_handle());
                }
                last_emit = Instant::now();
            }
        }

        // Guaranteed recap flush on clean shutdown (no-op when clean).
        if let Err(error) = self.state.flush_recap() {
            self.state.log(
                LogLevel::Warn,
                "recap",
                &format!("recap flush on shutdown failed: {error}"),
            );
        }
        self.state
            .log(LogLevel::Info, "app", "SIGNAL engine shutting down");
        let clear = self.state.config().discord.clear_on_exit
            || self.state.last_clear_requested_at().is_some();
        let outcome = self.publisher.shutdown(clear, now_ms());
        let _ = self.publish_status();
        self.state.log(
            if outcome == ShutdownClear::Unconfirmed {
                LogLevel::Warn
            } else {
                LogLevel::Info
            },
            "app",
            &format!("engine transport stopped; shutdown clear={outcome:?}"),
        );
        outcome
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
        let (config, current) = self.state.config_with_revision();
        self.revocation_clear |= needs_revocation_clear(&self.config, &config);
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
        let previous_mode = self.config.discord.mode;
        let mode_changed = config.discord.mode != self.config.discord.mode;
        let app_id_changed = config.discord.app_id != self.config.discord.app_id;
        let mut config = config;
        // Publication capability is a build boundary, not a preference.
        config.discord.mode = signal_core::capabilities::effective_transport(config.discord.mode);
        self.config = config;
        self.revision = revision;
        self.registry = Registry::build(&self.config);
        if let Ok(mut watched) = self.watched.write() {
            *watched = watched_names(&self.registry);
        }
        self.publisher.set_reconnect(&self.config.reconnect);
        let mode = self.config.discord.mode;
        let now = now_ms();
        // Consent revocation / competing-publisher disarm / an explicit
        // Live -> Mock switch all land here: clear SIGNAL's own activity
        // on the still-live transport BEFORE set_mode shuts the pipe
        // down. Clearing afterwards would strand the request in Mock
        // mode, where a live clear can never be acknowledged.
        clear_revocation_before_mock_switch(
            &mut self.publisher,
            previous_mode,
            mode,
            now,
            revision,
        );
        let switched = self.publisher.transport_mut().set_mode(mode, now);
        if (switched || mode_changed || app_id_changed) && !self.awaiting_discovery() {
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
        let generation = self.state.discovery_generation();
        if self.discovery.awaiting(generation) {
            return;
        }
        if let Some(snapshot) = self.discovery.take_current(generation) {
            let now = now_ms().max(1);
            self.apply_discovery(&snapshot, now);
            self.discovery.snapshot = Some(snapshot);
        } else if self.state.is_paused() {
            self.publish_clear(ClearCause::Policy);
        }
    }

    fn awaiting_discovery(&self) -> bool {
        self.discovery.awaiting(self.state.discovery_generation())
    }

    fn drive_tick(&mut self, now: i64) {
        if self.suspended
            || self.awaiting_discovery()
            || self.state.last_clear_requested_at().is_some()
        {
            return;
        }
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
        if cause != ClearCause::User && self.state.last_clear_requested_at().is_some() {
            return;
        }
        let now = now_ms();
        self.publish_clear_at(cause, now, now);
    }

    fn publish_clear_at(&mut self, cause: ClearCause, requested_at: i64, now: i64) {
        self.publisher
            .clear_at(cause, requested_at, now, self.revision);
    }

    /// Credits whole elapsed seconds to the app that was selected at the
    /// previous snapshot, split across local midnights. No credit accrues
    /// while suspended, gaps beyond the cap (sleep, stalls) are dropped,
    /// and credit only ever applies to the previously selected app — the
    /// current selection becomes the baseline for the next interval.
    fn accumulate_recap(&mut self, now: i64, active: Option<(String, String)>) {
        let previous_at = self.recap_last_at_ms;
        let previous_app = self.recap_last_app.clone();
        // Default: restart the baseline at `now` (no credit). It only moves
        // to `end` when whole seconds were credited to the previous app,
        // or stays at `start` when less than one whole second elapsed, so
        // sub-second remainders are never lost between rapid snapshots.
        let mut baseline = now;
        if !self.suspended {
            if let (Some(start), Some((app_id, label))) = (previous_at, &previous_app) {
                let elapsed_ms = now.saturating_sub(start);
                if (1..=RECAP_MAX_CREDIT_GAP_MS).contains(&elapsed_ms) {
                    let whole_seconds = elapsed_ms / 1_000;
                    if whole_seconds > 0 {
                        let end = start + whole_seconds * 1_000;
                        let offset = crate::recap::local_utc_offset_seconds();
                        for (date, seconds) in
                            crate::recap::split_interval_seconds(start, end, offset)
                        {
                            self.state.recap_add(&date, app_id, label, seconds);
                        }
                        baseline = end;
                    } else {
                        baseline = start;
                    }
                }
            }
        }
        if active.is_some() && active == previous_app && !self.suspended {
            self.recap_last_at_ms = Some(baseline);
        } else {
            // App switched, tracking stopped/started, or suspended: never
            // credit an interval to an app not selected during it, and do
            // not carry a remainder across apps.
            self.recap_last_at_ms = Some(now);
        }
        self.recap_last_app = active;
    }

    fn apply_discovery(&mut self, snapshot: &DiscoverySnapshot, now: i64) {
        let by_pid = snapshot.process_index();
        let (groups, mut foreground_profile, amwin_running) =
            snapshot.group_with_index(&self.registry, &by_pid);
        let observed_at = snapshot.taken_at_ms.max(1);
        let own_pid_early = std::process::id();
        let observed_early = signal_core::universal::running_apps_with_index(
            snapshot,
            &self.registry,
            own_pid_early,
            self.config.discovery.max_running_apps as usize,
            &by_pid,
        );
        // Smart Auto: eligible observed apps with no configured rule get a
        // transient synthetic profile so they can be tracked and selected
        // like any rule, at the lowest configured priority tier. Registry
        // profiles always resolve first; synthetics only fill the gap.
        let synthetic_profiles =
            synthetic_profiles(&observed_early, self.config.auto_show_mode);
        let synthetic_by_key: BTreeMap<String, String> = synthetic_profiles
            .iter()
            .filter_map(|profile| {
                profile
                    .app_key
                    .as_ref()
                    .map(|key| (key.clone(), profile.id.clone()))
            })
            .collect();
        let mut all_groups = groups.clone();
        if !synthetic_profiles.is_empty() {
            if foreground_profile.is_none() {
                foreground_profile =
                    synthetic_foreground_id(snapshot, &by_pid, &synthetic_by_key, own_pid_early);
            }
            all_groups.extend(synthetic_groups(
                snapshot,
                &by_pid,
                &synthetic_by_key,
                own_pid_early,
            ));
        }
        let expired = self.tracker.update(&all_groups, observed_at);
        for profile_id in expired {
            self.state.log(
                LogLevel::Debug,
                "session",
                &format!("session ended: {profile_id}"),
            );
        }

        let own_pid = std::process::id();
        // Frozen V1 cannot adopt the publisher lease mutex; observation
        // only feeds `owns_runtime` withholding (see lifecycle). This
        // snapshot is also the first confirmed observation that gates
        // unattended auto-arm (startup-race protection).
        self.state
            .note_competing_publisher(crate::lifecycle::competing_v1_publisher_present(
                &snapshot.processes,
                own_pid,
                self.own_exe_path.as_deref(),
            ));
        if self.state.evaluate_automatic_connection_intent()
            == crate::lifecycle::ConnectionIntent::Eligible
            && !self.state.is_live_armed()
        {
            match self.state.enable_live_session() {
                Ok(_) => self.state.log(
                    LogLevel::Info,
                    "discord",
                    "automatic live publication armed (durable consent)",
                ),
                Err(issues) => self.state.log(
                    LogLevel::Warn,
                    "discord",
                    &format!("automatic live arm withheld ({} issue(s))", issues.len()),
                ),
            }
        } else if self.state.is_live_armed() && self.state.competing_publisher_detected() {
            let _ = self.state.disarm_live_session_for_competing_publisher();
        }
        let mut observed = observed_early;
        // Align configured running apps to the single authoritative SessionTracker
        // anchor so the running list, detected profiles, and published Discord
        // payload always agree on the exact session start timestamp.
        for app in &mut observed {
            if let Some(profile_id) = app.profile_id.as_deref() {
                if let Some(session) = self.tracker.get(profile_id) {
                    app.session_start_ms = Some(session.start_ms);
                }
            } else if let Some(synthetic_id) = synthetic_by_key.get(&app.key) {
                if let Some(session) = self.tracker.get(synthetic_id) {
                    app.session_start_ms = Some(session.start_ms);
                }
            }
        }
        self.state
            .note_observations(observed.iter().map(|app| crate::state::AppObservation {
                key: app.key.clone(),
                display_name: app.display_name.clone(),
                exe_name: app.exe_name.clone(),
                exe_path: app.exe_path.clone(),
                company: app.company.clone(),
                package_family: app.package_family.clone(),
            }));
        let running = if self.config.discovery.show_running_apps {
            observed
        } else {
            Vec::new()
        };
        let external_foreground = if snapshot.foreground_pid == Some(own_pid) {
            self.last_foreground_profile.clone()
        } else {
            self.last_foreground_profile = foreground_profile.clone();
            foreground_profile
        };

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

        // Canonical idle gate: driven only by the measured snapshot idle
        // duration. A missing/failed probe records zero idle ms and never
        // pauses. Past the threshold presence clears cleanly and the first
        // snapshot after input returns clears the gate.
        let idle = self
            .config
            .idle_detection
            .is_active_ms(snapshot.idle_ms);
        let paused = self.state.is_paused();

        let mut candidates = publication_candidates(&groups, &self.tracker, &self.registry);
        candidates.extend(synthetic_candidates(&synthetic_profiles, &self.tracker));

        let decision = self.arbiter.evaluate(&ArbitrationInput {
            now_ms: observed_at,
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

        let handoff_pending = self.state.last_clear_requested_at().is_some();
        if self.revocation_clear && !handoff_pending {
            self.publish_clear(ClearCause::Revocation);
            self.revocation_clear = false;
        }

        let mut presence: Option<PresenceSnapshot> = None;
        // Carried into the atomic connection sync below so the emitted
        // snapshot keeps the actionable error instead of a stale connection.
        let mut presence_connection_error: Option<String> = None;
        if paused || handoff_pending {
            // The in-memory inhibit is authoritative: never build or publish
            // activity while it is set, even if an older config arrived later.
            self.publish_clear(ClearCause::Policy);
        } else if let Some(profile_id) = decision.profile_id.as_deref() {
            let profile_opt = self
                .registry
                .get(profile_id)
                .or_else(|| synthetic_profiles.iter().find(|p| p.id == profile_id));
            if let (Some(profile), Some(session)) =
                (profile_opt, self.tracker.get(profile_id))
            {
                let real_app_id = self.config.discord_app_id_for(profile_id);
                let metadata = bridge_metadata.get(profile_id);
                // Re-evaluated on every snapshot (the monitor ticks while
                // steady), so switching files/projects inside the same
                // foreground app yields a fresh capture each time. The
                // title stays in this transient local only: it is passed
                // to the builder and dropped, never stored in
                // `EngineLoop`/`AppState` and never logged at any level.
                // Changed extracted context changes the built activity,
                // which `last_presence`/`Publisher` already diff against
                // the previous publish (identical activities dedupe).
                let captured_title = capture_opt_in_window_title(
                    &self.config.privacy,
                    profile_id,
                    external_foreground.as_deref(),
                    snapshot.foreground_pid,
                    own_pid,
                    crate::platform::window_enum::capture_window_title_for_pid,
                );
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
                    window_title: captured_title.as_deref(),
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
                            presence_connection_error = Some(
                                "Add a Discord application ID to publish presence".to_string(),
                            );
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

        // Local recap: only a built presence counts as actively tracking.
        // Paused, idle (legacy or Smart AFK), suspended and no-selection
        // ticks all yield `None` here and accrue nothing.
        let recap_active = presence
            .as_ref()
            .map(|snapshot| (snapshot.profile_id.clone(), snapshot.display_name.clone()));
        self.accumulate_recap(now, recap_active);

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
        // Sync the connection from the same publisher snapshot that just
        // decided this presence (queued/rate-limited/pending included), in
        // the same dashboard update below. The frontend therefore never
        // receives a new presence paired with a stale, delivered-looking
        // connection.
        let publisher_status = self.publisher.status();
        let mut connection = self.build_connection(&publisher_status);
        if let Some(error) = presence_connection_error {
            connection.last_error = Some(error);
        }
        let last_sent_at = publisher_status.last_sent_at;
        let applied = self
            .state
            .update_dashboard_at_revision(self.revision, |dashboard| {
                dashboard.running = running;
                dashboard.presence = presence.clone();
                dashboard.connection = connection;
                dashboard.detected = detected;
                dashboard.selection = selection.clone();
                dashboard.environment.discord_detected = discord_running;
                dashboard.environment.amwin_detected = amwin_running;
                dashboard.timestamps = Timestamps {
                    last_detection_at: Some(snapshot.taken_at_ms),
                    last_update_at: last_sent_at,
                };
            });
        if applied {
            self.last_presence = presence;
        }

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
                app_key: profile.app_key.clone(),
                source: profile.source,
            });
        }
        detected
    }

    /// Builds the dashboard connection from one publisher snapshot. Shared
    /// by `publish_status` and the atomic presence sync in `apply_discovery`
    /// so both paths report identical delivery state. The publisher owns the
    /// authoritative clear request; the local timestamp is only a handoff
    /// for the short interval between the click and the engine accepting it.
    fn build_connection(&self, status: &PublisherStatus) -> ConnectionInfo {
        build_connection_info(
            status,
            self.config.discord.mode,
            signal_core::config::is_valid_app_id(self.config.discord.effective_app_id()),
            self.awaiting_discovery() || self.state.publication_pending(),
            self.state.last_clear_requested_at(),
        )
    }

    /// Syncs the publisher status into the dashboard. Returns true when a
    /// delivery-state field transitioned, so the caller can emit immediately
    /// instead of waiting for the periodic debounce.
    fn publish_status(&mut self) -> bool {
        let status = self.publisher.status();
        // Only mark the revision settled when the transport has nothing
        // outstanding. The dirty check is authoritative; a policy race forces a
        // corrective publication first.
        if !status.publication_pending
            && !self.state.publication_dirty()
            && !self.awaiting_discovery()
            && self.state.last_clear_requested_at().is_none()
        {
            self.state.mark_publication_settled(self.revision);
        }
        let connection = self.build_connection(&status);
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
        let mut transition = false;
        let applied = self
            .state
            .update_dashboard_at_revision(self.revision, |dashboard| {
                transition = delivery_state_changed(&dashboard.connection, &connection);
                dashboard.connection = connection;
                dashboard.timestamps.last_update_at = last_sent_at;
            });
        applied && transition
    }
}

/// Builds one dashboard `ConnectionInfo` from one publisher status snapshot.
/// `other_pending` covers everything outside the publisher that still marks
/// the revision unreconciled (awaiting a fresh discovery snapshot or a
/// publication-gate pending flag); `clear_requested_at` is the local clear
/// handoff timestamp, when a click is newer than the transport snapshot.
fn build_connection_info(
    status: &PublisherStatus,
    mode: TransportMode,
    app_id_configured: bool,
    other_pending: bool,
    clear_requested_at: Option<i64>,
) -> ConnectionInfo {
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
    let mut connection = ConnectionInfo {
        state,
        mode,
        app_id_configured,
        connected_app_id: status.connected_app_id.clone(),
        last_error: status.last_error.clone(),
        next_attempt_at: status.next_attempt_at,
        queued: status.queued,
        rate_limited: status.rate_limited,
        reconnect_attempt: status.reconnect_attempt,
        last_sent_at: status.last_sent_at,
        clear_pending: status.clear_pending,
        clear_unconfirmed: status.clear_unconfirmed,
        clear_requested_at: status.clear_requested_at,
        clear_ack_at: status.clear_ack_at,
        clear_noop_at: status.clear_noop_at,
        publication_pending: status.publication_pending || other_pending,
        dynamic_name: status.dynamic_name,
        last_acked_name: status.last_acked_name.clone(),
    };
    if let Some(at) = clear_requested_at {
        connection.clear_requested_at = connection.clear_requested_at.max(Some(at));
        connection.clear_pending = true;
        connection.clear_unconfirmed = false;
    }
    connection.publication_pending |= connection.clear_pending;
    connection
}

/// True when any delivery-visible connection field changed, so the new
/// snapshot must be emitted immediately rather than on the 500 ms debounce.
fn delivery_state_changed(previous: &ConnectionInfo, next: &ConnectionInfo) -> bool {
    previous.queued != next.queued
        || previous.rate_limited != next.rate_limited
        || previous.publication_pending != next.publication_pending
        || previous.last_sent_at != next.last_sent_at
        || previous.state != next.state
        || previous.last_acked_name != next.last_acked_name
}

/// Opt-in gate for foreground window-title capture.
///
/// Returns `None` *without invoking `capture_fn`* unless every condition
/// holds: rich context is enabled, at least one granular context flag is
/// enabled, the selected profile is the external foreground app, and the
/// foreground PID is present and not SIGNAL's own PID. Only then is
/// `capture_fn(foreground_pid)` invoked (exactly once). The returned title
/// is transient caller-owned data: this helper never stores or logs it.
fn capture_opt_in_window_title<F>(
    privacy: &PrivacyConfig,
    selected_profile_id: &str,
    external_foreground: Option<&str>,
    foreground_pid: Option<u32>,
    own_pid: u32,
    capture_fn: F,
) -> Option<String>
where
    F: FnOnce(u32) -> Option<String>,
{
    if !privacy.rich_context_enabled || !privacy.to_context_privacy().any_enabled() {
        return None;
    }
    if external_foreground != Some(selected_profile_id) {
        return None;
    }
    let foreground_pid = foreground_pid?;
    if foreground_pid == own_pid {
        return None;
    }
    capture_fn(foreground_pid)
}

fn publication_inputs_changed(previous: &Config, next: &Config) -> bool {
    previous.discord != next.discord
        || previous.auto_show_mode != next.auto_show_mode
        || previous.smart_auto_include_browsers != next.smart_auto_include_browsers
        || previous.auto_show_overrides != next.auto_show_overrides
        || previous.selection != next.selection
        || previous.idle_detection != next.idle_detection
        || previous.privacy != next.privacy
        || previous.compatibility != next.compatibility
        || previous.profile_overrides != next.profile_overrides
        || previous.custom_profiles != next.custom_profiles
        || previous.universal_apps != next.universal_apps
}

/// Sends the revocation clear on the still-live transport when a config
/// commit transitions Live -> Mock, before the transport switch shuts the
/// pipe down. Runs under the commit's current revision so the publication
/// permit is acquired and `SET_ACTIVITY(null)` actually reaches Discord;
/// a clear attempted after the switch could only strand a pending
/// "Retry clear" in Mock mode. Any other transition leaves the publisher
/// untouched (a Mock -> Live switch clears mock truth through the
/// publisher's own transport-boundary rules).
fn clear_revocation_before_mock_switch<T: signal_core::discord::mock::DiscordTransport>(
    publisher: &mut Publisher<T>,
    previous_mode: TransportMode,
    next_mode: TransportMode,
    now_ms: i64,
    revision: u64,
) {
    if previous_mode == TransportMode::Live && next_mode == TransportMode::Mock {
        publisher.clear_at(ClearCause::Revocation, now_ms, now_ms, revision);
    }
}

fn needs_revocation_clear(previous: &Config, next: &Config) -> bool {
    previous
        .universal_apps
        .iter()
        .filter(|app| app.enabled)
        .any(|app| {
            !next
                .universal_app(&app.key)
                .is_some_and(|rule| rule.enabled)
        })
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

fn publication_candidates(
    observed: &[ProfileProcesses],
    tracker: &SessionTracker,
    registry: &Registry,
) -> Vec<Candidate> {
    observed
        .iter()
        .filter_map(|group| {
            let profile = registry
                .get(&group.profile_id)
                .filter(|profile| profile.enabled)?;
            let session = tracker.get(&group.profile_id)?;
            Some(Candidate {
                profile_id: profile.id.clone(),
                category: profile.category,
                priority: profile.priority,
                session_start_ms: session.start_ms,
                has_window: group.has_window,
            })
        })
        .collect()
}

/// Priority for Smart Auto synthetic profiles: the same tier as a newly
/// added universal rule, far below built-in agents/editors, so any
/// configured application wins priority arbitration over an auto-shown one.
const SYNTHETIC_PRIORITY: i32 = 10;

/// Stable transient profile id for a Smart Auto synthetic profile. The
/// `auto-` prefix keeps it distinct from user-rule ids (`u-…`) derived from
/// the same canonical key, so a disabled universal rule for the same app
/// can never shadow (or be shadowed by) the synthetic profile.
fn synthetic_profile_id_for_key(key: &str) -> String {
    format!(
        "auto-{:016x}",
        signal_core::identity::fnv1a64(key.as_bytes())
    )
}

/// Builds transient profiles for Smart-eligible observed apps that have no
/// configured rule. Empty outside Smart mode; the running-app derivation
/// already resolved policy, so only unconfigured-but-enabled apps qualify.
fn synthetic_profiles(observed: &[RunningApp], mode: AutoShowMode) -> Vec<ResolvedProfile> {
    if mode != AutoShowMode::Smart {
        return Vec::new();
    }
    observed
        .iter()
        .filter(|app| !app.configured && app.enabled)
        .map(|app| ResolvedProfile {
            id: synthetic_profile_id_for_key(&app.key),
            display_name: app.display_name.clone(),
            category: if signal_core::auto_show::is_browser_exe(&app.exe_name) {
                Category::Browser
            } else {
                app.category
            },
            process_names: vec![app.exe_name.to_ascii_lowercase()],
            path_contains: Vec::new(),
            exclude_path_contains: Vec::new(),
            capability: CapabilityLevel::L1,
            adapter: signal_core::model::AdapterKind::ProcessOnly,
            bridge_supported: false,
            builtin: false,
            enabled: true,
            priority: SYNTHETIC_PRIORITY,
            activity_label: "In use".to_string(),
            discord_app_id: None,
            details_template: None,
            state_template: None,
            show_session_timer: true,
            artwork: signal_core::config::ArtworkConfig::default(),
            icon_url: None,
            buttons: Vec::new(),
            recommended_artwork_key: None,
            bridge_enabled: false,
            app_key: Some(app.key.clone()),
            source: signal_core::identity::AppSource::Universal,
            package_family: app.package_family.clone(),
            company: if app.company.is_empty() {
                None
            } else {
                Some(app.company.clone())
            },
        })
        .collect()
}

/// Groups anchored processes by synthetic profile using the same root
/// resolution as the running-app derivation.
fn synthetic_groups(
    snapshot: &DiscoverySnapshot,
    by_pid: &BTreeMap<u32, &signal_core::discovery::ProcessEntry>,
    synthetic_by_key: &BTreeMap<String, String>,
    own_pid: u32,
) -> Vec<ProfileProcesses> {
    let mut grouped: BTreeMap<String, Vec<ProcessIdentity>> = BTreeMap::new();
    for process in &snapshot.processes {
        if process.pid == own_pid {
            continue;
        }
        let is_anchor = process.has_window || snapshot.foreground_pid == Some(process.pid);
        if !is_anchor {
            continue;
        }
        if signal_core::identity::is_system_process(&process.exe_name)
            && !signal_core::identity::is_helper_process(&process.exe_name)
        {
            continue;
        }
        let Some(root) = resolve_root(process.pid, by_pid) else {
            continue;
        };
        let key = canonical_key(
            &root.exe_name,
            &root.company,
            root.package_family.as_deref(),
        );
        let Some(profile_id) = synthetic_by_key.get(&key) else {
            continue;
        };
        grouped
            .entry(profile_id.clone())
            .or_default()
            .push(ProcessIdentity {
                pid: process.pid,
                start_ms: process.start_ms,
            });
    }
    grouped
        .into_iter()
        .map(|(profile_id, mut processes)| {
            processes.sort();
            processes.dedup();
            ProfileProcesses {
                profile_id,
                processes,
                // Synthetic groups only form from windowed/foreground anchors.
                has_window: true,
            }
        })
        .collect()
}

/// Resolves the foreground process to a synthetic profile id via its root
/// application's canonical key, when the foreground app auto-shows.
fn synthetic_foreground_id(
    snapshot: &DiscoverySnapshot,
    by_pid: &BTreeMap<u32, &signal_core::discovery::ProcessEntry>,
    synthetic_by_key: &BTreeMap<String, String>,
    own_pid: u32,
) -> Option<String> {
    let pid = snapshot.foreground_pid.filter(|pid| *pid != own_pid)?;
    let root = resolve_root(pid, by_pid)?;
    let key = canonical_key(
        &root.exe_name,
        &root.company,
        root.package_family.as_deref(),
    );
    synthetic_by_key.get(&key).cloned()
}

/// Arbitration candidates for synthetic profiles with a live session.
fn synthetic_candidates(
    profiles: &[ResolvedProfile],
    tracker: &SessionTracker,
) -> Vec<Candidate> {
    profiles
        .iter()
        .filter_map(|profile| {
            let session = tracker.get(&profile.id)?;
            Some(Candidate {
                profile_id: profile.id.clone(),
                category: profile.category,
                priority: profile.priority,
                session_start_ms: session.start_ms,
                // Synthetic Smart Auto profiles only come from
                // windowed/foreground RunningApp observations.
                has_window: true,
            })
        })
        .collect()
}

/// Watched exe names handed to the discovery scan. Besides exact names,
/// path-constrained profiles also emit a `*`-prefixed alias and every
/// built-in contributes `stem:`-prefixed Stage-2 normalized stems (see
/// `platform::process::WatchedSelection`), so windowless/cloaked
/// channel/version variants are opened and tracked even when they own no
/// window and are not in the foreground.
fn watched_names(registry: &Registry) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for profile in registry.all() {
        let constrained = profile.package_family.is_some()
            || !profile.path_contains.is_empty()
            || !profile.exclude_path_contains.is_empty();
        for name in &profile.process_names {
            let lower = name.to_ascii_lowercase();
            if constrained {
                names.insert(format!(
                    "{}{lower}",
                    crate::platform::process::WATCHED_CONSTRAINED_PREFIX
                ));
            }
            names.insert(lower);
        }
    }
    for stem in registry.stage2_stems() {
        names.insert(format!(
            "{}{stem}",
            crate::platform::process::WATCHED_STEM_PREFIX
        ));
    }
    names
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

pub(crate) fn integration_label(profile: &ResolvedProfile) -> &'static str {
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
        let (entered, receiving) = std::sync::mpsc::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let (finished, settled) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            entered.send(()).unwrap();
            blocked.recv().unwrap();
            finished.send(()).unwrap();
        });
        receiving.recv_timeout(Duration::from_secs(1)).unwrap();
        let started = Instant::now();
        let result = join_with_timeout(handle, Duration::ZERO);
        release.send(()).unwrap();
        settled.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(result.is_none());
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn finished_worker_is_joined() {
        let handle = std::thread::spawn(|| ShutdownClear::Acknowledged);
        assert_eq!(
            join_with_timeout(handle, Duration::from_secs(2)),
            Some(ShutdownClear::Acknowledged)
        );
    }

    #[test]
    fn a_panicked_worker_has_no_clear_outcome() {
        let handle = std::thread::spawn(|| panic!("synthetic shutdown failure"));
        assert_eq!(
            join_with_timeout(handle, Duration::from_secs(2)),
            None::<()>
        );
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

    fn rich_context_privacy() -> PrivacyConfig {
        PrivacyConfig {
            rich_context_enabled: true,
            show_project_name: true,
            show_file_name: true,
            show_activity_detail: true,
            ..Default::default()
        }
    }

    #[test]
    fn opt_in_title_capture_never_invokes_capture_when_gates_fail() {
        use std::cell::Cell;

        const OWN_PID: u32 = 999;
        const FOREGROUND_PID: u32 = 4242;

        // Master switch off (granular flags on must not matter).
        let calls = Cell::new(0usize);
        let mut privacy = rich_context_privacy();
        privacy.rich_context_enabled = false;
        let result = capture_opt_in_window_title(
            &privacy,
            "vscode",
            Some("vscode"),
            Some(FOREGROUND_PID),
            OWN_PID,
            |_pid| {
                calls.set(calls.get() + 1);
                Some("must not be captured".to_string())
            },
        );
        assert_eq!(result, None);
        assert_eq!(calls.get(), 0, "rich_context_enabled=false must not capture");

        // Master switch on, but every granular sub-flag off.
        let calls = Cell::new(0usize);
        let mut privacy = rich_context_privacy();
        privacy.show_project_name = false;
        privacy.show_file_name = false;
        privacy.show_activity_detail = false;
        let result = capture_opt_in_window_title(
            &privacy,
            "vscode",
            Some("vscode"),
            Some(FOREGROUND_PID),
            OWN_PID,
            |_pid| {
                calls.set(calls.get() + 1);
                Some("must not be captured".to_string())
            },
        );
        assert_eq!(result, None);
        assert_eq!(calls.get(), 0, "no granular flag enabled must not capture");

        // Foreground is SIGNAL itself.
        let calls = Cell::new(0usize);
        let result = capture_opt_in_window_title(
            &rich_context_privacy(),
            "vscode",
            Some("vscode"),
            Some(OWN_PID),
            OWN_PID,
            |_pid| {
                calls.set(calls.get() + 1);
                Some("must not be captured".to_string())
            },
        );
        assert_eq!(result, None);
        assert_eq!(calls.get(), 0, "own PID must not capture");

        // Selected profile is not the external foreground app.
        let calls = Cell::new(0usize);
        let result = capture_opt_in_window_title(
            &rich_context_privacy(),
            "vscode",
            Some("blender"),
            Some(FOREGROUND_PID),
            OWN_PID,
            |_pid| {
                calls.set(calls.get() + 1);
                Some("must not be captured".to_string())
            },
        );
        assert_eq!(result, None);
        assert_eq!(calls.get(), 0, "non-foreground selection must not capture");

        // No foreground PID / no external foreground at all.
        for (foreground, pid) in [(Some("vscode"), None), (None, Some(FOREGROUND_PID))] {
            let calls = Cell::new(0usize);
            let result = capture_opt_in_window_title(
                &rich_context_privacy(),
                "vscode",
                foreground,
                pid,
                OWN_PID,
                |_pid| {
                    calls.set(calls.get() + 1);
                    Some("must not be captured".to_string())
                },
            );
            assert_eq!(result, None);
            assert_eq!(calls.get(), 0, "missing foreground must not capture");
        }
    }

    #[test]
    fn opt_in_title_capture_invokes_capture_once_when_all_gates_hold() {
        use std::cell::Cell;

        let calls = Cell::new(0usize);
        let seen_pid = Cell::new(0u32);
        let result = capture_opt_in_window_title(
            &rich_context_privacy(),
            "vscode",
            Some("vscode"),
            Some(4242),
            999,
            |pid| {
                calls.set(calls.get() + 1);
                seen_pid.set(pid);
                Some("main.rs - signal - Visual Studio Code".to_string())
            },
        );
        assert_eq!(calls.get(), 1);
        assert_eq!(seen_pid.get(), 4242);
        assert_eq!(
            result.as_deref(),
            Some("main.rs - signal - Visual Studio Code")
        );
    }

    #[test]
    fn same_app_title_change_reevaluates_each_snapshot_without_storing_titles() {
        use std::cell::Cell;

        // Staying in the same foreground app (same profile_id and
        // foreground_pid) across snapshots must re-evaluate the capture
        // every time: no caching keyed on the app identity.
        let calls = Cell::new(0usize);
        let first = capture_opt_in_window_title(
            &rich_context_privacy(),
            "vscode",
            Some("vscode"),
            Some(4242),
            999,
            |_pid| {
                calls.set(calls.get() + 1);
                Some("main.rs - signal - Visual Studio Code".to_string())
            },
        );
        let second = capture_opt_in_window_title(
            &rich_context_privacy(),
            "vscode",
            Some("vscode"),
            Some(4242),
            999,
            |_pid| {
                calls.set(calls.get() + 1);
                Some("lib.rs - signal - Visual Studio Code".to_string())
            },
        );
        assert_eq!(calls.get(), 2, "each snapshot re-invokes the capture");
        assert_ne!(
            first.as_deref(),
            second.as_deref(),
            "different titles in the same app must reach BuildInput distinctly"
        );
        assert_eq!(
            first.as_deref(),
            Some("main.rs - signal - Visual Studio Code")
        );
        assert_eq!(
            second.as_deref(),
            Some("lib.rs - signal - Visual Studio Code")
        );

        // Toggling the master switch or any granular flag is a publication
        // input change, so a privacy edit rebuilds under the new policy.
        let base = Config::default();
        for mutate in [
            (|next: &mut Config| next.privacy.rich_context_enabled = true) as fn(&mut Config),
            |next: &mut Config| next.privacy.show_project_name = true,
            |next: &mut Config| next.privacy.show_file_name = true,
            |next: &mut Config| next.privacy.show_activity_detail = true,
        ] {
            let mut next = base.clone();
            mutate(&mut next);
            assert!(publication_inputs_changed(&base, &next));
        }
        assert!(!publication_inputs_changed(&base, &base));

        // The `last_presence` timestamp-preservation predicate in
        // `apply_discovery` compares the built activity (never a stored
        // raw title): identical activities preserve the timestamp, while
        // a changed extracted context (here, changed details) does not,
        // so the new snapshot is published/emitted instead of deduped.
        let snapshot_with = |details: &str| PresenceSnapshot {
            profile_id: "vscode".to_string(),
            display_name: "Visual Studio Code".to_string(),
            category: Category::Development,
            capability: CapabilityLevel::L2,
            activity: signal_core::activity::Activity {
                details: Some(details.to_string()),
                ..Default::default()
            },
            discord_app_id: Some("123456789012345678".to_string()),
            source: SelectionSource::Foreground,
            session_start_ms: 1_000,
            updated_at_ms: 2_000,
            model: None,
            reasoning: None,
        };
        let preserves_timestamp = |previous: &PresenceSnapshot, next: &PresenceSnapshot| {
            previous.profile_id == next.profile_id
                && previous.display_name == next.display_name
                && previous.activity == next.activity
                && previous.discord_app_id == next.discord_app_id
                && previous.source == next.source
                && previous.capability == next.capability
        };
        let previous = snapshot_with("Editing main.rs");
        let unchanged = snapshot_with("Editing main.rs");
        let changed = snapshot_with("Editing lib.rs");
        assert!(preserves_timestamp(&previous, &unchanged));
        assert!(
            !preserves_timestamp(&previous, &changed),
            "a same-app context change must be detected as a new activity"
        );
    }

    #[test]
    fn shutdown_report_is_explicit_about_each_join() {
        let clean = ShutdownReport {
            clean: true,
            monitor_joined: true,
            engine_joined: true,
            clear: Some(ShutdownClear::Unconfirmed),
            elapsed_ms: 42,
        };
        assert!(clean.summary().contains("clean=true"));
        assert!(clean.summary().contains("clear=Some(Unconfirmed)"));
        let incomplete = ShutdownReport {
            clean: false,
            monitor_joined: true,
            engine_joined: false,
            clear: None,
            elapsed_ms: 4_000,
        };
        assert!(incomplete.summary().contains("engine_joined=false"));
        assert!(incomplete.summary().contains("clear=None"));
    }

    #[test]
    fn resume_cursor_rejects_replays_and_requires_fresh_current_generation() {
        let mut cursor = DiscoveryCursor::default();
        let acquired = DiscoverySnapshot {
            taken_at_ms: 4_000,
            ..Default::default()
        };
        let after_gap = DiscoverySnapshot {
            taken_at_ms: 20_000,
            ..Default::default()
        };
        assert_eq!(cursor.accept(0, 0, 1, acquired.clone()), Some(false));
        assert!(cursor.awaiting(1));
        assert!(cursor.take_current(1).is_none());
        assert_eq!(cursor.accept(1, 0, 2, acquired.clone()), None);
        assert_eq!(cursor.accept(1, 1, 3, after_gap.clone()), Some(true));
        assert!(!cursor.awaiting(1));
        let retained = cursor.take_current(1).unwrap();
        assert_eq!(retained.taken_at_ms, 20_000);
        cursor.snapshot = Some(retained);
        assert_eq!(cursor.accept(1, 1, 3, acquired.clone()), None);
        assert_eq!(cursor.take_current(1), Some(after_gap.clone()));
        assert_eq!(cursor.accept(1, 1, 4, after_gap.clone()), Some(false));
        assert_eq!(cursor.accept(2, 1, 8, after_gap.clone()), None);
        assert_eq!(cursor.accept(2, 2, 9, after_gap), Some(true));
    }

    #[test]
    fn gap_fixture_preserves_verified_anchor_and_withholds_revoked_pin() {
        use signal_core::discord::mock::MockTransport;
        use signal_core::discovery::ProcessEntry;

        let mut config = Config::default();
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 4_000,
            foreground_pid: Some(100),
            processes: vec![ProcessEntry {
                pid: 100,
                parent_pid: 1,
                exe_name: "OpenCode.exe".into(),
                exe_path: r"C:\Fixture\OpenCode.exe".into(),
                start_ms: 1_000,
                company: String::new(),
                product_name: String::new(),
                has_window: true,
                package_family: None,
                verified_package_process: false,
            }],
            ..Default::default()
        };
        let gate = crate::publication::PublicationGate::new();
        let mut publisher =
            Publisher::new(MockTransport::new(), 1, &config.reconnect, gate.clone());
        let mut cursor = DiscoveryCursor::default();
        let mut tracker = SessionTracker::default();
        let registry = Registry::build(&config);
        let (groups, _, _) = snapshot.group(&registry);
        assert_eq!(cursor.accept(0, 0, 1, snapshot.clone()), Some(false));
        tracker.update(&groups, 4_000);
        let anchor = tracker.get("opencode").unwrap().start_ms;
        let activity = signal_core::activity::Activity {
            details: Some("Synthetic OpenCode".into()),
            ..Default::default()
        };
        publisher.set_activity_at_revision(MOCK_APP_ID, Some(activity.clone()), 4_000, 0);
        publisher.set_activity_at_revision(
            MOCK_APP_ID,
            Some(signal_core::activity::Activity {
                details: Some("Revoked queued intent".into()),
                ..Default::default()
            }),
            4_001,
            0,
        );
        assert_eq!(publisher.transport_mut().sends.len(), 1);

        let generation = gate.advance_observation();
        let revision = gate.revision();
        assert_eq!(gate.observation_generation(), generation);
        assert!(cursor.awaiting(generation));
        assert_eq!(cursor.accept(1, 0, 2, snapshot.clone()), None);
        publisher.tick_at_revision(20_000, 0);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
        assert_eq!(cursor.accept(1, 1, 3, snapshot.clone()), Some(true));
        tracker.mark_resumed(20_000);
        publisher.force_reconnect(20_000);
        tracker.update(&groups, 20_000);
        assert_eq!(tracker.get("opencode").unwrap().start_ms, anchor);
        assert_eq!(
            publication_candidates(&groups, &tracker, &registry)[0].session_start_ms,
            anchor
        );
        tracker.update(&[], 21_000);
        assert!(tracker.get("opencode").is_some(), "anchor remains in grace");
        assert!(
            publication_candidates(&[], &tracker, &registry).is_empty(),
            "an absent process cannot satisfy a pin"
        );
        config.override_entry("opencode").enabled = Some(false);
        let registry = Registry::build(&config);
        assert!(publication_candidates(&groups, &tracker, &registry).is_empty());
        publisher.clear_at(ClearCause::Policy, 20_000, 20_000, revision);
        publisher.tick_at_revision(30_000, revision);
        assert_eq!(cursor.accept(1, 1, 3, snapshot), None);
        assert!(publisher
            .transport_mut()
            .sends
            .iter()
            .skip(1)
            .all(|(_, activity)| activity.is_none()));
    }

    fn running_app(key: &str, exe_name: &str, configured: bool, enabled: bool) -> RunningApp {
        RunningApp {
            key: key.to_string(),
            display_name: "Notepad".to_string(),
            exe_name: exe_name.to_string(),
            category: Category::Other,
            configured,
            enabled,
            profile_id: None,
            source: signal_core::identity::AppSource::Universal,
            window_count: 1,
            process_count: 1,
            foreground: false,
            session_start_ms: Some(1_000),
            package_family: None,
            identity: signal_core::identity::IdentityConfidence::BasenameOnly,
            exe_path: String::new(),
            company: String::new(),
        }
    }

    #[test]
    fn synthetic_profiles_only_cover_smart_eligible_unconfigured_apps() {
        let observed = vec![
            running_app("exe:notepad.exe", "notepad.exe", false, true),
            running_app("exe:chrome.exe", "chrome.exe", false, false),
            running_app("exe:code.exe", "Code.exe", true, true),
        ];
        assert!(
            synthetic_profiles(&observed, AutoShowMode::Manual).is_empty(),
            "manual mode never synthesizes profiles"
        );
        let profiles = synthetic_profiles(&observed, AutoShowMode::Smart);
        assert_eq!(profiles.len(), 1);
        let profile = &profiles[0];
        assert_eq!(profile.app_key.as_deref(), Some("exe:notepad.exe"));
        assert!(profile.enabled);
        assert!(!profile.builtin);
        assert!(profile.id.starts_with("auto-"));
        assert!(
            profile.priority < Registry::build(&Config::default()).get("opencode").unwrap().priority,
            "a configured coding agent must outrank an auto-shown app"
        );
        // Distinct from the universal-rule id namespace for the same key.
        assert_ne!(
            profile.id,
            signal_core::identity::profile_id_for_key("exe:notepad.exe")
        );
    }

    #[test]
    fn synthetic_groups_and_candidates_track_the_open_window() {
        use signal_core::discovery::ProcessEntry;

        let entry = |pid: u32, name: &str, start: i64| ProcessEntry {
            pid,
            parent_pid: 1,
            exe_name: name.to_string(),
            exe_path: format!(r"C:\Fixture\{name}"),
            start_ms: start,
            company: String::new(),
            product_name: String::new(),
            has_window: true,
            package_family: None,
            verified_package_process: false,
        };
        let snapshot = DiscoverySnapshot {
            processes: vec![
                entry(10, "notepad.exe", 1_000),
                entry(11, "notepad.exe", 1_100),
                entry(12, "chrome.exe", 1_200),
            ],
            foreground_pid: Some(11),
            ..Default::default()
        };
        let observed = vec![running_app("exe:notepad.exe", "notepad.exe", false, true)];
        let profiles = synthetic_profiles(&observed, AutoShowMode::Smart);
        let by_key: BTreeMap<String, String> = profiles
            .iter()
            .map(|profile| {
                (
                    profile.app_key.clone().unwrap(),
                    profile.id.clone(),
                )
            })
            .collect();
        let by_pid = snapshot.process_index();
        let groups =
            synthetic_groups(&snapshot, &by_pid, &by_key, std::process::id());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].profile_id, profiles[0].id);
        assert_eq!(groups[0].processes.len(), 2);
        assert_eq!(
            synthetic_foreground_id(&snapshot, &by_pid, &by_key, std::process::id()),
            Some(profiles[0].id.clone())
        );

        let mut tracker = SessionTracker::default();
        tracker.update(&groups, 5_000);
        let candidates = synthetic_candidates(&profiles, &tracker);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].profile_id, profiles[0].id);
        assert_eq!(candidates[0].session_start_ms, 1_000);
        assert_eq!(candidates[0].priority, SYNTHETIC_PRIORITY);
    }

    #[test]
    fn rate_limited_switch_syncs_connection_with_pending_presence_and_transition() {
        use signal_core::discord::mock::MockTransport;

        let config = Config::default();
        let gate = crate::publication::PublicationGate::new();
        let mut publisher =
            Publisher::new(MockTransport::new(), 4242, &config.reconnect, gate.clone());
        let named = |name: &str, details: &str| signal_core::activity::Activity {
            name: Some(name.to_string()),
            details: Some(details.to_string()),
            ..Default::default()
        };

        publisher.set_activity_at_revision(
            MOCK_APP_ID,
            Some(named("Claude Desktop", "AI chat")),
            0,
            gate.revision(),
        );
        let delivered =
            build_connection_info(&publisher.status(), TransportMode::Mock, true, false, None);
        assert_eq!(delivered.last_acked_name.as_deref(), Some("Claude Desktop"));
        assert!(!delivered.queued && !delivered.rate_limited && !delivered.publication_pending);

        // The pending OpenCode presence and its delivery flags come from the
        // same publisher snapshot, so pairing them in one dashboard update
        // can never present the new presence as already delivered.
        publisher.set_activity_at_revision(
            MOCK_APP_ID,
            Some(named("OpenCode", "AI coding agent")),
            1_000,
            gate.revision(),
        );
        let pending_status = publisher.status();
        assert!(pending_status.rate_limited);
        let pending =
            build_connection_info(&pending_status, TransportMode::Mock, true, false, None);
        assert!(pending.queued && pending.rate_limited && pending.publication_pending);
        assert_eq!(pending.last_acked_name.as_deref(), Some("Claude Desktop"));
        assert_eq!(pending.last_sent_at, delivered.last_sent_at);
        assert!(
            delivery_state_changed(&delivered, &pending),
            "the rate-limit transition must emit immediately"
        );

        // The rate-limited flush is also an immediate-emission transition.
        publisher.tick_at_revision(4_000, gate.revision());
        let flushed =
            build_connection_info(&publisher.status(), TransportMode::Mock, true, false, None);
        assert_eq!(flushed.last_acked_name.as_deref(), Some("OpenCode"));
        assert!(!flushed.queued && !flushed.rate_limited && !flushed.publication_pending);
        assert!(delivery_state_changed(&pending, &flushed));
        assert!(!delivery_state_changed(&flushed, &flushed));
    }

    #[test]
    fn live_to_mock_switch_clears_on_the_live_transport_before_switching() {
        use signal_core::discord::mock::{DiscordTransport, MockTransport};

        let config = Config::default();
        let gate = crate::publication::PublicationGate::new();
        let mut transport = MockTransport::new();
        // Emulate the live transport: its sends are real, not simulated.
        transport.simulated = false;
        let mut publisher =
            Publisher::new(transport, 4242, &config.reconnect, gate.clone());
        let activity = signal_core::activity::Activity {
            details: Some("Live presence".into()),
            ..Default::default()
        };
        publisher.set_activity_at_revision(MOCK_APP_ID, Some(activity), 0, gate.revision());
        assert_eq!(publisher.status().state, PublisherState::Ready);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
        assert!(publisher.transport_mut().sends[0].1.is_some());

        // Non-Live->Mock transitions must not emit a revocation clear.
        for (previous, next) in [
            (TransportMode::Mock, TransportMode::Live),
            (TransportMode::Mock, TransportMode::Mock),
            (TransportMode::Live, TransportMode::Live),
        ] {
            clear_revocation_before_mock_switch(
                &mut publisher,
                previous,
                next,
                50,
                gate.revision(),
            );
            assert_eq!(publisher.transport_mut().sends.len(), 1);
        }

        // Live -> Mock: the revocation clear goes out on the still-live
        // transport (immediately before the mode switch), so
        // SET_ACTIVITY(null) is acknowledged while the pipe is live.
        clear_revocation_before_mock_switch(
            &mut publisher,
            TransportMode::Live,
            TransportMode::Mock,
            100,
            gate.revision(),
        );
        let status = publisher.status();
        assert!(
            !status.clear_pending,
            "the live clear must be acked pre-switch"
        );
        assert!(!status.clear_unconfirmed);
        assert_eq!(status.clear_ack_at, Some(100));
        assert_eq!(publisher.transport_mut().sends.len(), 2);
        assert!(
            publisher.transport_mut().sends[1].1.is_none(),
            "the pre-switch frame must be the activity clear"
        );

        // Emulate AppTransport::set_mode(Mock) + the apply_config
        // force_reconnect, then the RevokeConsent handler's repeat clear:
        // nothing may be stranded as a pending clear in Mock mode and no
        // mock clear frame is sent.
        publisher.transport_mut().simulated = true;
        publisher.transport_mut().shutdown(100);
        publisher.force_reconnect(100);
        publisher.clear_at(ClearCause::Revocation, 200, 200, gate.revision());
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert!(!status.publication_pending);
        assert_eq!(publisher.transport_mut().sends.len(), 2);
    }

    #[test]
    fn watched_names_encode_stage2_stems_and_constrained_exes() {
        let registry = Registry::build(&Config::default());
        let watched = watched_names(&registry);
        // Exact names stay plain.
        assert!(watched.contains("opencode.exe"));
        assert!(watched.contains("gimp.exe"));
        // Stage-2 stems let windowless channel/version variants be opened.
        assert!(watched.contains("stem:opencode"));
        assert!(watched.contains("stem:gimp"));
        assert!(watched.contains("stem:t3-code"));
        // Path-constrained built-ins get the constrained alias; unconstrained
        // built-ins do not.
        assert!(watched.contains("*chatgpt.exe"));
        assert!(watched.contains("*claude.exe"));
        assert!(!watched.contains("*opencode.exe"));
        assert!(!watched.contains("*gimp.exe"));

        // A custom path-constrained profile is encoded the same way.
        let mut config = Config::default();
        config.custom_profiles.push(signal_core::config::CustomProfile {
            id: "my-tool".into(),
            display_name: "My Tool".into(),
            process_names: vec!["tool.exe".into()],
            path_contains: vec![r"\custom\tool".into()],
            ..Default::default()
        });
        let watched = watched_names(&Registry::build(&config));
        assert!(watched.contains("tool.exe"));
        assert!(watched.contains("*tool.exe"));
    }
}
