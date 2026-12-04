//! Deterministic mock transport used by unit tests and by SIGNAL's simulated
//! mode. It never touches a Discord pipe.

use crate::activity::Activity;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportErrorKind {
    Unavailable,
    Timeout,
    Rejected,
    /// Discord's rolling rate limit (for example RPC 4002/5011). This is not a
    /// payload rejection and must not disable dynamic naming.
    RateLimited,
    Protocol,
    Io,
    /// Unrecoverable (for example CLOSE 4000 INVALID_CLIENTID). Do not retry.
    Fatal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportError {
    pub kind: TransportErrorKind,
    pub message: String,
}

impl TransportError {
    pub fn new(kind: TransportErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for TransportError {}

/// The app-side pipe implements this. The frontend and adapters never see it.
pub trait DiscordTransport {
    fn connect(&mut self, app_id: &str, now_ms: i64) -> Result<(), TransportError>;
    fn send_activity(
        &mut self,
        pid: u32,
        activity: Option<&Activity>,
        now_ms: i64,
    ) -> Result<(), TransportError>;
    fn shutdown(&mut self, now_ms: i64);

    /// Bounded health probe. Drains frames already available on the socket and
    /// reports whether the peer is still connected, so a silently closed pipe is
    /// detected without waiting for the next publish.
    fn poll(&mut self, _now_ms: i64) -> Result<TransportHealth, TransportError> {
        Ok(TransportHealth::Alive)
    }

    /// True for the labelled simulated transport. Remote truth learned on one
    /// transport must never authorise a clear or deduplication decision on the
    /// other (in particular the mock sentinel must never reach Live Discord).
    fn is_simulated(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportHealth {
    Alive,
    Closed,
}

#[derive(Clone, Debug, Default)]
pub struct MockTransport {
    pub connects: Vec<String>,
    pub sends: Vec<(u32, Option<Activity>)>,
    pub shutdowns: u32,
    pub connect_failures_remaining: u32,
    pub send_failures_remaining: u32,
    pub fatal_connect: bool,
    pub connected: bool,
    /// Defaults to false for `Default`, but `new()` selects the labelled
    /// simulated transport. Tests may set this to false to emulate Live for
    /// transport-boundary checks without opening a pipe.
    pub simulated: bool,
    /// Simulates the peer closing the pipe; the next health probe reports it.
    pub peer_closed: bool,
    /// Simulates a write that never drains; sends fail with a timeout.
    pub write_timeout: bool,
    /// Simulates a frame that reaches the peer but whose acknowledgement never
    /// arrives. The send is recorded, then the connection is reported lost.
    pub ack_failure_after_write: bool,
    /// Rejects only activities that carry the undocumented dynamic title.
    pub reject_named_activity: bool,
    /// Simulates Discord's rolling rate limit; the next N sends fail with
    /// `RateLimited` and are not recorded.
    pub rate_limit_failures_remaining: u32,
}

impl MockTransport {
    pub fn new() -> Self {
        Self {
            simulated: true,
            ..Self::default()
        }
    }
}

impl DiscordTransport for MockTransport {
    fn connect(&mut self, app_id: &str, _now_ms: i64) -> Result<(), TransportError> {
        if self.fatal_connect {
            return Err(TransportError::new(
                TransportErrorKind::Fatal,
                "simulated invalid client ID",
            ));
        }
        if self.connect_failures_remaining > 0 {
            self.connect_failures_remaining -= 1;
            return Err(TransportError::new(
                TransportErrorKind::Unavailable,
                "simulated Discord pipe unavailable",
            ));
        }
        self.connects.push(app_id.to_string());
        self.connected = true;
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
                "simulated pipe is not connected",
            ));
        }
        if self.write_timeout {
            self.connected = false;
            return Err(TransportError::new(
                TransportErrorKind::Timeout,
                "simulated write timed out",
            ));
        }
        if self.rate_limit_failures_remaining > 0 {
            self.rate_limit_failures_remaining -= 1;
            self.connected = false;
            return Err(TransportError::new(
                TransportErrorKind::RateLimited,
                "simulated Discord rate limit",
            ));
        }
        if self.reject_named_activity
            && activity
                .and_then(|activity| activity.name.as_ref())
                .is_some()
        {
            self.connected = false;
            return Err(TransportError::new(
                TransportErrorKind::Rejected,
                "simulated dynamic name rejection",
            ));
        }
        if self.send_failures_remaining > 0 {
            self.send_failures_remaining -= 1;
            self.connected = false;
            return Err(TransportError::new(
                TransportErrorKind::Io,
                "simulated write failure",
            ));
        }
        if self.ack_failure_after_write {
            self.sends.push((pid, activity.cloned()));
            self.connected = false;
            return Err(TransportError::new(
                TransportErrorKind::Timeout,
                "simulated missing acknowledgement",
            ));
        }
        self.sends.push((pid, activity.cloned()));
        Ok(())
    }

    fn shutdown(&mut self, _now_ms: i64) {
        if self.connected {
            self.shutdowns += 1;
            self.connected = false;
        }
    }

    fn poll(&mut self, _now_ms: i64) -> Result<TransportHealth, TransportError> {
        if self.peer_closed || !self.connected {
            self.connected = false;
            return Ok(TransportHealth::Closed);
        }
        Ok(TransportHealth::Alive)
    }

    fn is_simulated(&self) -> bool {
        self.simulated
    }
}
