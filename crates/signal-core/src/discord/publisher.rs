//! Single-owner presence publisher. Owns connection lifecycle, reconnection,
//! de-duplication, rate limiting, clear-own-activity semantics and the
//! acknowledgement state that the dashboard is allowed to report.
//!
//! It is deliberately synchronous and time-injected so tests can prove behavior
//! without threads, sleeps, Discord, or Windows.
//!
//! Terminology:
//! - `desired`: the intent the owner currently wants the publisher to send.
//! - `last_acked`: the last intent the transport acknowledged on the current or
//!   a previous session. It is *not* cleared when a connection fails; it is the
//!   honest record of what Discord last confirmed.
//! - `remote_may_hold`: conservative. Once any activity write is attempted it
//!   stays true until a clear is acknowledged, because a write can reach the
//!   peer even when the acknowledgement never arrives.
//! - `clear_request`: an explicit, serialized request to remove SIGNAL's own
//!   activity. It survives failures and reconnects until acknowledged.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use crate::activity::Activity;
use crate::config::is_valid_app_id;
use crate::config::ReconnectConfig;
use crate::discord::backoff::Backoff;
use crate::discord::mock::{DiscordTransport, TransportError, TransportErrorKind, TransportHealth};
use crate::discord::rate::{GateDecision, UpdateGate};
use crate::model::DynamicNameStatus;
use crate::privacy::redact_log_line;
use crate::publication::PublicationGate;

/// Why a clear was requested. The cause controls how the dashboard reports the
/// pending state and is preserved across retries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearCause {
    User,
    Policy,
    Revocation,
    Shutdown,
}

impl ClearCause {
    fn blocks_replacement(self) -> bool {
        matches!(self, Self::User | Self::Revocation)
    }
}

/// Discord tolerates roughly two new connections per minute per client. SIGNAL
/// counts successful and non-"pipe missing" connection attempts per app ID so a
/// restore from sleep or a crash loop cannot become a handshake storm.
#[derive(Clone, Debug)]
struct ConnectionBudget {
    attempts: BTreeMap<String, VecDeque<i64>>,
    max: usize,
    window_ms: i64,
}

impl Default for ConnectionBudget {
    fn default() -> Self {
        Self {
            attempts: BTreeMap::new(),
            max: 2,
            window_ms: 60_000,
        }
    }
}

impl ConnectionBudget {
    fn wait_ms(&mut self, app_id: &str, now_ms: i64) -> i64 {
        let queue = self.attempts.entry(app_id.to_string()).or_default();
        while let Some(front) = queue.front() {
            if *front <= now_ms.saturating_sub(self.window_ms) {
                queue.pop_front();
            } else {
                break;
            }
        }
        if queue.len() >= self.max {
            queue
                .front()
                .map(|oldest| (oldest + self.window_ms - now_ms).max(0))
                .unwrap_or(0)
        } else {
            0
        }
    }

    fn record(&mut self, app_id: &str, now_ms: i64) {
        self.attempts
            .entry(app_id.to_string())
            .or_default()
            .push_back(now_ms);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesiredActivity {
    pub app_id: String,
    pub activity: Option<Activity>,
    /// Monotonic internal serial. It correlates an acknowledgement with the
    /// exact intent that produced the frame; it is never sent to Discord.
    pub serial: u64,
}

impl DesiredActivity {
    /// Intent equality ignores the serial so de-duplication keeps working while
    /// acknowledgement tracking stays exact.
    fn same_intent(&self, other: &Self) -> bool {
        self.app_id == other.app_id && self.activity == other.activity
    }
}

#[derive(Clone, Debug)]
struct ClearRequest {
    serial: u64,
    cause: ClearCause,
    app_id: String,
    requested_at_ms: i64,
    simulated: bool,
    attempts: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShutdownClear {
    NotRequested,
    NothingToClear,
    Acknowledged,
    Unconfirmed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublisherState {
    Idle,
    Connecting,
    Ready,
    Backoff,
    Error,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublisherStatus {
    pub state: PublisherState,
    pub desired_app_id: Option<String>,
    pub connected_app_id: Option<String>,
    pub queued: bool,
    pub rate_limited: bool,
    pub last_sent_at: Option<i64>,
    pub next_attempt_at: Option<i64>,
    pub last_error: Option<String>,
    pub reconnect_attempt: u32,
    /// A clear was requested and is not yet acknowledged.
    pub clear_pending: bool,
    /// The clear cannot currently be confirmed (connection lost, retry failed,
    /// or the transport is in backoff).
    pub clear_unconfirmed: bool,
    /// When the outstanding clear was requested.
    pub clear_requested_at: Option<i64>,
    /// When a clear was last acknowledged by the transport.
    pub clear_ack_at: Option<i64>,
    /// When a user clear was a no-op because nothing was published.
    pub clear_noop_at: Option<i64>,
    /// Current intent is not acknowledged, or an old presence may remain.
    pub publication_pending: bool,
    /// Last transport acknowledgement, for diagnostics only.
    pub last_ack_at: Option<i64>,
    /// Display identity of the last acknowledged activity (its dynamic name,
    /// falling back to details), while Discord may still hold it. `None`
    /// before the first acknowledgement and once a clear is acknowledged.
    pub last_acked_name: Option<String>,
    /// The cause of the outstanding clear, when one exists.
    pub clear_cause: Option<ClearCause>,
    /// Whether the undocumented dynamic title has been acknowledged or was
    /// rejected by this Discord client.
    pub dynamic_name: DynamicNameStatus,
}

pub struct Publisher<T: DiscordTransport> {
    transport: T,
    pid: u32,
    updates: UpdateGate,
    publication: Arc<PublicationGate>,
    backoff: Backoff,
    desired: Option<DesiredActivity>,
    /// Last intent the transport acknowledged. Kept across failures so a failed
    /// clear cannot pretend the remote state is gone.
    last_acked: Option<DesiredActivity>,
    last_ack_epoch: u64,
    last_ack_at: Option<i64>,
    /// Conservative remote-truth flag: true if an activity write was attempted
    /// and no clear has been acknowledged since.
    remote_may_hold: bool,
    /// Identity whose activity may still be visible. Kept separately from the
    /// connection so a failed clear can still target the right application.
    remote_app: Option<String>,
    /// Transport on which the remote activity was last attempted. Prevents the
    /// mock sentinel or a mock acknowledgement from authorising a Live clear.
    remote_simulated: Option<bool>,
    clear_request: Option<ClearRequest>,
    clear_ack_at: Option<i64>,
    clear_ack_cause: Option<ClearCause>,
    clear_noop_at: Option<i64>,
    shutdown_clear: Option<ShutdownClear>,
    clear_failures: u32,
    connected_app: Option<String>,
    session_epoch: u64,
    next_serial: u64,
    state: PublisherState,
    last_sent_at: Option<i64>,
    next_attempt_at: Option<i64>,
    last_error: Option<String>,
    rate_limited: bool,
    connection_budget: ConnectionBudget,
    dynamic_name: DynamicNameStatus,
}

impl<T: DiscordTransport> Publisher<T> {
    pub fn new(
        transport: T,
        pid: u32,
        reconnect: &ReconnectConfig,
        publication: Arc<PublicationGate>,
    ) -> Self {
        Self {
            transport,
            pid,
            updates: UpdateGate::default(),
            publication,
            backoff: Backoff::new(
                reconnect.initial_delay_ms as i64,
                reconnect.max_delay_ms as i64,
                reconnect.jitter_percent,
            ),
            desired: None,
            last_acked: None,
            last_ack_epoch: 0,
            last_ack_at: None,
            remote_may_hold: false,
            remote_app: None,
            remote_simulated: None,
            clear_request: None,
            clear_ack_at: None,
            clear_ack_cause: None,
            clear_noop_at: None,
            shutdown_clear: None,
            clear_failures: 0,
            connected_app: None,
            session_epoch: 0,
            next_serial: 1,
            state: PublisherState::Idle,
            last_sent_at: None,
            next_attempt_at: None,
            last_error: None,
            rate_limited: false,
            connection_budget: ConnectionBudget::default(),
            dynamic_name: DynamicNameStatus::Unknown,
        }
    }

    pub fn dynamic_name_status(&self) -> DynamicNameStatus {
        self.dynamic_name
    }

    pub fn set_reconnect(&mut self, reconnect: &ReconnectConfig) {
        self.backoff = Backoff::new(
            reconnect.initial_delay_ms as i64,
            reconnect.max_delay_ms as i64,
            reconnect.jitter_percent,
        );
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    fn next_serial(&mut self) -> u64 {
        let serial = self.next_serial;
        self.next_serial = self.next_serial.wrapping_add(1).max(1);
        serial
    }

    pub fn set_activity(&mut self, app_id: &str, activity: Option<Activity>, now_ms: i64) {
        let revision = self.publication.revision();
        self.set_activity_at_revision(app_id, activity, now_ms, revision);
    }

    /// Dispatch an intent built under an explicit policy `revision`. The permit
    /// is acquired after any connection work inside `drive`; the engine passes
    /// the revision it built the payload under so a policy change during a
    /// handshake cannot send the old payload after the boundary.
    pub fn set_activity_at_revision(
        &mut self,
        app_id: &str,
        mut activity: Option<Activity>,
        now_ms: i64,
        revision: u64,
    ) {
        if self.state == PublisherState::Closed {
            return;
        }
        if activity.is_none() {
            self.clear_at(ClearCause::Policy, now_ms, now_ms, revision);
            return;
        }
        if self.dynamic_name == DynamicNameStatus::Unsupported {
            if let Some(activity) = activity.as_mut() {
                // The client rejected the undocumented field once. Keep the
                // registered Discord application for the rest of this process and
                // never resend a name that could trigger another rejection.
                activity.name = None;
            }
        }
        if !is_valid_app_id(app_id) {
            self.state = PublisherState::Error;
            self.last_error = Some("Discord application ID is invalid".to_string());
            return;
        }
        if let Some(activity) = &activity {
            if let Err(err) = activity.validate(now_ms) {
                self.state = PublisherState::Error;
                self.last_error = Some(format!("Activity rejected: {err}"));
                return;
            }
        }
        let next = DesiredActivity {
            app_id: app_id.to_string(),
            activity,
            serial: self.next_serial(),
        };
        // A fatal Error is terminal for this intent: repeated identical
        // submissions (the engine resubmits on every discovery tick) must
        // not clear it and drive a fresh connection attempt each time, or
        // the retries burn Discord's connection budget. Only a changed
        // intent — or an explicit force_reconnect / invalidate, both of
        // which drop the retained desired intent — leaves Error.
        if self.state == PublisherState::Error
            && self
                .desired
                .as_ref()
                .is_some_and(|desired| desired.same_intent(&next))
        {
            return;
        }
        if self.state == PublisherState::Error {
            self.state = PublisherState::Idle;
            self.last_error = None;
        }
        if let Some(desired) = &self.desired {
            if desired.same_intent(&next)
                && self.last_ack_epoch == self.session_epoch
                && self.clear_request.is_none()
            {
                self.tick_at_revision(now_ms, revision);
                return;
            }
        }
        if self.desired.as_ref().map(|desired| desired.app_id.as_str()) != Some(app_id) {
            self.updates.note_app_change(app_id);
        }
        self.desired = Some(next);
        if self.state != PublisherState::Backoff
            || self.next_attempt_at.is_none_or(|at| now_ms >= at)
        {
            self.drive(now_ms, revision);
        }
    }

    /// Requests removal of SIGNAL's own activity. The request is idempotent:
    /// repeated calls while it is unresolved keep the same serial and do not
    /// erase the last known remote state.
    pub fn clear(&mut self, cause: ClearCause, now_ms: i64) {
        let revision = self.publication.revision();
        self.clear_at(cause, now_ms, now_ms, revision);
    }

    /// Clear with an explicit request timestamp and policy revision. `requested_at_ms`
    /// is the moment the owner recorded the request (for a user click this can be
    /// earlier than the engine dispatch), so acknowledgement correlation never
    /// depends on a stale discovery timestamp.
    pub fn clear_at(
        &mut self,
        cause: ClearCause,
        requested_at_ms: i64,
        now_ms: i64,
        revision: u64,
    ) {
        if self.state == PublisherState::Closed {
            return;
        }
        let current_simulated = self.transport.is_simulated();
        // Remote truth learned on the simulated transport is not real. Never
        // carry the mock sentinel (or a mock clear) into Live dispatch.
        let targets_mock = self
            .clear_request
            .as_ref()
            .map(|request| request.simulated)
            .or(self.remote_simulated.filter(|_| self.remote_may_hold));
        if targets_mock == Some(true) && !current_simulated {
            self.remote_may_hold = false;
            self.remote_app = None;
            self.remote_simulated = None;
            self.clear_request = None;
            self.desired = None;
            if cause == ClearCause::User {
                self.clear_noop_at = Some(now_ms.max(requested_at_ms));
            }
            self.state = if self.connected_app.is_some() {
                PublisherState::Ready
            } else {
                PublisherState::Idle
            };
            return;
        }
        if !self.remote_may_hold && self.clear_request.is_none() {
            // Nothing was ever written for SIGNAL's identity. A clear that was
            // already acknowledged at or after this request is the same safety
            // action completing, not a contradictory no-op.
            let already_cleared = cause == ClearCause::User
                && self.clear_ack_cause == Some(ClearCause::Policy)
                && self
                    .clear_ack_at
                    .map(|ack| ack >= requested_at_ms)
                    .unwrap_or(false);
            if cause == ClearCause::User && !already_cleared {
                self.clear_noop_at = Some(now_ms.max(requested_at_ms));
            }
            if self.desired.as_ref().map(|d| d.activity.is_some()) == Some(true) {
                self.desired = None;
            }
            if self.connected_app.is_some() {
                self.state = PublisherState::Ready;
            } else if self.state != PublisherState::Error {
                self.state = PublisherState::Idle;
            }
            return;
        }
        let Some(app_id) = self
            .clear_request
            .as_ref()
            .map(|request| request.app_id.clone())
            .or_else(|| self.remote_app.clone())
            .or_else(|| self.connected_app.clone())
            .or_else(|| self.last_acked.as_ref().map(|acked| acked.app_id.clone()))
            .or_else(|| self.desired.as_ref().map(|desired| desired.app_id.clone()))
        else {
            self.desired = None;
            self.clear_request = None;
            self.state = PublisherState::Idle;
            return;
        };
        let had_clear = self.clear_request.is_some();
        if !had_clear {
            let serial = self.next_serial();
            self.clear_request = Some(ClearRequest {
                serial,
                cause,
                app_id: app_id.clone(),
                requested_at_ms,
                simulated: self.remote_simulated.unwrap_or(current_simulated),
                attempts: 0,
            });
            self.clear_failures = 0;
        } else if let Some(request) = self.clear_request.as_mut() {
            if cause == ClearCause::User {
                request.cause = cause;
                request.requested_at_ms = request.requested_at_ms.max(requested_at_ms);
            } else if cause == ClearCause::Revocation && request.cause == ClearCause::Policy {
                request.cause = cause;
            }
        }
        let request = self
            .clear_request
            .as_ref()
            .expect("a clear request exists at this point");
        let serial = request.serial;
        let request_simulated = request.simulated;
        self.desired = Some(DesiredActivity {
            app_id,
            activity: None,
            serial,
        });
        if request_simulated != current_simulated {
            // A live clear cannot be performed through the simulated transport.
            // Keep the request and let the dashboard report it as unconfirmed;
            // switching back to Live resumes it.
            self.state = if self.connected_app.is_some() {
                PublisherState::Ready
            } else {
                PublisherState::Idle
            };
            return;
        }
        // A new safety clear is attempted immediately. Repeated discovery-driven
        // clears respect the reconnect backoff so they cannot become a retry
        // storm; `tick` retries when the backoff expires.
        let due = self.next_attempt_at.map(|at| now_ms >= at).unwrap_or(true);
        if !had_clear || self.state != PublisherState::Backoff || due {
            self.drive(now_ms, revision);
        }
    }

    pub fn tick(&mut self, now_ms: i64) {
        let revision = self.publication.revision();
        self.tick_at_revision(now_ms, revision);
    }

    /// Tick under an explicit policy revision. Connection health and backoff
    /// work happen first; the revision is checked again at the dispatch boundary.
    pub fn tick_at_revision(&mut self, now_ms: i64, revision: u64) {
        if self.state == PublisherState::Error
            || self.state == PublisherState::Closed
            || self.publication.is_closed()
        {
            return;
        }
        if self.connected_app.is_some() {
            match self.transport.poll(now_ms) {
                Ok(TransportHealth::Alive) => {}
                Ok(TransportHealth::Closed) => self.fail(
                    &TransportError::new(TransportErrorKind::Io, "Discord closed the connection"),
                    now_ms,
                ),
                Err(err) => self.fail(&err, now_ms),
            }
        }
        // A pending clear must not be erased by an owner that has nothing else
        // to say. Re-materialize its intent after failures or discovery clears.
        // Retain the latest replacement intent while dispatching a pending
        // user clear first.
        if let Some(request) = self.clear_request.clone() {
            if self.desired.is_none() {
                self.desired = Some(DesiredActivity {
                    app_id: request.app_id,
                    activity: None,
                    serial: request.serial,
                });
            }
        }
        if self.desired.is_none() {
            if self.state != PublisherState::Backoff {
                self.state = PublisherState::Idle;
            }
            return;
        }
        if self.state == PublisherState::Backoff
            && self.next_attempt_at.map(|at| now_ms < at).unwrap_or(false)
        {
            return;
        }
        self.drive(now_ms, revision);
    }

    /// Drops a queued or rate-limited activity intent so it cannot be dispatched
    /// after a configuration revision change. The acknowledgement record and any
    /// pending clear request are retained: they describe remote truth, not
    /// policy intent. The owner must rebuild from the new revision.
    pub fn invalidate(&mut self) {
        let keep_clear = self
            .desired
            .as_ref()
            .map(|desired| desired.activity.is_none())
            .unwrap_or(false);
        if !keep_clear {
            self.desired = None;
        }
        self.updates.forget_last();
        if !matches!(
            self.state,
            PublisherState::Closed | PublisherState::Error | PublisherState::Backoff
        ) {
            self.state = if self.connected_app.is_some() {
                PublisherState::Ready
            } else {
                PublisherState::Idle
            };
        }
    }

    /// Called after Discord disconnects or the machine resumes. Drops the
    /// connection and any retained activity intent; the next `set_activity`
    /// rebuilds and republishes from scratch. A pending clear is retained and
    /// re-driven, because that is the user's safety request.
    pub fn force_reconnect(&mut self, now_ms: i64) {
        if self.state == PublisherState::Closed {
            return;
        }
        self.drop_connection(now_ms);
        self.backoff.reset();
        self.next_attempt_at = None;
        self.updates.forget_last();
        self.desired = self.clear_request.as_ref().map(|request| DesiredActivity {
            app_id: request.app_id.clone(),
            activity: None,
            serial: request.serial,
        });
        self.state = PublisherState::Idle;
    }

    pub fn shutdown(&mut self, clear_activity: bool, now_ms: i64) -> ShutdownClear {
        if let Some(outcome) = self.shutdown_clear {
            return outcome;
        }
        let requested = clear_activity || self.clear_request.is_some();
        let ack = requested
            && self.remote_may_hold
            && self.remote_simulated == Some(self.transport.is_simulated())
            && self.remote_app.is_some()
            && self.connected_app == self.remote_app
            && self.transport.send_activity(self.pid, None, now_ms).is_ok();
        let clear = if !requested {
            ShutdownClear::NotRequested
        } else if ack {
            ShutdownClear::Acknowledged
        } else if self.remote_may_hold || self.clear_request.is_some() {
            ShutdownClear::Unconfirmed
        } else {
            ShutdownClear::NothingToClear
        };
        if ack {
            self.remote_may_hold = false;
            self.remote_app = None;
            self.clear_ack_at = Some(
                self.clear_request
                    .as_ref()
                    .map_or(now_ms, |request| now_ms.max(request.requested_at_ms)),
            );
            self.clear_ack_cause = self.clear_request.as_ref().map(|request| request.cause);
            self.clear_request = None;
            self.last_ack_at = Some(now_ms);
            self.last_acked = self.connected_app.clone().map(|app_id| DesiredActivity {
                app_id,
                activity: None,
                serial: self.next_serial(),
            });
        }
        self.transport.shutdown(now_ms);
        self.connected_app = None;
        self.desired = None;
        self.state = PublisherState::Closed;
        self.shutdown_clear = Some(clear);
        clear
    }

    pub fn status(&self) -> PublisherStatus {
        let queued = self.queued();
        let clear_pending = self.clear_request.is_some();
        let clear_unconfirmed = clear_pending
            && (self.clear_failures > 0
                || self.connected_app.is_none()
                || matches!(self.state, PublisherState::Backoff | PublisherState::Error)
                || self
                    .clear_request
                    .as_ref()
                    .map(|request| request.simulated != self.transport.is_simulated())
                    .unwrap_or(false));
        let orphaned_remote =
            self.remote_may_hold && self.desired.is_none() && self.clear_request.is_none();
        let disconnected_intent = self.desired.is_some() && self.connected_app.is_none();
        let last_acked_name = if self.remote_may_hold {
            self.last_acked
                .as_ref()
                .and_then(|acked| acked.activity.as_ref())
                .and_then(|activity| activity.name.clone().or_else(|| activity.details.clone()))
        } else {
            None
        };
        PublisherStatus {
            state: self.state,
            desired_app_id: self.desired.as_ref().map(|desired| desired.app_id.clone()),
            connected_app_id: self.connected_app.clone(),
            queued,
            rate_limited: self.rate_limited,
            last_sent_at: self.last_sent_at,
            next_attempt_at: self.next_attempt_at,
            last_error: self.last_error.clone(),
            reconnect_attempt: self.backoff.attempt(),
            clear_pending,
            clear_unconfirmed,
            clear_requested_at: self
                .clear_request
                .as_ref()
                .map(|request| request.requested_at_ms),
            clear_ack_at: self.clear_ack_at,
            clear_noop_at: self.clear_noop_at,
            publication_pending: queued || clear_pending || orphaned_remote || disconnected_intent,
            last_ack_at: self.last_ack_at,
            last_acked_name,
            clear_cause: self.clear_request.as_ref().map(|request| request.cause),
            dynamic_name: self.dynamic_name,
        }
    }

    fn queued(&self) -> bool {
        match &self.desired {
            Some(desired) => {
                self.last_acked
                    .as_ref()
                    .map(|acked| !acked.same_intent(desired))
                    .unwrap_or(true)
                    || self.last_ack_epoch != self.session_epoch
            }
            None => false,
        }
    }

    fn drive(&mut self, now_ms: i64, revision: u64) {
        if self.publication.is_closed() {
            return;
        }
        let blocking_clear = self
            .clear_request
            .as_ref()
            .filter(|request| request.cause.blocks_replacement());
        let intent = blocking_clear
            .map(|request| DesiredActivity {
                app_id: request.app_id.clone(),
                activity: None,
                serial: request.serial,
            })
            .or_else(|| self.desired.clone());
        let Some(desired) = intent else {
            self.state = PublisherState::Idle;
            return;
        };
        if !is_valid_app_id(&desired.app_id) {
            self.state = PublisherState::Error;
            self.last_error = Some("Discord application ID is invalid".to_string());
            return;
        }
        if let Some(activity) = &desired.activity {
            if let Err(err) = activity.validate(now_ms) {
                self.state = PublisherState::Error;
                self.last_error = Some(format!("Activity rejected: {err}"));
                return;
            }
        }
        if desired.activity.is_none() {
            let target_simulated = self
                .clear_request
                .as_ref()
                .map(|request| request.simulated)
                .or(self.remote_simulated);
            if target_simulated
                .map(|simulated| simulated != self.transport.is_simulated())
                .unwrap_or(false)
            {
                // Remote truth belongs to the other transport; this transport
                // must not pretend to clear it.
                return;
            }
        }

        if self.connected_app.as_deref() != Some(desired.app_id.as_str()) {
            if self.connected_app.is_some() {
                // Changing application identity requires a new handshake. Clear
                // the previous identity on our own connection first; this never
                // touches another client's presence.
                if self.remote_may_hold && self.remote_app == self.connected_app {
                    let Some(_permit) = self.publication.begin(revision) else {
                        return;
                    };
                    // Only an acknowledged clear releases the old identity's
                    // remote truth. A failed clear keeps `remote_may_hold`
                    // (and the acknowledged name) so the dashboard never
                    // claims the old presence is gone when it may remain.
                    if self.transport.send_activity(self.pid, None, now_ms).is_ok() {
                        self.remote_may_hold = false;
                        self.remote_app = None;
                    }
                }
                self.drop_connection(now_ms);
            }
            let wait = self.connection_budget.wait_ms(&desired.app_id, now_ms);
            if wait > 0 {
                self.state = PublisherState::Backoff;
                self.next_attempt_at = Some(now_ms.saturating_add(wait));
                self.last_error = Some("Waiting for Discord's connection budget".to_string());
                return;
            }
            self.state = PublisherState::Connecting;
            match self.transport.connect(&desired.app_id, now_ms) {
                Ok(()) => {
                    self.connection_budget.record(&desired.app_id, now_ms);
                    self.connected_app = Some(desired.app_id.clone());
                    self.session_epoch = self.session_epoch.wrapping_add(1);
                    self.backoff.reset();
                    self.next_attempt_at = None;
                    self.updates.forget_last();
                    self.state = PublisherState::Ready;
                }
                Err(err) => {
                    if err.kind != TransportErrorKind::Unavailable {
                        self.connection_budget.record(&desired.app_id, now_ms);
                    }
                    self.fail(&err, now_ms);
                    return;
                }
            }
        }

        // The handshake above is not a dispatch. Acquire the policy permit at
        // the last safe boundary: after connect and before evaluating or
        // writing any frame. A revision bump during the handshake makes this
        // fail, so the revoked payload never reaches the wire.
        let Some(permit) = self.publication.begin(revision) else {
            self.state = if self.connected_app.is_some() {
                PublisherState::Ready
            } else {
                PublisherState::Idle
            };
            self.next_attempt_at = None;
            return;
        };
        // A privacy-critical policy clear is not a cosmetic update: skip the
        // self-imposed minimum gap so a revoked presence is removed promptly,
        // while still respecting Discord's rolling five-per-twenty-second
        // budget. Explicit user clears keep the ordinary coalescing behavior.
        let policy_clear = desired.activity.is_none()
            && self
                .clear_request
                .as_ref()
                .map(|request| matches!(request.cause, ClearCause::Policy | ClearCause::Revocation))
                .unwrap_or(false);
        let decision = if policy_clear {
            self.updates.evaluate_safety_clear(&desired.app_id, now_ms)
        } else {
            self.updates
                .evaluate(&desired.app_id, desired.activity.as_ref(), now_ms)
        };
        // A safety clear must reach the wire even when de-duplication would
        // otherwise match the last acknowledged clear: an unsuccessful activity
        // write may still have reached Discord without an acknowledgement.
        let decision = if desired.activity.is_none()
            && self.clear_request.is_some()
            && self.remote_may_hold
            && decision == GateDecision::Duplicate
        {
            GateDecision::Send
        } else {
            decision
        };
        match decision {
            GateDecision::Duplicate => {
                self.record_ack(desired, now_ms);
                self.rate_limited = false;
                self.next_attempt_at = None;
                self.state = PublisherState::Ready;
                self.last_error = None;
            }
            GateDecision::Wait(wait_ms) => {
                self.rate_limited = true;
                self.next_attempt_at = Some(now_ms.saturating_add(wait_ms));
                self.state = PublisherState::Ready;
            }
            GateDecision::Send => {
                // Conservative: the peer may apply an activity write even if the
                // acknowledgement never reaches us.
                if desired.activity.is_some() {
                    self.remote_may_hold = true;
                    self.remote_app = Some(desired.app_id.clone());
                    self.remote_simulated = Some(self.transport.is_simulated());
                }
                let app_id = desired.app_id.clone();
                let activity = desired.activity.clone();
                match self
                    .transport
                    .send_activity(self.pid, desired.activity.as_ref(), now_ms)
                {
                    Ok(()) => {
                        if desired
                            .activity
                            .as_ref()
                            .and_then(|activity| activity.name.as_ref())
                            .is_some()
                            && !self.transport.is_simulated()
                        {
                            self.dynamic_name = DynamicNameStatus::Acknowledged;
                        }
                        self.record_ack(desired, now_ms);
                        self.updates.mark_sent(&app_id, activity, now_ms);
                        self.last_sent_at = Some(now_ms);
                        self.next_attempt_at = None;
                        self.rate_limited = false;
                        self.state = PublisherState::Ready;
                        self.last_error = None;
                    }
                    Err(err) => {
                        let named = desired
                            .activity
                            .as_ref()
                            .and_then(|activity| activity.name.as_ref())
                            .is_some();
                        // Rate limiting and I/O failures say nothing about the
                        // dynamic-title field. A protocol/Discord rejection
                        // does, so retry that intent once without the field and
                        // keep the registered Discord application for this process.
                        let fallback_eligible = matches!(
                            err.kind,
                            TransportErrorKind::Rejected
                                | TransportErrorKind::Protocol
                                | TransportErrorKind::Fatal
                        );
                        if named
                            && fallback_eligible
                            && self.dynamic_name != DynamicNameStatus::Unsupported
                        {
                            let mut fallback = desired.clone();
                            if let Some(activity) = fallback.activity.as_mut() {
                                activity.name = None;
                            }
                            fallback.serial = self.next_serial();
                            self.desired = Some(fallback);
                            self.dynamic_name = DynamicNameStatus::Unsupported;
                            self.fail(&err, now_ms);
                            if self.state == PublisherState::Error {
                                // A fatal rejection of the dynamic field still
                                // deserves the single registered-name fallback.
                                self.state = PublisherState::Backoff;
                                self.next_attempt_at = Some(now_ms.saturating_add(5_000));
                            }
                            self.last_error = Some(
                                "Dynamic activity title was rejected; using the registered Discord application"
                                    .to_string(),
                            );
                        } else {
                            self.fail(&err, now_ms);
                        }
                    }
                }
            }
        }
        drop(permit);
    }

    fn record_ack(&mut self, desired: DesiredActivity, now_ms: i64) {
        let is_clear = desired.activity.is_none();
        let current_simulated = self.transport.is_simulated();
        if is_clear
            && self.clear_request.as_ref().is_some_and(|request| {
                request.serial != desired.serial
                    || request.simulated != current_simulated
                    || request.app_id != desired.app_id
            })
        {
            return;
        }
        self.last_ack_epoch = self.session_epoch;
        self.last_ack_at = Some(now_ms);
        self.last_acked = Some(desired.clone());
        if is_clear {
            // The acknowledged clear completes the request only when it is the
            // exact serial we asked for on this transport. A clear sent for an
            // older intent cannot silently confirm a newer request.
            if let Some(request) = self.clear_request.as_ref() {
                self.clear_ack_at = Some(now_ms.max(request.requested_at_ms));
                self.clear_ack_cause = Some(request.cause);
                self.clear_request = None;
                self.clear_failures = 0;
                self.remote_may_hold = false;
                self.remote_app = None;
                self.remote_simulated = Some(current_simulated);
            } else if self.clear_request.is_none() {
                self.remote_may_hold = false;
                self.remote_app = None;
                self.remote_simulated = Some(current_simulated);
            }
        } else {
            // A privacy-safe activity from the current policy replaces whatever
            // was there on this transport, so it satisfies an outstanding clear
            // only when the clear targets the same transport.
            if self
                .clear_request
                .as_ref()
                .map(|request| {
                    !request.cause.blocks_replacement() && request.simulated == current_simulated
                })
                .unwrap_or(true)
            {
                self.clear_request = None;
            }
            self.remote_may_hold = true;
            self.remote_app = Some(desired.app_id);
            self.remote_simulated = Some(current_simulated);
        }
    }

    fn drop_connection(&mut self, now_ms: i64) {
        self.transport.shutdown(now_ms);
        self.connected_app = None;
        self.rate_limited = false;
    }

    fn fail(&mut self, err: &TransportError, now_ms: i64) {
        self.drop_connection(now_ms);
        self.updates.forget_last();
        self.last_error = Some(truncate_error(&err.message));
        if self.clear_request.is_some() {
            self.clear_failures = self.clear_failures.saturating_add(1);
            if let Some(request) = self.clear_request.as_mut() {
                request.attempts = request.attempts.saturating_add(1);
            }
        }
        if err.kind == TransportErrorKind::Fatal {
            self.state = PublisherState::Error;
            self.next_attempt_at = None;
            return;
        }
        let mut delay = self.backoff.next_delay(now_ms as u64);
        if err.kind != TransportErrorKind::Unavailable {
            // A pipe that opened but failed to negotiate is a real connection
            // attempt; do not hammer it.
            delay = delay.max(5_000);
        }
        self.state = PublisherState::Backoff;
        self.next_attempt_at = Some(now_ms.saturating_add(delay));
    }
}

fn truncate_error(message: &str) -> String {
    redact_log_line(message)
        .chars()
        .take(200)
        .collect::<String>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::mock::MockTransport;

    const APP_A: &str = "111111111111111111";
    const APP_B: &str = "222222222222222222";

    fn activity(label: &str) -> Activity {
        Activity {
            details: Some(label.to_string()),
            ..Default::default()
        }
    }

    fn named_activity(name: &str, label: &str) -> Activity {
        Activity {
            name: Some(name.to_string()),
            details: Some(label.to_string()),
            ..Default::default()
        }
    }

    fn publisher_with_gate(
        failures: u32,
        publication: Arc<PublicationGate>,
    ) -> Publisher<MockTransport> {
        let mut transport = MockTransport::new();
        transport.connect_failures_remaining = failures;
        Publisher::new(
            transport,
            4242,
            &ReconnectConfig {
                initial_delay_ms: 1_000,
                max_delay_ms: 30_000,
                jitter_percent: 0,
            },
            publication,
        )
    }

    fn publisher(failures: u32) -> Publisher<MockTransport> {
        publisher_with_gate(failures, PublicationGate::new())
    }

    #[test]
    fn publishes_first_activity() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        let status = publisher.status();
        assert_eq!(status.state, PublisherState::Ready);
        assert_eq!(status.connected_app_id.as_deref(), Some(APP_A));
        assert!(!status.publication_pending);
        let transport = publisher.transport_mut();
        assert_eq!(transport.connects, vec![APP_A.to_string()]);
        assert_eq!(transport.sends.len(), 1);
        assert_eq!(transport.sends[0].0, 4242);
    }

    #[test]
    fn duplicate_updates_are_not_sent() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.set_activity(APP_A, Some(activity("aa")), 2_000);
        publisher.tick(10_000);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
    }

    #[test]
    fn artwork_only_changes_publish_and_identical_artwork_is_deduplicated() {
        use crate::activity::ActivityAssets;

        let mut publisher = publisher(0);
        let mut artwork = activity("Agent session");
        artwork.assets = Some(ActivityAssets {
            large_image: Some("signal_neutral".into()),
            ..Default::default()
        });
        publisher.set_activity(APP_A, Some(artwork.clone()), 0);
        artwork.assets.as_mut().unwrap().large_image = Some("app_opencode".into());
        publisher.set_activity(APP_A, Some(artwork.clone()), 1_000);
        assert!(publisher.status().publication_pending);
        publisher.tick(4_000);
        publisher.set_activity(APP_A, Some(artwork.clone()), 8_000);
        let sends = &publisher.transport_mut().sends;
        assert_eq!(sends.len(), 2);
        assert_eq!(sends[1].1.as_ref(), Some(&artwork));
    }

    #[test]
    fn rate_limited_updates_coalesce_to_latest() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.set_activity(APP_A, Some(activity("bb")), 1_000);
        assert!(publisher.status().rate_limited);
        assert!(publisher.status().publication_pending);
        publisher.set_activity(APP_A, Some(activity("cc")), 2_000);
        publisher.tick(3_000);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
        publisher.tick(4_000);
        let transport = publisher.transport_mut();
        assert_eq!(transport.sends.len(), 2);
        assert_eq!(
            transport.sends[1].1.as_ref().unwrap().details.as_deref(),
            Some("cc")
        );
        assert!(!publisher.status().publication_pending);
    }

    #[test]
    fn last_acked_name_tracks_acknowledged_identity_through_rate_limit_and_clear() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(named_activity("Claude Desktop", "AI chat")), 0);
        assert_eq!(
            publisher.status().last_acked_name.as_deref(),
            Some("Claude Desktop")
        );

        // The OpenCode update is coalesced behind the four-second gap.
        publisher.set_activity(
            APP_A,
            Some(named_activity("OpenCode", "AI coding agent")),
            1_000,
        );
        let pending = publisher.status();
        assert!(pending.rate_limited, "update is waiting out the rate gap");
        assert!(pending.queued);
        assert!(pending.publication_pending);
        assert_eq!(
            pending.last_acked_name.as_deref(),
            Some("Claude Desktop"),
            "Discord still shows the last acknowledged identity while pending"
        );

        publisher.tick(4_000);
        let sent = publisher.status();
        assert_eq!(sent.last_acked_name.as_deref(), Some("OpenCode"));
        assert!(!sent.rate_limited);
        assert!(!sent.queued);

        publisher.clear(ClearCause::User, 8_000);
        let cleared = publisher.status();
        assert!(!cleared.clear_pending);
        assert_eq!(
            cleared.last_acked_name, None,
            "an acknowledged clear releases the acknowledged identity"
        );
    }

    #[test]
    fn client_id_switch_releases_acknowledged_name_only_when_old_clear_succeeds() {
        // Successful clear on the old identity: the acknowledged name is
        // released immediately, even though the replacement is rate-limited.
        let mut succeeding = publisher(0);
        succeeding.set_activity(APP_A, Some(named_activity("Claude Desktop", "AI chat")), 0);
        succeeding.set_activity(
            APP_B,
            Some(named_activity("OpenCode", "AI coding agent")),
            1_000,
        );
        let pending = succeeding.status();
        assert_eq!(pending.connected_app_id.as_deref(), Some(APP_B));
        assert!(pending.rate_limited);
        assert_eq!(pending.last_acked_name, None);
        assert!(succeeding
            .transport_mut()
            .sends
            .iter()
            .any(|(_, activity)| activity.is_none()));
        succeeding.tick(4_000);
        assert_eq!(
            succeeding.status().last_acked_name.as_deref(),
            Some("OpenCode")
        );

        // Failed clear on the old identity: the acknowledged name is kept
        // until a replacement activity is actually acknowledged.
        let mut failing = publisher(0);
        failing.set_activity(APP_A, Some(named_activity("Claude Desktop", "AI chat")), 0);
        failing.transport_mut().send_failures_remaining = 1;
        failing.set_activity(
            APP_B,
            Some(named_activity("OpenCode", "AI coding agent")),
            1_000,
        );
        let pending = failing.status();
        assert_eq!(pending.connected_app_id.as_deref(), Some(APP_B));
        assert!(pending.rate_limited);
        assert_eq!(
            pending.last_acked_name.as_deref(),
            Some("Claude Desktop"),
            "a failed clear must not pretend the old identity is gone"
        );
        assert!(!failing
            .transport_mut()
            .sends
            .iter()
            .any(|(_, activity)| activity.is_none()));
        failing.tick(4_000);
        assert_eq!(
            failing.status().last_acked_name.as_deref(),
            Some("OpenCode")
        );
    }

    #[test]
    fn clear_is_acknowledged_once() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.clear(ClearCause::User, 4_000);
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert!(status.clear_ack_at.is_some());
        assert!(!status.publication_pending);
        assert!(publisher.transport_mut().sends.last().unwrap().1.is_none());
        let send_count = publisher.transport_mut().sends.len();
        publisher.clear(ClearCause::User, 20_000);
        publisher.clear(ClearCause::User, 25_000);
        assert_eq!(publisher.transport_mut().sends.len(), send_count);
    }

    #[test]
    fn revocation_clear_acknowledges_immediately_despite_minimum_gap() {
        // Consent revocation is a safety clear: it bypasses the cosmetic
        // 4 s update gap (clear_at t=100 after a send at t=0) so a revoked
        // presence is removed promptly, and blocks replacement until acked.
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.clear(ClearCause::Revocation, 100);
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert_eq!(status.clear_ack_at, Some(100));
        assert!(publisher.transport_mut().sends.last().unwrap().1.is_none());
        publisher.set_activity(APP_A, Some(activity("bb")), 200);
        assert!(!publisher.status().clear_pending);
        assert!(
            publisher.status().queued,
            "replacement waits out the rate gap"
        );
    }

    #[test]
    fn clear_during_backoff_does_not_republish() {
        let mut publisher = publisher(0);
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        assert_eq!(publisher.status().state, PublisherState::Backoff);
        publisher.clear(ClearCause::User, 1_000);
        publisher.tick(60_000);
        assert!(publisher
            .transport_mut()
            .sends
            .iter()
            .all(|(_, activity)| activity.is_none()));
        assert_ne!(publisher.status().state, PublisherState::Error);
    }

    #[test]
    fn clear_with_nothing_published_is_noop() {
        let mut publisher = publisher(0);
        publisher.clear(ClearCause::User, 1234);
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert!(!status.publication_pending);
        assert_eq!(status.clear_noop_at, Some(1234));
        assert!(publisher.transport_mut().connects.is_empty());
        assert!(publisher.transport_mut().sends.is_empty());
    }

    #[test]
    fn failed_clear_stays_pending_and_keeps_remote_truth() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.clear(ClearCause::User, 4_000);
        let status = publisher.status();
        assert_eq!(status.state, PublisherState::Backoff);
        assert!(status.clear_pending);
        assert!(status.clear_unconfirmed);
        assert!(status.publication_pending);
        // A second discovery-driven clear must not erase the request.
        publisher.clear(ClearCause::Policy, 4_100);
        publisher.clear(ClearCause::Policy, 4_200);
        assert!(publisher.status().clear_pending);
        // Backoff expires, reconnect, clear is acknowledged.
        publisher.tick(20_000);
        let status = publisher.status();
        assert!(!status.clear_pending, "clear must be acknowledged");
        assert!(status.clear_ack_at.is_some());
        assert!(!status.publication_pending);
        assert!(publisher.transport_mut().sends.last().unwrap().1.is_none());
    }

    #[test]
    fn safety_clear_is_sent_after_an_unacknowledged_activity_write() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.clear(ClearCause::User, 4_000);
        assert!(!publisher.status().clear_pending);
        // The next activity write reaches the transport but not the peer: the
        // de-duplication key still says "clear", yet a clear must still be sent
        // because the failed write may have been applied.
        publisher.transport_mut().connected = true;
        publisher.transport_mut().ack_failure_after_write = true;
        publisher.set_activity(APP_A, Some(activity("bb")), 8_000);
        assert!(publisher
            .transport_mut()
            .sends
            .iter()
            .any(
                |(_, activity)| activity.as_ref().and_then(|a| a.details.as_deref()) == Some("bb")
            ));
        publisher.transport_mut().connected = false;
        publisher.transport_mut().ack_failure_after_write = false;
        publisher.clear(ClearCause::User, 8_100);
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert!(transparent_last_send_is_clear(&mut publisher));
        assert_eq!(
            publisher
                .transport_mut()
                .sends
                .iter()
                .filter(|(_, activity)| activity.is_none())
                .count(),
            2,
            "the safety clear must reach the wire after an unacknowledged write"
        );
    }

    #[test]
    fn repeated_clear_keeps_one_serial_and_one_acknowledgement() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.clear(ClearCause::User, 4_000);
        let first = publisher.status();
        assert!(first.clear_pending);
        assert!(first.clear_unconfirmed);
        let serial = publisher
            .clear_request
            .as_ref()
            .map(|request| request.serial)
            .unwrap();
        publisher.clear(ClearCause::User, 4_100);
        publisher.clear(ClearCause::User, 4_200);
        assert_eq!(
            publisher
                .clear_request
                .as_ref()
                .map(|request| request.serial),
            Some(serial)
        );
        let sends_before = publisher.transport_mut().sends.len();
        publisher.tick(20_000);
        assert_eq!(publisher.transport_mut().sends.len(), sends_before + 1);
        assert!(!publisher.status().clear_pending);
    }

    #[test]
    fn pending_user_clear_is_acknowledged_before_replacement_activity() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        // A replacement may queue while the clear waits for the update gap.
        publisher.clear(ClearCause::User, 100);
        assert!(publisher.status().clear_pending);
        publisher.set_activity(APP_A, Some(activity("bb")), 200);
        assert!(
            publisher.status().clear_pending,
            "pending until the clear itself is acknowledged"
        );
        publisher.tick(4_000);
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert!(!status.clear_unconfirmed);
        assert!(status.publication_pending);
        assert_eq!(status.clear_ack_at, Some(4_000));
        assert!(transparent_last_send_is_clear(&mut publisher));
        publisher.tick(8_000);
        assert_eq!(
            publisher
                .transport_mut()
                .sends
                .last()
                .unwrap()
                .1
                .as_ref()
                .unwrap()
                .details
                .as_deref(),
            Some("bb")
        );
    }

    #[test]
    fn explicit_clear_is_not_sent_twice_when_replacement_changes_identity() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("first")), 0);
        publisher.clear(ClearCause::User, 100);
        publisher.set_activity(APP_B, Some(activity("replacement")), 200);
        publisher.tick(4_000);
        assert_eq!(publisher.status().clear_ack_at, Some(4_000));
        publisher.tick(8_000);
        let transport = publisher.transport_mut();
        assert_eq!(transport.connects, [APP_A, APP_B]);
        assert_eq!(transport.sends.len(), 3);
        assert!(transport.sends[1].1.is_none());
        assert_eq!(
            transport.sends[2]
                .1
                .as_ref()
                .and_then(|activity| activity.details.as_deref()),
            Some("replacement")
        );
    }

    #[test]
    fn revoked_activity_is_cleared_before_replacement_across_backoff() {
        let gate = PublicationGate::new();
        let mut publisher = publisher_with_gate(0, gate.clone());
        publisher.set_activity_at_revision(APP_A, Some(activity("approved")), 1, 0);
        publisher.set_activity_at_revision(APP_A, Some(activity("stale queued")), 2, 0);
        assert_eq!(publisher.transport_mut().sends.len(), 1);

        let revision = gate.bump();
        publisher.invalidate();
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.clear_at(ClearCause::Revocation, 100, 100, revision);
        assert!(publisher.status().clear_unconfirmed);
        publisher.set_activity_at_revision(APP_B, Some(activity("replacement")), 200, revision);
        assert_eq!(publisher.transport_mut().sends.len(), 1);

        publisher.tick_at_revision(10_000, revision);
        assert_eq!(publisher.status().clear_ack_at, Some(10_000));
        assert_eq!(publisher.transport_mut().sends.len(), 2);
        assert!(publisher.transport_mut().sends[1].1.is_none());
        publisher.tick_at_revision(20_000, revision);
        let sends = &publisher.transport_mut().sends;
        assert_eq!(sends.len(), 3);
        assert_eq!(
            sends[2].1.as_ref().and_then(|a| a.details.as_deref()),
            Some("replacement")
        );
    }

    #[test]
    fn peer_close_keeps_last_known_activity_and_clear_still_works() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.transport_mut().peer_closed = true;
        publisher.tick(100);
        assert_eq!(publisher.status().state, PublisherState::Backoff);
        assert_eq!(publisher.status().connected_app_id, None);
        assert!(publisher.status().publication_pending);
        publisher.transport_mut().peer_closed = false;
        publisher.clear(ClearCause::User, 200);
        publisher.tick(10_000);
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert!(status.clear_ack_at.is_some());
        assert!(publisher.transport_mut().sends.last().unwrap().1.is_none());
    }

    #[test]
    fn force_reconnect_never_replays_stale_activity() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.force_reconnect(10_000);
        assert_eq!(publisher.transport_mut().connects.len(), 1);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
        publisher.tick(20_000);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
        publisher.set_activity(APP_A, Some(activity("bb")), 30_000);
        assert_eq!(publisher.transport_mut().connects.len(), 2);
        assert_eq!(publisher.transport_mut().sends.len(), 2);
    }

    #[test]
    fn force_reconnect_retains_a_pending_clear() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.clear(ClearCause::User, 4_000);
        assert!(publisher.status().clear_pending);
        publisher.force_reconnect(20_000);
        assert!(publisher.status().clear_pending);
        publisher.tick(20_100);
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert!(transparent_last_send_is_clear(&mut publisher));
    }
    fn transparent_last_send_is_clear(publisher: &mut Publisher<MockTransport>) -> bool {
        publisher
            .transport_mut()
            .sends
            .last()
            .map(|(_, activity)| activity.is_none())
            .unwrap_or(false)
    }

    #[test]
    fn invalidate_drops_queued_activity_but_keeps_acknowledgement_truth() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.set_activity(APP_A, Some(activity("bb")), 100);
        assert!(publisher.status().queued);
        publisher.invalidate();
        let status = publisher.status();
        assert!(!status.queued);
        assert_eq!(status.desired_app_id, None);
        assert_eq!(status.last_sent_at, Some(0));
        assert!(
            status.publication_pending,
            "old remote presence is unresolved"
        );
        publisher.tick(2_000);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
        publisher.set_activity(APP_A, Some(activity("cc")), 5_000);
        let sent = publisher.transport_mut().sends.clone();
        assert_eq!(sent.len(), 2);
        assert_eq!(
            sent[1].1.as_ref().and_then(|a| a.details.clone()),
            Some("cc".into())
        );
    }

    #[test]
    fn invalidate_keeps_a_pending_clear() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.clear(ClearCause::User, 4_000);
        publisher.invalidate();
        assert!(publisher.status().clear_pending);
        publisher.tick(20_000);
        assert!(!publisher.status().clear_pending);
    }

    #[test]
    fn closed_pipe_is_detected_and_replaced_with_fresh_state() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.transport_mut().peer_closed = true;
        publisher.tick(100);
        assert_eq!(publisher.status().state, PublisherState::Backoff);
        assert_eq!(publisher.status().connected_app_id, None);
        publisher.transport_mut().peer_closed = false;
        publisher.tick(10_000);
        assert_eq!(publisher.transport_mut().connects.len(), 2);
        assert_eq!(publisher.transport_mut().sends.len(), 2);
        assert_eq!(publisher.status().state, PublisherState::Ready);
    }

    #[test]
    fn write_timeout_keeps_state_recoverable() {
        let mut publisher = publisher(0);
        publisher.transport_mut().write_timeout = true;
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        assert_eq!(publisher.status().state, PublisherState::Backoff);
        publisher.transport_mut().write_timeout = false;
        publisher.tick(10_000);
        assert_eq!(publisher.status().state, PublisherState::Ready);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
    }

    #[test]
    fn switching_identity_clears_old_and_reconnects() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.set_activity(APP_B, Some(activity("bb")), 1_000);
        publisher.tick(4_000);
        let transport = publisher.transport_mut();
        assert_eq!(
            transport.connects,
            vec![APP_A.to_string(), APP_B.to_string()]
        );
        assert!(transport
            .sends
            .iter()
            .any(|(_, activity)| activity.is_none()));
        assert_eq!(
            transport
                .sends
                .last()
                .unwrap()
                .1
                .as_ref()
                .unwrap()
                .details
                .as_deref(),
            Some("bb")
        );
    }

    #[test]
    fn failed_send_backs_off_then_recovers() {
        let mut publisher = publisher(0);
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        let status = publisher.status();
        assert_eq!(status.state, PublisherState::Backoff);
        assert!(status.next_attempt_at.unwrap() >= 5_000);
        publisher.tick(500);
        assert!(publisher.transport_mut().sends.is_empty());
        publisher.tick(5_000);
        assert_eq!(publisher.status().state, PublisherState::Ready);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
    }

    #[test]
    fn connect_failures_grow_backoff_without_storm() {
        let mut publisher = publisher(2);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        assert_eq!(publisher.status().state, PublisherState::Backoff);
        assert!(publisher.transport_mut().connects.is_empty());
        publisher.tick(999);
        assert_eq!(publisher.transport_mut().connects.len(), 0);
        publisher.tick(1_000);
        assert_eq!(publisher.transport_mut().connects.len(), 0);
        assert_eq!(publisher.status().reconnect_attempt, 2);
        publisher.tick(3_000);
        assert_eq!(publisher.transport_mut().connects, vec![APP_A.to_string()]);
        assert_eq!(publisher.status().state, PublisherState::Ready);
    }

    #[test]
    fn connection_budget_blocks_storms() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.force_reconnect(10_000);
        publisher.set_activity(APP_A, Some(activity("aa")), 10_000);
        publisher.force_reconnect(20_000);
        publisher.set_activity(APP_A, Some(activity("aa")), 20_000);
        assert_eq!(publisher.transport_mut().connects.len(), 2);
        assert_eq!(publisher.status().state, PublisherState::Backoff);
        // Oldest attempt leaves the one-minute window at t=60s.
        publisher.tick(59_000);
        assert_eq!(publisher.transport_mut().connects.len(), 2);
        publisher.tick(60_000);
        assert_eq!(publisher.transport_mut().connects.len(), 3);
    }

    #[test]
    fn invalid_activity_is_rejected_before_transport() {
        let mut publisher = publisher(0);
        let mut bad = activity("aa");
        bad.details = Some("x".repeat(500));
        publisher.set_activity(APP_A, Some(bad), 0);
        assert_eq!(publisher.status().state, PublisherState::Error);
        assert!(publisher.transport_mut().connects.is_empty());
    }

    #[test]
    fn fatal_connect_error_stops_retries() {
        let mut publisher = publisher(0);
        publisher.transport_mut().fatal_connect = true;
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        assert_eq!(publisher.status().state, PublisherState::Error);
        publisher.tick(120_000);
        assert!(publisher.transport_mut().connects.is_empty());
        assert_eq!(publisher.status().state, PublisherState::Error);
    }

    #[test]
    fn fatal_error_is_not_cleared_by_repeated_identical_intent() {
        let mut publisher = publisher(0);
        publisher.transport_mut().fatal_connect = true;
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        assert_eq!(publisher.status().state, PublisherState::Error);
        let attempts_after_fatal = publisher
            .connection_budget
            .attempts
            .get(APP_A)
            .map(|queue| queue.len());
        assert_eq!(attempts_after_fatal, Some(1));

        // The engine resubmits the same intent on every discovery tick
        // (~2 s). Each repeat must stay in Error without a new connect
        // attempt, so the connection budget is never burned.
        for now_ms in [2_000, 4_000, 6_000, 60_000] {
            publisher.set_activity(APP_A, Some(activity("aa")), now_ms);
            assert_eq!(
                publisher.status().state,
                PublisherState::Error,
                "identical intent at {now_ms} ms must not clear a fatal Error"
            );
            assert!(publisher.transport_mut().connects.is_empty());
            assert!(publisher.transport_mut().sends.is_empty());
        }
        assert_eq!(
            publisher
                .connection_budget
                .attempts
                .get(APP_A)
                .map(|queue| queue.len()),
            attempts_after_fatal,
            "repeated identical intents must not record connection attempts"
        );

        // A changed intent leaves Error and retries.
        publisher.transport_mut().fatal_connect = false;
        publisher.set_activity(APP_A, Some(activity("bb")), 62_000);
        assert_eq!(publisher.status().state, PublisherState::Ready);
        assert_eq!(publisher.transport_mut().connects, vec![APP_A.to_string()]);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
    }

    #[test]
    fn fatal_error_recovers_on_force_reconnect_with_the_same_intent() {
        let mut publisher = publisher(0);
        publisher.transport_mut().fatal_connect = true;
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.set_activity(APP_A, Some(activity("aa")), 2_000);
        assert_eq!(publisher.status().state, PublisherState::Error);

        publisher.transport_mut().fatal_connect = false;
        publisher.force_reconnect(10_000);
        assert_eq!(publisher.status().state, PublisherState::Idle);
        publisher.set_activity(APP_A, Some(activity("aa")), 10_000);
        assert_eq!(publisher.status().state, PublisherState::Ready);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
    }

    #[test]
    fn fatal_error_recovers_after_invalidate_with_the_same_intent() {
        let mut publisher = publisher(0);
        publisher.transport_mut().fatal_connect = true;
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        assert_eq!(publisher.status().state, PublisherState::Error);

        // invalidate() retains the terminal Error state but drops the
        // retained intent, so the next submission is a fresh attempt.
        publisher.invalidate();
        assert_eq!(publisher.status().state, PublisherState::Error);
        publisher.transport_mut().fatal_connect = false;
        publisher.set_activity(APP_A, Some(activity("aa")), 10_000);
        assert_eq!(publisher.status().state, PublisherState::Ready);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
    }

    #[test]
    fn invalid_app_id_is_rejected() {
        let mut publisher = publisher(0);
        publisher.set_activity("not-an-id", Some(activity("aa")), 0);
        assert_eq!(publisher.status().state, PublisherState::Error);
        assert!(publisher.transport_mut().connects.is_empty());
    }

    #[test]
    fn shutdown_clears_owned_activity() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        assert_eq!(publisher.shutdown(true, 5_000), ShutdownClear::Acknowledged);
        assert_eq!(
            publisher.shutdown(false, 6_000),
            ShutdownClear::Acknowledged
        );
        let transport = publisher.transport_mut();
        assert!(transport.sends.last().unwrap().1.is_none());
        assert_eq!(transport.shutdowns, 1);
        assert_eq!(publisher.status().state, PublisherState::Closed);
    }

    #[test]
    fn mock_truth_never_crosses_into_live_dispatch() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        let connects = publisher.transport_mut().connects.len();
        let sends = publisher.transport_mut().sends.len();
        // Emulate switching to Live: drop the mock connection, then clear.
        publisher.transport_mut().simulated = false;
        publisher.force_reconnect(4_000);
        publisher.clear(ClearCause::User, 4_000);
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert_eq!(status.clear_noop_at, Some(4_000));
        assert_eq!(publisher.transport_mut().connects.len(), connects);
        assert_eq!(publisher.transport_mut().sends.len(), sends);
    }

    #[test]
    fn live_clear_is_not_faked_by_the_simulated_transport() {
        let mut publisher = publisher(0);
        // Emulate a Live publication, then switch to the simulated transport.
        publisher.transport_mut().simulated = false;
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        assert_eq!(publisher.status().state, PublisherState::Ready);
        publisher.transport_mut().simulated = true;
        publisher.transport_mut().shutdown(100);
        publisher.force_reconnect(100);
        let sends_before = publisher.transport_mut().sends.len();
        publisher.clear(ClearCause::User, 4_000);
        let status = publisher.status();
        assert!(status.clear_pending);
        assert!(status.clear_unconfirmed);
        assert_eq!(publisher.transport_mut().sends.len(), sends_before);
        // A mock activity acknowledgement must not resolve the live clear.
        publisher.set_activity(APP_A, Some(activity("bb")), 5_000);
        assert!(
            publisher.status().clear_pending,
            "a mock acknowledgement cannot clear a live presence"
        );
        // Switching back to Live resumes the real clear.
        publisher.transport_mut().simulated = false;
        publisher.transport_mut().shutdown(6_000);
        publisher.force_reconnect(6_000);
        publisher.tick(60_000);
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert!(!status.clear_unconfirmed);
        assert!(transparent_last_send_is_clear(&mut publisher));
    }

    #[test]
    fn shutdown_while_disconnected_is_bounded_and_opens_nothing() {
        let mut publisher = publisher(0);
        assert_eq!(publisher.shutdown(true, 0), ShutdownClear::NothingToClear);
        let status = publisher.status();
        assert_eq!(status.state, PublisherState::Closed);
        assert!(publisher.transport_mut().connects.is_empty());
        assert!(publisher.transport_mut().sends.is_empty());
    }

    #[test]
    fn shutdown_attempts_a_pending_clear_directly() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.clear(ClearCause::User, 4_000);
        assert!(publisher.status().clear_pending);
        publisher.transport_mut().send_failures_remaining = 0;
        publisher.tick(20_000);
        assert!(!publisher.status().clear_pending);
        // A new activity, then a clear that is rate-limited but still connected.
        publisher.set_activity(APP_A, Some(activity("bb")), 24_000);
        publisher.clear(ClearCause::User, 25_000);
        assert!(publisher.status().clear_pending);
        assert_eq!(
            publisher.shutdown(false, 26_000),
            ShutdownClear::Acknowledged
        );
        assert_eq!(publisher.status().state, PublisherState::Closed);
        assert!(publisher.transport_mut().sends.last().unwrap().1.is_none());
    }

    #[test]
    fn dynamic_name_is_sent_and_acknowledged_on_a_live_transport() {
        let mut publisher = publisher(0);
        publisher.transport_mut().simulated = false;
        publisher.set_activity(
            APP_A,
            Some(named_activity("OpenCode", "AI coding agent")),
            0,
        );
        let status = publisher.status();
        assert_eq!(status.dynamic_name, DynamicNameStatus::Acknowledged);
        let sent = &publisher.transport_mut().sends[0].1;
        assert_eq!(
            sent.as_ref().and_then(|activity| activity.name.as_deref()),
            Some("OpenCode")
        );
    }

    #[test]
    fn rejected_dynamic_name_falls_back_to_the_registered_identity_once() {
        let mut publisher = publisher(0);
        publisher.transport_mut().simulated = false;
        publisher.transport_mut().reject_named_activity = true;
        publisher.set_activity(
            APP_A,
            Some(named_activity("OpenCode", "AI coding agent")),
            0,
        );
        assert_eq!(
            publisher.status().dynamic_name,
            DynamicNameStatus::Unsupported
        );
        assert_eq!(publisher.status().state, PublisherState::Backoff);
        assert!(
            publisher.transport_mut().sends.is_empty(),
            "the rejected named frame was not acknowledged"
        );

        publisher.tick(6_000);
        let status = publisher.status();
        assert_eq!(status.state, PublisherState::Ready);
        assert_eq!(status.dynamic_name, DynamicNameStatus::Unsupported);
        let sends = &publisher.transport_mut().sends;
        assert_eq!(sends.len(), 1);
        let fallback = sends[0].1.as_ref().unwrap();
        assert_eq!(fallback.name.as_deref(), None);
        assert_eq!(fallback.details.as_deref(), Some("AI coding agent"));

        // Once unsupported, later names are stripped before dispatch.
        publisher.set_activity(
            APP_A,
            Some(named_activity("Codex Desktop", "Codex session")),
            10_000,
        );
        let last = publisher
            .transport_mut()
            .sends
            .last()
            .unwrap()
            .1
            .clone()
            .unwrap();
        assert_eq!(last.name.as_deref(), None);
        assert_eq!(last.details.as_deref(), Some("Codex session"));
    }

    #[test]
    fn rate_limiting_does_not_disable_dynamic_naming() {
        let mut publisher = publisher(0);
        publisher.transport_mut().simulated = false;
        publisher.transport_mut().rate_limit_failures_remaining = 1;
        publisher.set_activity(
            APP_A,
            Some(named_activity("OpenCode", "AI coding agent")),
            0,
        );
        assert_eq!(
            publisher.status().dynamic_name,
            DynamicNameStatus::Unknown,
            "a rate limit must not be mistaken for a payload rejection"
        );
        publisher.tick(6_000);
        let status = publisher.status();
        assert_eq!(status.dynamic_name, DynamicNameStatus::Acknowledged);
        assert_eq!(
            publisher
                .transport_mut()
                .sends
                .last()
                .unwrap()
                .1
                .as_ref()
                .and_then(|activity| activity.name.as_deref()),
            Some("OpenCode")
        );
    }

    #[test]
    fn privacy_change_while_queued_never_dispatches_the_named_intent() {
        let publication = PublicationGate::new();
        let mut publisher = publisher_with_gate(0, publication.clone());
        publisher.set_activity_at_revision(APP_A, Some(activity("AI coding agent")), 0, 0);
        // The named update is coalesced behind the four-second gap.
        publisher.set_activity_at_revision(
            APP_A,
            Some(named_activity("OpenCode", "OpenCode session")),
            1_000,
            0,
        );
        assert!(publisher.status().rate_limited);

        let revision = publication.bump();
        publisher.invalidate();
        publisher.set_activity_at_revision(
            APP_A,
            Some(activity("AI coding agent")),
            2_000,
            revision,
        );
        publisher.tick_at_revision(6_000, revision);

        let sends = &publisher.transport_mut().sends;
        assert!(
            sends.iter().all(|(_, sent)| sent
                .as_ref()
                .and_then(|activity| activity.name.as_deref())
                .is_none()),
            "no named payload may be dispatched after the privacy boundary"
        );
        assert_eq!(sends.len(), 2, "base plus the neutral replacement");
    }

    #[test]
    fn reconnect_under_the_current_privacy_policy_sends_only_neutral_activity() {
        let publication = PublicationGate::new();
        let mut publisher = publisher_with_gate(0, publication.clone());
        publisher.transport_mut().simulated = false;
        publisher.set_activity_at_revision(
            APP_A,
            Some(named_activity("OpenCode", "AI coding agent")),
            0,
            0,
        );
        assert_eq!(
            publisher.status().dynamic_name,
            DynamicNameStatus::Acknowledged
        );

        let revision = publication.bump();
        publisher.invalidate();
        publisher.force_reconnect(1_000);
        publisher.set_activity_at_revision(
            APP_A,
            Some(activity("AI coding agent")),
            1_100,
            revision,
        );
        publisher.tick_at_revision(6_000, revision);

        let sends = &publisher.transport_mut().sends;
        assert_eq!(sends.len(), 2);
        assert!(
            sends.last().unwrap().1.as_ref().unwrap().name.is_none(),
            "reconnect must rebuild under the hidden-name policy"
        );
    }

    #[test]
    fn application_switching_replaces_the_title_and_artwork() {
        let mut publisher = publisher(0);
        publisher.set_activity(
            APP_A,
            Some(Activity {
                name: Some("OpenCode".into()),
                details: Some("AI coding agent".into()),
                assets: Some(crate::activity::ActivityAssets {
                    large_image: Some("app_opencode".into()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            0,
        );
        publisher.set_activity(
            APP_A,
            Some(Activity {
                name: Some("Codex Desktop".into()),
                details: Some("AI coding agent".into()),
                assets: Some(crate::activity::ActivityAssets {
                    large_image: Some("app_codex".into()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            5_000,
        );
        let sends = &publisher.transport_mut().sends;
        assert_eq!(sends.len(), 2);
        assert_eq!(
            sends[0]
                .1
                .as_ref()
                .and_then(|activity| activity.name.as_deref()),
            Some("OpenCode")
        );
        assert_eq!(
            sends[1]
                .1
                .as_ref()
                .and_then(|activity| activity.name.as_deref()),
            Some("Codex Desktop")
        );
        assert_eq!(
            sends[1]
                .1
                .as_ref()
                .and_then(|activity| activity.assets.as_ref())
                .and_then(|assets| assets.large_image.as_deref()),
            Some("app_codex")
        );
    }

    /// A handshake that moves the policy revision must not be followed by the
    /// revoked payload. This mirrors the engine's pre-fix permit placement: the
    /// permit was held across connect(), so the old payload still reached the
    /// wire after the revision moved.
    struct GateBumpTransport {
        publication: Arc<PublicationGate>,
        bump_on_connect: bool,
        connected: bool,
        sends: Vec<(u32, Option<Activity>)>,
    }

    impl GateBumpTransport {
        fn new(publication: Arc<PublicationGate>) -> Self {
            Self {
                publication,
                bump_on_connect: true,
                connected: false,
                sends: Vec::new(),
            }
        }
    }

    impl DiscordTransport for GateBumpTransport {
        fn connect(&mut self, _app_id: &str, _now_ms: i64) -> Result<(), TransportError> {
            self.connected = true;
            if self.bump_on_connect {
                self.publication.bump();
            }
            Ok(())
        }

        fn send_activity(
            &mut self,
            pid: u32,
            activity: Option<&Activity>,
            _now_ms: i64,
        ) -> Result<(), TransportError> {
            if !self.connected {
                return Err(TransportError::new(
                    TransportErrorKind::Io,
                    "barrier transport is not connected",
                ));
            }
            self.sends.push((pid, activity.cloned()));
            Ok(())
        }

        fn shutdown(&mut self, _now_ms: i64) {
            self.connected = false;
        }

        fn is_simulated(&self) -> bool {
            true
        }
    }

    #[test]
    fn revision_bump_during_connect_never_dispatches_the_revoked_activity() {
        let publication = PublicationGate::new();
        let transport = GateBumpTransport::new(publication.clone());
        let mut publisher = Publisher::new(
            transport,
            4242,
            &ReconnectConfig {
                initial_delay_ms: 1_000,
                max_delay_ms: 30_000,
                jitter_percent: 0,
            },
            publication.clone(),
        );
        publisher.set_activity_at_revision(APP_A, Some(activity("revoked")), 1_000, 0);
        assert!(
            publisher.transport_mut().sends.is_empty(),
            "the revoked activity must not reach the wire after connect()"
        );
        assert_eq!(publication.revision(), 1);
        assert!(
            !publication.take_dirty(),
            "no dispatch began before the post-connect boundary"
        );
        assert!(
            publisher.status().publication_pending,
            "the aborted intent still needs a current-policy replacement"
        );

        publisher.set_activity_at_revision(APP_A, Some(activity("current")), 2_000, 1);
        let sends = &publisher.transport_mut().sends;
        assert_eq!(sends.len(), 1);
        assert_eq!(
            sends[0].1.as_ref().and_then(|a| a.details.as_deref()),
            Some("current")
        );
        assert!(!publisher.status().publication_pending);
    }

    #[test]
    fn named_activity_revoked_during_connect_never_reaches_the_wire() {
        let publication = PublicationGate::new();
        let transport = GateBumpTransport::new(publication.clone());
        let mut publisher = Publisher::new(
            transport,
            4242,
            &ReconnectConfig {
                initial_delay_ms: 1_000,
                max_delay_ms: 30_000,
                jitter_percent: 0,
            },
            publication.clone(),
        );
        publisher.set_activity_at_revision(
            APP_A,
            Some(named_activity("OpenCode", "OpenCode session")),
            1_000,
            0,
        );
        assert!(
            publisher.transport_mut().sends.is_empty(),
            "the named payload must not be written after the privacy revision moved"
        );

        publisher.set_activity_at_revision(APP_A, Some(activity("AI coding agent")), 2_000, 1);
        let sends = &publisher.transport_mut().sends;
        assert_eq!(sends.len(), 1);
        assert_eq!(sends[0].1.as_ref().unwrap().name.as_deref(), None);
    }

    #[test]
    fn safety_clear_after_a_revoked_activity_is_not_delayed_by_the_update_gap() {
        let mut publisher = publisher(0);
        // First publish is acknowledged at t=0.
        publisher.set_activity(APP_A, Some(activity("revoked")), 0);
        let revision = publisher.publication.bump();
        // The replacement policy is "pause": clear immediately even though the
        // ordinary four-second cosmetic gap has not elapsed.
        publisher.clear_at(ClearCause::Policy, 100, 100, revision);
        let status = publisher.status();
        assert!(!status.clear_pending);
        assert!(!status.publication_pending);
        assert_eq!(
            publisher.transport_mut().sends.last().unwrap().1.as_ref(),
            None
        );
    }

    #[test]
    fn stale_revision_clear_is_retained_and_dispatched_after_policy_sync() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        let revision = publisher.publication.bump();
        let sends_before = publisher.transport_mut().sends.len();
        // The user clear was queued before the engine processed the revision.
        publisher.clear_at(ClearCause::User, 150, 150, 0);
        assert!(
            publisher.status().clear_pending,
            "the clear request must not be dropped on a revision mismatch"
        );
        assert_eq!(publisher.transport_mut().sends.len(), sends_before);
        publisher.tick_at_revision(4_000, revision);
        assert!(!publisher.status().clear_pending);
        assert!(transparent_last_send_is_clear(&mut publisher));
    }

    #[test]
    fn user_clear_already_completed_by_a_policy_clear_is_not_reported_as_noop() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.clear(ClearCause::Policy, 4_000);
        assert_eq!(publisher.status().clear_ack_at, Some(4_000));
        // The user request was registered before the policy clear was
        // dispatched, so the same acknowledgement satisfies it.
        publisher.clear_at(ClearCause::User, 3_900, 4_100, 0);
        let status = publisher.status();
        assert_eq!(status.clear_ack_at, Some(4_000));
        assert_eq!(
            status.clear_noop_at, None,
            "an acknowledged clear must not also report a no-op"
        );
        assert!(!status.clear_pending);
    }

    #[test]
    fn failed_clear_blocks_replacement_until_a_current_clear_ack() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.clear(ClearCause::User, 100);
        publisher.set_activity(APP_A, Some(activity("bb")), 200);
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.tick(4_000);
        let failed = publisher.status();
        assert!(
            failed.clear_pending,
            "a failed clear must retain the request and block replacement"
        );
        assert!(failed.clear_unconfirmed);
        assert_eq!(
            failed.clear_ack_at, None,
            "a failed publication is not a clear acknowledgement"
        );
        assert!(failed.publication_pending);
        // After backoff, observe a real clear ACK before submitting replacement.
        let retry_at = failed.next_attempt_at.unwrap();
        publisher.tick(retry_at - 1);
        assert!(publisher.status().clear_pending);
        publisher.tick(70_000);
        let recovered = publisher.status();
        assert!(!recovered.clear_pending);
        assert!(!recovered.clear_unconfirmed);
        assert!(recovered.publication_pending);
        assert_eq!(recovered.clear_ack_at, Some(70_000));
        assert!(transparent_last_send_is_clear(&mut publisher));
        publisher.tick(80_000);
        assert!(!publisher.status().publication_pending);
    }

    #[test]
    fn closing_with_an_unavailable_clear_is_terminal_and_reports_uncertainty() {
        let gate = PublicationGate::new();
        let mut publisher = publisher_with_gate(0, gate.clone());
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        gate.close();
        publisher.transport_mut().write_timeout = true;
        assert_eq!(publisher.shutdown(true, 4_000), ShutdownClear::Unconfirmed);
        assert_eq!(publisher.shutdown(true, 5_000), ShutdownClear::Unconfirmed);
        publisher.force_reconnect(8_000);
        publisher.set_activity(APP_A, Some(activity("discard")), 8_000);
        publisher.tick(9_000);
        let transport = publisher.transport_mut();
        assert_eq!(transport.connects.len(), 1);
        assert_eq!(transport.sends.len(), 1);
        // The simulator counts only teardown of a still-connected peer. Its
        // failed write already disconnected this one.
        assert!(!transport.connected);
        assert_eq!(publisher.status().clear_ack_at, None);
    }

    #[test]
    fn later_user_clear_does_not_inherit_previous_user_ack_at_the_same_millisecond() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.clear(ClearCause::User, 4_000);
        publisher.clear(ClearCause::User, 4_000);
        assert_eq!(publisher.status().clear_ack_at, Some(4_000));
        assert_eq!(publisher.status().clear_noop_at, Some(4_000));
        assert_eq!(publisher.transport_mut().sends.len(), 2);
    }

    #[test]
    fn delayed_ack_for_a_previous_clear_cannot_confirm_a_newer_request() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        publisher.clear(ClearCause::User, 4_000);
        assert_eq!(publisher.status().clear_ack_at, Some(4_000));
        let stale_serial = publisher
            .last_acked
            .as_ref()
            .expect("the completed clear is the last acknowledgement")
            .serial;
        publisher.set_activity(APP_A, Some(activity("bb")), 5_000);
        // Let the replacement publish, then request a new clear that is
        // coalesced behind the four-second gap.
        publisher.tick(9_000);
        publisher.clear(ClearCause::User, 9_500);
        assert!(publisher.status().clear_pending);
        // A delayed acknowledgement for the old serial arrives while the newer
        // clear is still pending. It must not confirm the newer request.
        publisher.record_ack(
            DesiredActivity {
                app_id: APP_A.to_string(),
                activity: None,
                serial: stale_serial,
            },
            10_000,
        );
        let status = publisher.status();
        assert!(status.clear_pending);
        assert_eq!(
            status.clear_ack_at,
            Some(4_000),
            "the stale acknowledgement must not become the newer clear's ack"
        );
    }

    #[test]
    fn selection_change_during_outage_publishes_only_the_latest_authorized_activity() {
        let mut publisher = publisher(0);
        // The first eligible publish fails and drops the connection.
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.set_activity(APP_A, Some(activity("first")), 0);
        assert_eq!(publisher.status().state, PublisherState::Backoff);
        assert!(publisher.transport_mut().sends.is_empty());

        // A new selection queues during the outage, without bypassing backoff.
        publisher.set_activity(APP_A, Some(activity("latest")), 500);
        assert!(publisher.transport_mut().sends.is_empty());
        let retry_at = publisher.status().next_attempt_at.unwrap();
        publisher.tick(retry_at);
        let sends = &publisher.transport_mut().sends;
        assert_eq!(sends.len(), 1, "only the latest intent may reach the wire");
        assert_eq!(
            sends[0].1.as_ref().and_then(|a| a.details.as_deref()),
            Some("latest")
        );
        assert_eq!(publisher.status().state, PublisherState::Ready);
        assert!(!publisher.status().publication_pending);

        // A delayed retry tick must not add a second or stale frame.
        publisher.tick(30_000);
        assert_eq!(publisher.transport_mut().sends.len(), 1);
        publisher.set_activity(APP_A, Some(activity("later")), 40_000);
        assert_eq!(
            publisher
                .transport_mut()
                .sends
                .last()
                .and_then(|(_, a)| a.as_ref())
                .and_then(|a| a.details.as_deref()),
            Some("later")
        );
    }

    #[test]
    fn clear_during_outage_never_resurrects_activity_after_reconnect() {
        let mut publisher = publisher(0);
        publisher.set_activity(APP_A, Some(activity("aa")), 0);
        assert_eq!(publisher.status().state, PublisherState::Ready);
        // The pipe accepts the clear request and then fails the write. The clear
        // must stay unresolved rather than claiming a remote state it never saw.
        publisher.transport_mut().write_timeout = true;
        publisher.clear(ClearCause::User, 5_000);
        let pending = publisher.status();
        assert_eq!(pending.state, PublisherState::Backoff);
        assert!(pending.clear_pending, "the clear is not acknowledged yet");
        assert!(
            pending.clear_unconfirmed,
            "an outage cannot confirm a clear"
        );
        assert_eq!(pending.clear_ack_at, None);
        assert!(pending.publication_pending);

        // Reconnect after the bounded backoff: only the clear is dispatched and
        // the previous activity is not resurrected.
        publisher.transport_mut().write_timeout = false;
        publisher.tick(30_000);
        let recovered = publisher.status();
        assert!(!recovered.clear_pending);
        assert!(recovered.clear_ack_at.is_some());
        assert!(!recovered.publication_pending);
        let sends = &publisher.transport_mut().sends;
        assert!(
            sends.last().map(|(_, a)| a.is_none()).unwrap_or(false),
            "the last frame after recovery must be a clear"
        );
        let last_clear = sends.iter().rposition(|(_, a)| a.is_none()).unwrap();
        assert!(
            sends[last_clear..].iter().all(|(_, a)| a.is_none()),
            "no activity frame may follow the acknowledged clear"
        );
        assert_eq!(
            sends
                .iter()
                .filter(|(_, a)| a.as_ref().and_then(|x| x.details.as_deref()) == Some("aa"))
                .count(),
            1,
            "the revoked activity must not be replayed after the outage"
        );
    }
}
