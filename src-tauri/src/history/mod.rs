//! Synthetic in-memory history consumer for T013 / FX-H1.
//!
//! This module is a standalone fixture. It is not registered in the
//! application, has no producer, and performs no file, network, process,
//! environment or system-clock I/O. Every timestamp and every opaque interval
//! token is supplied by the test fixture.
//!
//! Coordinator T013 semantics:
//! - Default off. [`HistoryConsumer::new`] starts disabled and empty.
//! - AMWin auto-pause and pin termination close the prior eligible interval.
//! - Privacy, exclusion and revocation discard the open interval and win over
//!   a simultaneous normal close.
//! - Interval IDs are opaque `(fixture epoch, fixture token)` values. They are
//!   never derived from application identity or time.
//! - There is no replay. Duplicate, stale, wrong-handle or reused-token input
//!   is rejected without appending a completed interval.
//!
//! Retained data is one [`CompletedInterval`] per normal close. The record has
//! no strings, paths, process facts or application identity. A normal close may
//! be dropped immediately by the 30-day or 10,000-record retention policy.
//!
//! The test harness lives in the sibling `tests.rs` and compiles this file as a
//! test-local module via `#[path]`. There is no `cfg(test)` registration in the
//! application and no Cargo target for this slice.

#![forbid(unsafe_code)]

use std::collections::VecDeque;

/// Synthetic retention window: 30 days in milliseconds.
pub(crate) const RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1_000;

/// Maximum retained completed intervals.
pub(crate) const MAX_COMPLETED: usize = 10_000;

/// Maximum pending input cues. This is a fixture-only memory bound; the data
/// model requires temporary state to be bounded but does not name a number.
pub(crate) const MAX_PENDING: usize = 64;

/// Opaque fixture profile reference. It is not a profile ID, display name,
/// install key or Discord application ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProfileRef(u32);

impl ProfileRef {
    pub(crate) const fn new(value: u32) -> Self {
        Self(value)
    }

    pub(crate) const fn value(self) -> u32 {
        self.0
    }
}

/// Opaque interval identity: fixture epoch plus fixture-assigned token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IntervalId {
    epoch: u64,
    token: u64,
}

impl IntervalId {
    pub(crate) const fn epoch(self) -> u64 {
        self.epoch
    }

    pub(crate) const fn token(self) -> u64 {
        self.token
    }
}

/// Opaque handle for the currently open interval. A handle is only valid for
/// the open interval and barrier that produced it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IntervalHandle {
    id: IntervalId,
    barrier: u64,
}

impl IntervalHandle {
    pub(crate) const fn id(self) -> IntervalId {
        self.id
    }
}

/// A normal end of an eligible interval. These reasons close and retain, or
/// immediately expire, the interval. They never discard it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NormalEnd {
    Pause,
    /// An engine eligibility decision. It is not a Discord acknowledgement.
    ClearIntent,
    IdleSuppressed,
    ProcessExited,
    /// Coordinator T013: AMWin auto-pause closes the prior interval.
    AmwinAutoPause,
    /// Coordinator T013: pin termination closes the prior interval.
    PinTerminated,
}

/// A privacy or consent reason. These discard the open interval and override a
/// simultaneous normal close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiscardReason {
    Private,
    Excluded,
    Revoked,
}

/// Input cue. `seq` is the fixture's monotonic input sequence; it is not an
/// interval ID and is not derived from time or application identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CueKind {
    Start {
        /// Fixture-assigned opaque interval token. Must increase per consumer.
        token: u64,
        profile_ref: Option<ProfileRef>,
        at_utc_ms: i64,
    },
    Switch {
        /// Fixture-assigned token for the interval opened by this switch. It is
        /// ignored when `profile_ref` is `None`, because no interval opens.
        token: u64,
        profile_ref: Option<ProfileRef>,
        at_utc_ms: i64,
        elapsed_ms: u64,
    },
    End {
        handle: Option<IntervalHandle>,
        normal: Option<NormalEnd>,
        discard: Option<DiscardReason>,
        at_utc_ms: i64,
        elapsed_ms: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cue {
    pub(crate) seq: u64,
    pub(crate) kind: CueKind,
}

impl Cue {
    pub(crate) const fn new(seq: u64, kind: CueKind) -> Self {
        Self { seq, kind }
    }
}

/// One retained completed interval. `Copy` is intentional: the record cannot
/// contain an owned string, path or collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CompletedInterval {
    pub(crate) id: IntervalId,
    pub(crate) profile_ref: Option<ProfileRef>,
    pub(crate) opened_at_ms: i64,
    pub(crate) closed_at_ms: i64,
    pub(crate) elapsed_ms: u64,
}

/// Result of enqueueing input. It does not describe the eventual apply outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnqueueOutcome {
    Queued,
    Disabled,
    QueueFull,
    /// The sequence was already seen or passed. Input is never replayed.
    Stale,
}

/// Result of applying one pending cue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CueOutcome {
    Opened(IntervalHandle),
    /// Normal close. `retained` is false when retention removed it immediately.
    Closed {
        id: IntervalId,
        retained: bool,
    },
    Discarded {
        id: IntervalId,
    },
    Switched {
        closed: Option<IntervalId>,
        opened: Option<IntervalHandle>,
    },
    AlreadyOpen,
    NoOpenInterval,
    HandleMismatch,
    /// Duplicate/out-of-date cue, stale barrier or reused interval token.
    /// No state changed.
    StaleCue,
    /// Neither a normal end nor a discard reason was supplied.
    EmptyEnd,
}

#[derive(Clone, Copy, Debug)]
struct OpenInterval {
    id: IntervalId,
    profile_ref: Option<ProfileRef>,
    opened_at_ms: i64,
}

#[derive(Clone, Copy, Debug)]
struct PendingCue {
    barrier: u64,
    cue: Cue,
}

pub(crate) struct HistoryConsumer {
    epoch: u64,
    enabled: bool,
    barrier: u64,
    last_interval_token: u64,
    last_enqueued_seq: u64,
    last_applied_seq: u64,
    max_seen_now_ms: i64,
    open: Option<OpenInterval>,
    completed: Vec<CompletedInterval>,
    pending: VecDeque<PendingCue>,
}

impl HistoryConsumer {
    /// Creates a disabled, empty consumer. The epoch is supplied by the
    /// fixture and is opaque to this module.
    pub(crate) fn new(instance_epoch: u64) -> Self {
        Self {
            epoch: instance_epoch,
            enabled: false,
            barrier: 0,
            last_interval_token: 0,
            last_enqueued_seq: 0,
            last_applied_seq: 0,
            max_seen_now_ms: i64::MIN,
            open: None,
            completed: Vec::new(),
            pending: VecDeque::new(),
        }
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(crate) fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn retained_len(&self) -> usize {
        self.completed.len()
    }

    pub(crate) fn retained(&self) -> &[CompletedInterval] {
        &self.completed
    }

    pub(crate) fn current_handle(&self) -> Option<IntervalHandle> {
        self.open.map(|open| IntervalHandle {
            id: open.id,
            barrier: self.barrier,
        })
    }

    /// Explicit opt-in. Idempotent and never opens or backfills an interval.
    pub(crate) fn enable(&mut self) {
        if !self.enabled {
            self.enabled = true;
            self.barrier = self.barrier.saturating_add(1);
        }
    }

    /// Collection barrier. Drops queued and open input, preserves completed
    /// intervals until deletion or retention expiry, and rejects delayed input.
    pub(crate) fn opt_out(&mut self) {
        if !self.enabled && self.pending.is_empty() && self.open.is_none() {
            return;
        }
        self.enabled = false;
        self.barrier = self.barrier.saturating_add(1);
        self.pending.clear();
        self.open = None;
    }

    pub(crate) fn enqueue(&mut self, cue: Cue) -> EnqueueOutcome {
        if !self.enabled {
            return EnqueueOutcome::Disabled;
        }
        if cue.seq <= self.last_enqueued_seq {
            return EnqueueOutcome::Stale;
        }
        if self.pending.len() >= MAX_PENDING {
            return EnqueueOutcome::QueueFull;
        }
        self.last_enqueued_seq = cue.seq;
        self.pending.push_back(PendingCue {
            barrier: self.barrier,
            cue,
        });
        EnqueueOutcome::Queued
    }

    /// Apply queued input in sequence order. `now_ms` is the artificial
    /// retention clock and is independent of the event timestamps in cues.
    pub(crate) fn flush(&mut self, now_ms: i64) -> Vec<CueOutcome> {
        self.observe_now(now_ms);
        if !self.enabled {
            self.pending.clear();
            self.apply_retention();
            return Vec::new();
        }

        let pending = std::mem::take(&mut self.pending);
        let mut outcomes = Vec::with_capacity(pending.len());
        for item in pending {
            if item.barrier != self.barrier || item.cue.seq <= self.last_applied_seq {
                outcomes.push(CueOutcome::StaleCue);
                continue;
            }
            let outcome = self.apply(item.cue);
            self.last_applied_seq = item.cue.seq;
            outcomes.push(outcome);
        }
        self.apply_retention();
        outcomes
    }

    /// Lazy retention tick for tests and for periods with no input.
    pub(crate) fn expire(&mut self, now_ms: i64) -> usize {
        self.observe_now(now_ms);
        let before = self.completed.len();
        self.apply_retention();
        before - self.completed.len()
    }

    /// Delete every synthetic record, including the open interval and pending
    /// input. Counters and the fixture epoch are intentionally retained so old
    /// input cannot resurrect deleted data.
    pub(crate) fn delete_all(&mut self) -> usize {
        let removed = self.completed.len() + self.pending.len() + usize::from(self.open.is_some());
        self.completed.clear();
        self.pending.clear();
        self.open = None;
        removed
    }

    /// Scoped deletion by opaque fixture profile reference. Records without a
    /// profile reference are only removable with [`Self::delete_all`].
    pub(crate) fn delete_profile(&mut self, target: ProfileRef) -> usize {
        let before_completed = self.completed.len();
        self.completed
            .retain(|record| record.profile_ref != Some(target));
        let mut removed = before_completed - self.completed.len();

        let mut deleted_open = None;
        if let Some(open) = self.open {
            if open.profile_ref == Some(target) {
                deleted_open = Some(open.id);
                self.open = None;
                removed += 1;
            }
        }

        let before_pending = self.pending.len();
        self.pending.retain(|item| {
            if let CueKind::End {
                handle: Some(handle),
                ..
            } = item.cue.kind
            {
                if Some(handle.id()) == deleted_open {
                    return false;
                }
            }
            match item.cue.kind {
                CueKind::Start {
                    profile_ref: Some(profile),
                    ..
                } => profile != target,
                CueKind::Switch {
                    profile_ref: Some(profile),
                    ..
                } => profile != target,
                _ => true,
            }
        });
        removed += before_pending - self.pending.len();
        removed
    }

    fn observe_now(&mut self, now_ms: i64) {
        if now_ms > self.max_seen_now_ms {
            self.max_seen_now_ms = now_ms;
        }
    }

    fn can_open_with_token(&self, token: u64) -> bool {
        token > self.last_interval_token
    }

    /// Caller must have validated the token with [`Self::can_open_with_token`].
    fn open_interval_unchecked(
        &mut self,
        profile_ref: Option<ProfileRef>,
        at_utc_ms: i64,
        token: u64,
    ) -> IntervalHandle {
        self.last_interval_token = token;
        let id = IntervalId {
            epoch: self.epoch,
            token,
        };
        self.open = Some(OpenInterval {
            id,
            profile_ref,
            opened_at_ms: at_utc_ms,
        });
        IntervalHandle {
            id,
            barrier: self.barrier,
        }
    }

    fn apply(&mut self, cue: Cue) -> CueOutcome {
        match cue.kind {
            CueKind::Start {
                token,
                profile_ref,
                at_utc_ms,
            } => {
                if self.open.is_some() {
                    return CueOutcome::AlreadyOpen;
                }
                if !self.can_open_with_token(token) {
                    return CueOutcome::StaleCue;
                }
                CueOutcome::Opened(self.open_interval_unchecked(profile_ref, at_utc_ms, token))
            }
            CueKind::Switch {
                token,
                profile_ref,
                at_utc_ms,
                elapsed_ms,
            } => {
                if self.open.is_none() && profile_ref.is_none() {
                    return CueOutcome::NoOpenInterval;
                }
                if profile_ref.is_some() && !self.can_open_with_token(token) {
                    // Do not partially apply a stale switch: the prior interval
                    // stays open and the new interval is not created.
                    return CueOutcome::StaleCue;
                }
                let closed = match self.open.take() {
                    Some(open) => {
                        let id = open.id;
                        self.record_close(open, at_utc_ms, elapsed_ms);
                        Some(id)
                    }
                    None => None,
                };
                let opened = match profile_ref {
                    Some(profile_ref) => {
                        Some(self.open_interval_unchecked(Some(profile_ref), at_utc_ms, token))
                    }
                    None => None,
                };
                CueOutcome::Switched { closed, opened }
            }
            CueKind::End {
                handle,
                normal,
                discard,
                at_utc_ms,
                elapsed_ms,
            } => {
                if normal.is_none() && discard.is_none() {
                    return CueOutcome::EmptyEnd;
                }
                let open = match self.open {
                    Some(open) => open,
                    None => return CueOutcome::NoOpenInterval,
                };
                if let Some(handle) = handle {
                    if Some(handle) != self.current_handle() {
                        return CueOutcome::HandleMismatch;
                    }
                }
                self.open = None;
                if discard.is_some() {
                    // Privacy/exclusion/revocation wins over a simultaneous
                    // normal close, including AMWin auto-pause and pin end.
                    CueOutcome::Discarded { id: open.id }
                } else {
                    let retained = self.record_close(open, at_utc_ms, elapsed_ms);
                    CueOutcome::Closed {
                        id: open.id,
                        retained,
                    }
                }
            }
        }
    }

    fn record_close(&mut self, open: OpenInterval, closed_at_ms: i64, elapsed_ms: u64) -> bool {
        let id = open.id;
        let record = CompletedInterval {
            id,
            profile_ref: open.profile_ref,
            opened_at_ms: open.opened_at_ms,
            closed_at_ms,
            elapsed_ms,
        };
        let key = (record.closed_at_ms, record.id.token());
        let position = self
            .completed
            .partition_point(|existing| (existing.closed_at_ms, existing.id.token()) < key);
        self.completed.insert(position, record);
        self.apply_retention();
        self.completed.iter().any(|existing| existing.id == id)
    }

    fn apply_retention(&mut self) {
        let now = self.max_seen_now_ms;
        let expired = self
            .completed
            .iter()
            .take_while(|record| now.saturating_sub(record.closed_at_ms) >= RETENTION_MS)
            .count();
        if expired > 0 {
            let _ = self.completed.drain(..expired);
        }
        if self.completed.len() > MAX_COMPLETED {
            let excess = self.completed.len() - MAX_COMPLETED;
            let _ = self.completed.drain(..excess);
        }
    }
}
