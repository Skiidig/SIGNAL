//! Desktop lifecycle decisions and single engine registration.

use std::sync::{mpsc::Sender, OnceLock};

use serde::Serialize;
use signal_core::config::is_valid_app_id;

use crate::state::EngineMsg;

pub(crate) fn register_engine(
    slot: &OnceLock<Sender<EngineMsg>>,
    sender: Sender<EngineMsg>,
) -> Result<(), String> {
    slot.set(sender)
        .map_err(|_| "The SIGNAL engine already owns this session.".into())
}

#[derive(Clone, Copy)]
pub(crate) enum WindowIntent {
    Launch,
    Close,
    Restore,
    Quit,
}

pub(crate) trait DesktopWindow {
    /// Show and focus the existing window.
    fn restore(&self);
    /// Lazily build a fresh window (same configuration and WebView data
    /// directory) when none currently exists. Implementations no-op into
    /// `restore` when a window is already live.
    fn recreate(&self);
    /// Destroy the window and its WebView so background RAM falls to the
    /// native core. The app, engine, and publisher keep running.
    fn destroy(&self);
    fn quit(&self);
    /// Whether a live window currently exists (ground truth, not a cached
    /// visible/hidden estimate).
    fn exists(&self) -> bool;
}

/// Outcome of a publisher-lease acquisition attempt on this platform.
pub(crate) enum PublisherLeaseOutcome<G> {
    /// This process exclusively owns the cross-version publisher runtime;
    /// the guard must be held for the process lifetime.
    Acquired(G),
    /// Another SIGNAL publisher already holds it (or it is unavailable on
    /// this platform). Live publication must be withheld.
    HeldByOther,
}

/// Platform-neutral cross-version publisher lease contract.
///
/// Exactly one SIGNAL publisher may own live publication at a time across
/// eligible V1/V2/V2.1 runs. Implementations live in `platform/`; this
/// trait carries no Windows types so a future port only swaps the adapter.
/// The guard must be held for the process lifetime and drops (or process
/// exit/crash) release the lease automatically.
pub(crate) trait PublisherLease {
    type Guard;

    fn try_acquire(&mut self) -> PublisherLeaseOutcome<Self::Guard>;
}

/// Unavailable publisher lease for non-Windows builds, mirroring the
/// `PreviewStartup` stub pattern: acquisition always withholds, so a
/// future port stays Mock/paused until a real adapter is written.
#[cfg(not(windows))]
pub(crate) struct UnavailablePublisherLease;

#[cfg(not(windows))]
pub(crate) struct UnavailablePublisherLeaseGuard;

#[cfg(not(windows))]
impl PublisherLease for UnavailablePublisherLease {
    type Guard = UnavailablePublisherLeaseGuard;

    fn try_acquire(&mut self) -> PublisherLeaseOutcome<Self::Guard> {
        PublisherLeaseOutcome::HeldByOther
    }
}

/// Effective runtime ownership: the lease is held by this process AND no
/// competing (frozen, mutex-less) V1 publisher was detected.
pub(crate) fn publisher_owns_runtime(lease_held: bool, competing_v1_detected: bool) -> bool {
    lease_held && !competing_v1_detected
}

/// Frozen V1 coexistence check. V1 predates the publisher lease mutex and
/// can never adopt it, so any other `signal.exe` process image (excluding
/// this process and images at this process's own path) counts as a
/// competing publisher. Detection is observation-only: nothing here may
/// signal, terminate, or clear the other publisher. V2/V2.1 preview
/// images (`signal-v21-*.exe`) arbitrate via the lease/instance mutexes
/// instead and are not counted here.
pub(crate) fn competing_v1_publisher_present(
    processes: &[signal_core::discovery::ProcessEntry],
    own_pid: u32,
    own_exe_path: Option<&str>,
) -> bool {
    fn same_path(a: &str, b: &str) -> bool {
        a.replace('\\', "/")
            .eq_ignore_ascii_case(&b.replace('\\', "/"))
    }
    processes.iter().any(|process| {
        process.pid != own_pid
            && process.exe_name.eq_ignore_ascii_case("signal.exe")
            && match own_exe_path {
                Some(own) => process.exe_path.is_empty() || !same_path(&process.exe_path, own),
                None => true,
            }
    })
}

pub(crate) fn dispatch_window(
    window: &impl DesktopWindow,
    intent: WindowIntent,
    has_restore_surface: bool,
    start_minimized: bool,
    close_to_tray: bool,
) {
    match intent {
        // Destroy (not hide) releases the WebView2 runtime; this is only
        // reachable with a verified restore surface (the tray), so the user
        // can always bring the dashboard back.
        WindowIntent::Launch if has_restore_surface && start_minimized => window.destroy(),
        WindowIntent::Close if has_restore_surface && close_to_tray => window.destroy(),
        WindowIntent::Launch | WindowIntent::Restore => {
            if window.exists() {
                window.restore()
            } else {
                window.recreate()
            }
        }
        WindowIntent::Close | WindowIntent::Quit => window.quit(),
    }
}

/// Windows power/session events, translated by the native listener into
/// platform-neutral actions. Raw `WM_*`/`PBT_*` values never leave `platform/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PowerEvent {
    Suspend,
    ResumeAutomatic,
    ResumeSuspend,
    QueryEndSession,
    EndSession { accepted: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PowerAction {
    /// Note the suspend; the engine pauses publication ticks until resume
    /// instead of churning retry loops against a dying session.
    NoteSuspend,
    /// Connection will be reset immediately, bypassing stale backoff timers.
    ReconnectAfterResume,
    /// Run the clean shutdown path (Discord presence clear, then exit).
    BeginCleanShutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PowerPhase {
    Awake,
    Suspended,
    Ending,
}

impl PowerPhase {
    /// Advances the phase and returns the action to perform, if any.
    /// Duplicate or out-of-order broadcasts are ignored: a second suspend
    /// does nothing, a resume after the session already ended does nothing,
    /// and a rejected end-session (`accepted == false`) changes nothing.
    /// A resume delivered while recorded `Awake` (suspend broadcast missed
    /// or never delivered) still reconnects, because `force_reconnect`
    /// drops retained intent and can never replay stale activity.
    ///
    /// Wake broadcasts arrive as `ResumeAutomatic` first and
    /// `ResumeSuspend` second. The automatic resume already reconnected and
    /// returned the phase to `Awake`, so the trailing `ResumeSuspend` is a
    /// duplicate follow-up: emitting a second reconnect would only burn
    /// Discord's connection budget. A `ResumeSuspend` observed while
    /// `Suspended` (automatic broadcast missed) still reconnects.
    pub(crate) fn transition(&mut self, event: PowerEvent) -> Option<PowerAction> {
        match (*self, event) {
            (PowerPhase::Ending, _) => None,
            (PowerPhase::Awake, PowerEvent::Suspend) => {
                *self = PowerPhase::Suspended;
                Some(PowerAction::NoteSuspend)
            }
            (PowerPhase::Suspended, PowerEvent::Suspend) => None,
            (PowerPhase::Awake, PowerEvent::ResumeSuspend) => None,
            (_, PowerEvent::ResumeAutomatic | PowerEvent::ResumeSuspend) => {
                *self = PowerPhase::Awake;
                Some(PowerAction::ReconnectAfterResume)
            }
            (_, PowerEvent::QueryEndSession) => {
                *self = PowerPhase::Ending;
                Some(PowerAction::BeginCleanShutdown)
            }
            (_, PowerEvent::EndSession { accepted: true }) => {
                *self = PowerPhase::Ending;
                Some(PowerAction::BeginCleanShutdown)
            }
            (_, PowerEvent::EndSession { accepted: false }) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ConnectionIntent {
    Off,
    Unavailable,
    Withheld,
    WaitingForObservation,
    Eligible,
}

/// A future authorized caller would supply the current consent and observation
/// revisions. The existing Publisher owns the injected transport and retries.
#[derive(Default)]
struct ConnectionReadiness<'a> {
    requested: bool,
    capable: bool,
    owns_runtime: bool,
    ready: bool,
    paused: bool,
    app_id: Option<&'a str>,
    consent: Option<(&'a str, u64)>,
    policy_revision: u64,
    approved_sample_revision: Option<u64>,
}

impl ConnectionReadiness<'_> {
    fn evaluate(&self) -> ConnectionIntent {
        if !self.requested {
            return ConnectionIntent::Off;
        }
        if !self.capable {
            return ConnectionIntent::Unavailable;
        }
        let Some(app_id) = self.app_id.filter(|id| is_valid_app_id(id)) else {
            return ConnectionIntent::Withheld;
        };
        if !self.owns_runtime
            || !self.ready
            || self.paused
            || self.consent != Some((app_id, self.policy_revision))
        {
            return ConnectionIntent::Withheld;
        }
        if self.approved_sample_revision != Some(self.policy_revision) {
            return ConnectionIntent::WaitingForObservation;
        }
        ConnectionIntent::Eligible
    }
}

/// Inputs for evaluating unattended automatic connection. All values are
/// supplied by the caller from real runtime state (capability, durable
/// consent, publisher lease, competing-publisher observation, pause).
#[derive(Clone, Copy)]
pub(crate) struct ConnectionReadinessInputs<'a> {
    pub requested: bool,
    pub capable: bool,
    pub owns_runtime: bool,
    pub ready: bool,
    pub paused: bool,
    pub app_id: Option<&'a str>,
    pub consent: Option<(&'a str, u64)>,
    pub policy_revision: u64,
    /// A first valid discovery snapshot has confirmed the competing-V1
    /// observation for the current policy revision. Until then the
    /// evaluation stays `WaitingForObservation`, which is what prevents
    /// arming before the startup race against a frozen V1 is resolved.
    pub observation_confirmed: bool,
}

pub(crate) fn evaluate_connection_readiness(
    inputs: ConnectionReadinessInputs<'_>,
) -> ConnectionIntent {
    ConnectionReadiness {
        requested: inputs.requested,
        capable: inputs.capable,
        owns_runtime: inputs.owns_runtime,
        ready: inputs.ready,
        paused: inputs.paused,
        app_id: inputs.app_id,
        consent: inputs.consent,
        policy_revision: inputs.policy_revision,
        approved_sample_revision: inputs
            .observation_confirmed
            .then_some(inputs.policy_revision),
    }
    .evaluate()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::mpsc::channel;

    #[test]
    fn duplicate_activation_keeps_the_first_sender() {
        let slot = OnceLock::new();
        let (primary, primary_rx) = channel();
        let (secondary, secondary_rx) = channel();
        register_engine(&slot, primary).unwrap();
        assert!(register_engine(&slot, secondary).is_err());
        slot.get().unwrap().send(EngineMsg::Shutdown).unwrap();
        assert!(matches!(primary_rx.try_recv(), Ok(EngineMsg::Shutdown)));
        assert_eq!(
            secondary_rx.try_recv().unwrap_err(),
            std::sync::mpsc::TryRecvError::Disconnected
        );
    }

    #[test]
    fn connection_intent_requires_capability_and_explicit_current_consent() {
        let id = "111111111111111111";
        let mut fixture = ConnectionReadiness {
            requested: true,
            app_id: Some(id),
            ..Default::default()
        };
        assert_eq!(fixture.evaluate(), ConnectionIntent::Unavailable);
        fixture.capable = true;
        fixture.consent = Some((id, 0));
        assert_eq!(fixture.evaluate(), ConnectionIntent::Withheld);
        fixture.owns_runtime = true;
        assert_eq!(fixture.evaluate(), ConnectionIntent::Withheld);
        fixture.ready = true;
        assert_eq!(fixture.evaluate(), ConnectionIntent::WaitingForObservation);
        fixture.approved_sample_revision = Some(0);
        assert_eq!(fixture.evaluate(), ConnectionIntent::Eligible);
        assert_eq!(fixture.evaluate(), ConnectionIntent::Eligible);
        fixture.app_id = Some("not-valid");
        assert_eq!(fixture.evaluate(), ConnectionIntent::Withheld);
        fixture.app_id = Some("222222222222222222");
        assert_eq!(fixture.evaluate(), ConnectionIntent::Withheld);
        fixture.app_id = Some(id);
        fixture.paused = true;
        assert_eq!(fixture.evaluate(), ConnectionIntent::Withheld);
        fixture.paused = false;
        fixture.policy_revision += 1;
        assert_eq!(fixture.evaluate(), ConnectionIntent::Withheld);
        fixture.consent = Some((id, 1));
        assert_eq!(fixture.evaluate(), ConnectionIntent::WaitingForObservation);
        fixture.approved_sample_revision = Some(1);
        assert_eq!(fixture.evaluate(), ConnectionIntent::Eligible);
        fixture.consent = None;
        assert_eq!(fixture.evaluate(), ConnectionIntent::Withheld);
    }

    #[test]
    fn evaluate_connection_readiness_covers_the_auto_arm_matrix() {
        let app_id = "111111111111111111";
        let eligible = ConnectionReadinessInputs {
            requested: true,
            capable: true,
            owns_runtime: true,
            ready: true,
            paused: false,
            app_id: Some(app_id),
            consent: Some((app_id, 7)),
            policy_revision: 7,
            observation_confirmed: true,
        };
        assert_eq!(
            evaluate_connection_readiness(ConnectionReadinessInputs {
                requested: false,
                ..eligible
            }),
            ConnectionIntent::Off
        );
        assert_eq!(
            evaluate_connection_readiness(ConnectionReadinessInputs {
                capable: false,
                ..eligible
            }),
            ConnectionIntent::Unavailable
        );
        // No first confirmed observation yet: never arm (V1 startup race).
        assert_eq!(
            evaluate_connection_readiness(ConnectionReadinessInputs {
                observation_confirmed: false,
                ..eligible
            }),
            ConnectionIntent::WaitingForObservation
        );
        // Lease contended or competing V1: withheld.
        assert_eq!(
            evaluate_connection_readiness(ConnectionReadinessInputs {
                owns_runtime: false,
                ..eligible
            }),
            ConnectionIntent::Withheld
        );
        assert_eq!(
            evaluate_connection_readiness(ConnectionReadinessInputs {
                paused: true,
                ..eligible
            }),
            ConnectionIntent::Withheld
        );
        // Consent granted for another identity or stale revision: withheld.
        assert_eq!(
            evaluate_connection_readiness(ConnectionReadinessInputs {
                consent: Some(("222222222222222222", 7)),
                ..eligible
            }),
            ConnectionIntent::Withheld
        );
        assert_eq!(
            evaluate_connection_readiness(ConnectionReadinessInputs {
                consent: Some((app_id, 6)),
                ..eligible
            }),
            ConnectionIntent::Withheld
        );
        assert_eq!(
            evaluate_connection_readiness(eligible),
            ConnectionIntent::Eligible
        );
    }

    fn entry(pid: u32, exe_name: &str, exe_path: &str) -> signal_core::discovery::ProcessEntry {
        signal_core::discovery::ProcessEntry {
            pid,
            parent_pid: 0,
            exe_name: exe_name.into(),
            exe_path: exe_path.into(),
            start_ms: 0,
            company: String::new(),
            product_name: String::new(),
            has_window: false,
            package_family: None,
            verified_package_process: false,
        }
    }

    #[test]
    fn competing_v1_detection_excludes_self_and_ignores_preview_images() {
        let own = r"D:\GitHub\SIGNAL\Development\V21-Sandbox\build-live\target\release\signal.exe";
        // Own process never competes with itself.
        assert!(!competing_v1_publisher_present(
            &[entry(42, "signal.exe", own)],
            42,
            Some(own)
        ));
        // Another process at our own image path (e.g. a same-image child)
        // is not a competing publisher.
        assert!(!competing_v1_publisher_present(
            &[entry(43, "signal.exe", own)],
            42,
            Some(own)
        ));
        // V21 preview candidate images arbitrate via mutexes, not here.
        assert!(!competing_v1_publisher_present(
            &[entry(
                44,
                "signal-v21-live-phase1.exe",
                r"D:\GitHub\SIGNAL\Development\V21-Sandbox\build-live-phase1\signal-v21-live-phase1.exe"
            )],
            42,
            Some(own)
        ));
        assert!(!competing_v1_publisher_present(
            &[entry(45, "Discord.exe", r"C:\Discord\Discord.exe")],
            42,
            Some(own)
        ));
    }

    #[test]
    fn competing_v1_detects_other_signal_images_and_unknown_paths() {
        let own = r"D:\GitHub\SIGNAL\Development\V21-Sandbox\build-live\target\release\signal.exe";
        // Frozen V1 at its own install path, case-insensitive exe name.
        assert!(competing_v1_publisher_present(
            &[entry(46, "SIGNAL.EXE", r"D:\Skidig\SIGNAL\signal.exe")],
            42,
            Some(own)
        ));
        // Denied image path still counts (conservative withholding).
        assert!(competing_v1_publisher_present(
            &[entry(47, "signal.exe", "")],
            42,
            Some(own)
        ));
        // Unknown own path still counts any other signal.exe.
        assert!(competing_v1_publisher_present(
            &[entry(46, "signal.exe", r"D:\Skidig\SIGNAL\signal.exe")],
            42,
            None
        ));
    }

    #[test]
    fn owns_runtime_requires_lease_and_no_competing_v1() {
        assert!(publisher_owns_runtime(true, false));
        assert!(!publisher_owns_runtime(true, true));
        assert!(!publisher_owns_runtime(false, false));
        assert!(!publisher_owns_runtime(false, true));
    }

    struct FakeWindow {
        calls: RefCell<Vec<&'static str>>,
        exists: RefCell<bool>,
    }

    impl FakeWindow {
        fn live() -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                exists: RefCell::new(true),
            }
        }
    }

    impl DesktopWindow for FakeWindow {
        fn restore(&self) {
            self.calls.borrow_mut().push("restore");
        }

        fn recreate(&self) {
            self.calls.borrow_mut().push("recreate");
            *self.exists.borrow_mut() = true;
        }

        fn destroy(&self) {
            self.calls.borrow_mut().push("destroy");
            *self.exists.borrow_mut() = false;
        }

        fn quit(&self) {
            self.calls.borrow_mut().push("quit");
        }

        fn exists(&self) -> bool {
            *self.exists.borrow()
        }
    }

    #[test]
    fn window_close_and_launch_require_an_observed_restore_surface_to_destroy() {
        let window = FakeWindow::live();
        dispatch_window(&window, WindowIntent::Launch, false, true, true);
        dispatch_window(&window, WindowIntent::Restore, false, true, true);
        dispatch_window(&window, WindowIntent::Close, false, true, true);
        assert_eq!(*window.calls.borrow(), ["restore", "restore", "quit"]);
        assert!(window.exists());

        let window = FakeWindow::live();
        dispatch_window(&window, WindowIntent::Launch, true, true, true);
        dispatch_window(&window, WindowIntent::Restore, true, true, true);
        dispatch_window(&window, WindowIntent::Close, true, true, true);
        dispatch_window(&window, WindowIntent::Quit, true, true, true);
        assert_eq!(
            *window.calls.borrow(),
            ["destroy", "recreate", "destroy", "quit"]
        );
    }

    #[test]
    fn restore_after_destroy_recreates_exactly_once() {
        // Tray click / Show.v1 spam after a destroy must lazily recreate a
        // single fresh window; a second restore finds it live and only shows.
        let window = FakeWindow::live();
        dispatch_window(&window, WindowIntent::Close, true, false, true);
        dispatch_window(&window, WindowIntent::Restore, true, false, true);
        dispatch_window(&window, WindowIntent::Restore, true, false, true);
        assert_eq!(*window.calls.borrow(), ["destroy", "recreate", "restore"]);
    }

    #[test]
    fn restore_without_a_live_window_recreates_instead_of_nooping() {
        let window = FakeWindow::live();
        window.destroy();
        dispatch_window(&window, WindowIntent::Restore, true, false, true);
        assert_eq!(*window.calls.borrow(), ["destroy", "recreate"]);
    }

    #[test]
    fn minimized_launch_without_restore_surface_never_destroys() {
        // The pre-existing headless-window guard now also protects the
        // WebView: no tray surface, no destroy, whatever the preferences say.
        let window = FakeWindow::live();
        dispatch_window(&window, WindowIntent::Launch, false, true, true);
        assert_eq!(*window.calls.borrow(), ["restore"]);
        assert!(window.exists());
    }

    #[test]
    fn power_suspend_then_resume_reconnects_once_and_clears_the_phase() {
        let mut phase = PowerPhase::Awake;
        assert_eq!(
            phase.transition(PowerEvent::Suspend),
            Some(PowerAction::NoteSuspend)
        );
        assert_eq!(phase, PowerPhase::Suspended);
        // Duplicate suspend broadcasts are ignored.
        assert_eq!(phase.transition(PowerEvent::Suspend), None);
        assert_eq!(
            phase.transition(PowerEvent::ResumeAutomatic),
            Some(PowerAction::ReconnectAfterResume)
        );
        assert_eq!(phase, PowerPhase::Awake);
        // The trailing ResumeSuspend of the same wake cycle is a duplicate
        // follow-up while already Awake: no second reconnect.
        assert_eq!(phase.transition(PowerEvent::ResumeSuspend), None);
        assert_eq!(phase, PowerPhase::Awake);
    }

    #[test]
    fn power_resume_automatic_then_resume_suspend_emits_only_one_reconnect() {
        // Full Windows wake order from Suspended: Automatic (reconnect),
        // then Suspend (duplicate, suppressed).
        let mut phase = PowerPhase::Suspended;
        assert_eq!(
            phase.transition(PowerEvent::ResumeAutomatic),
            Some(PowerAction::ReconnectAfterResume)
        );
        assert_eq!(phase.transition(PowerEvent::ResumeSuspend), None);
        assert_eq!(phase, PowerPhase::Awake);

        // Missed suspend broadcast: Automatic from Awake still reconnects
        // exactly once, and the trailing Suspend follow-up is suppressed.
        let mut phase = PowerPhase::Awake;
        assert_eq!(
            phase.transition(PowerEvent::ResumeAutomatic),
            Some(PowerAction::ReconnectAfterResume)
        );
        assert_eq!(phase.transition(PowerEvent::ResumeSuspend), None);
        assert_eq!(phase, PowerPhase::Awake);
    }

    #[test]
    fn power_resume_variants_reconnect_from_suspended_and_automatic_from_awake() {
        // Covers a missed suspend broadcast: the automatic resume still
        // resets the connection (force_reconnect can never replay stale
        // activity). From Suspended, either resume variant reconnects; from
        // Awake only ResumeAutomatic does — ResumeSuspend while Awake is
        // the duplicate trailing wake broadcast handled above.
        for resume in [PowerEvent::ResumeAutomatic, PowerEvent::ResumeSuspend] {
            let mut phase = PowerPhase::Suspended;
            assert_eq!(
                phase.transition(resume),
                Some(PowerAction::ReconnectAfterResume)
            );
        }
        let mut phase = PowerPhase::Awake;
        assert_eq!(
            phase.transition(PowerEvent::ResumeAutomatic),
            Some(PowerAction::ReconnectAfterResume)
        );
        let mut phase = PowerPhase::Awake;
        assert_eq!(phase.transition(PowerEvent::ResumeSuspend), None);
        assert_eq!(phase, PowerPhase::Awake);
    }

    #[test]
    fn power_session_end_begins_clean_shutdown_exactly_once() {
        let mut phase = PowerPhase::Awake;
        assert_eq!(
            phase.transition(PowerEvent::QueryEndSession),
            Some(PowerAction::BeginCleanShutdown)
        );
        assert_eq!(phase, PowerPhase::Ending);
        // The following ENDSESSION and any late resume are inert.
        assert_eq!(
            phase.transition(PowerEvent::EndSession { accepted: true }),
            None
        );
        assert_eq!(phase.transition(PowerEvent::ResumeAutomatic), None);
        assert_eq!(phase.transition(PowerEvent::Suspend), None);
    }

    #[test]
    fn power_rejected_end_session_changes_nothing() {
        let mut phase = PowerPhase::Suspended;
        assert_eq!(
            phase.transition(PowerEvent::EndSession { accepted: false }),
            None
        );
        assert_eq!(phase, PowerPhase::Suspended);
        // An accepted end straight from suspend still shuts down cleanly.
        assert_eq!(
            phase.transition(PowerEvent::EndSession { accepted: true }),
            Some(PowerAction::BeginCleanShutdown)
        );
    }

    #[test]
    fn failed_tray_registration_falls_back_visible_and_close_quits() {
        // has_restore_surface=false is exactly what `tray::available`
        // reports when registration failed, even with tray preferences on.
        let window = FakeWindow::live();
        dispatch_window(&window, WindowIntent::Launch, false, true, true);
        dispatch_window(&window, WindowIntent::Close, false, true, true);
        assert_eq!(*window.calls.borrow(), ["restore", "quit"]);
    }
}
