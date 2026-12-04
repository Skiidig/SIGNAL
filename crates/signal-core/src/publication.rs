//! Publication linearization gate.
//!
//! A configuration revision becomes effective at the moment a config write
//! bumps the gate. The publisher may only dispatch while holding a permit for
//! the revision it built under. The mutex orders the revision bump against
//! permit acquisition, so no old-revision dispatch can *start* after the
//! boundary.
//!
//! The gate must be acquired **after** any blocking connection/handshake work:
//! a handshake is not a dispatch. If a policy revision moves during the
//! handshake, the post-connect permit acquisition fails and the stale payload
//! never reaches the wire. A dispatch that is already in flight when a revision
//! moves is allowed to finish and is corrected afterwards; its permit marks the
//! gate dirty.

use std::sync::{Arc, Mutex};

#[derive(Debug)]
struct GateState {
    revision: u64,
    applied: u64,
    in_flight: bool,
    dirty: bool,
}

pub struct PublicationGate {
    state: Mutex<GateState>,
}

/// An owned permit. Holding it means a publication is in flight under
/// `revision`; dropping it settles the in-flight marker and records a policy
/// race when the revision moved meanwhile.
pub struct PublicationPermit {
    gate: Arc<PublicationGate>,
    revision: u64,
}

impl PublicationGate {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(GateState {
                revision: 0,
                applied: 0,
                in_flight: false,
                dirty: false,
            }),
        })
    }

    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    /// Starts a dispatch for `revision`. Returns `None` when the revision is no
    /// longer current or another dispatch is already in flight. Call this only
    /// after any blocking connection work has completed.
    pub fn begin(self: &Arc<Self>, revision: u64) -> Option<PublicationPermit> {
        let mut state = self.lock();
        if state.revision != revision || state.in_flight {
            return None;
        }
        state.in_flight = true;
        Some(PublicationPermit {
            gate: self.clone(),
            revision,
        })
    }

    /// Makes a new configuration revision effective. Returns the new revision.
    pub fn bump(&self) -> u64 {
        let mut state = self.lock();
        state.revision = state.revision.wrapping_add(1);
        state.applied = state.revision.wrapping_sub(1);
        if state.in_flight {
            state.dirty = true;
        }
        state.revision
    }

    /// True when a dispatch was in flight while the revision changed. The
    /// owner must correct the remote state before it can report the new policy
    /// settled.
    pub fn take_dirty(&self) -> bool {
        let mut state = self.lock();
        std::mem::take(&mut state.dirty)
    }

    pub fn is_dirty(&self) -> bool {
        self.lock().dirty
    }

    /// Marks `revision` as fully reconciled with the transport. A later revision
    /// bump invalidates this immediately.
    pub fn mark_applied(&self, revision: u64) {
        let mut state = self.lock();
        if state.revision == revision && !state.dirty {
            state.applied = revision;
        }
    }

    /// True until the current revision has been fully reconciled.
    pub fn pending(&self) -> bool {
        let state = self.lock();
        state.dirty || state.applied != state.revision
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}

impl Drop for PublicationPermit {
    fn drop(&mut self) {
        let mut state = self.gate.lock();
        state.in_flight = false;
        if state.revision != self.revision {
            state.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn old_revision_cannot_start_after_the_boundary() {
        let gate = PublicationGate::new();
        let permit = gate.begin(0).expect("initial revision");
        let revision = gate.bump();
        assert_eq!(revision, 1);
        assert!(
            gate.begin(0).is_none(),
            "old revision must not start after the bump"
        );
        drop(permit);
        assert!(gate.take_dirty());
        assert!(gate.begin(0).is_none());
        assert!(gate.begin(1).is_some());
    }

    #[test]
    fn live_permit_blocks_a_second_dispatch() {
        let gate = PublicationGate::new();
        let _first = gate.begin(0).expect("first");
        assert!(gate.begin(0).is_none());
    }

    #[test]
    fn policy_race_is_recorded_only_when_a_dispatch_was_in_flight() {
        let gate = PublicationGate::new();
        let revision = gate.bump();
        assert!(!gate.take_dirty());
        assert!(gate.pending());
        gate.mark_applied(revision);
        assert!(!gate.pending());
        let permit = gate.begin(revision).expect("current");
        let next = gate.bump();
        assert!(gate.is_dirty());
        drop(permit);
        assert!(gate.take_dirty());
        assert!(gate.pending());
        gate.mark_applied(next);
        assert!(!gate.pending());
    }

    #[test]
    fn applied_revision_is_ignored_when_a_newer_revision_exists() {
        let gate = PublicationGate::new();
        let first = gate.bump();
        let second = gate.bump();
        gate.mark_applied(first);
        assert!(gate.pending());
        gate.mark_applied(second);
        assert!(!gate.pending());
    }

    #[test]
    fn rapid_toggles_never_revalidate_an_old_revision() {
        let gate = PublicationGate::new();
        let mut revisions = vec![gate.revision()];
        for _ in 0..16 {
            revisions.push(gate.bump());
        }
        for revision in &revisions[..revisions.len() - 1] {
            assert!(
                gate.begin(*revision).is_none(),
                "revision {revision} must stay closed after later toggles"
            );
        }
        assert!(gate.begin(*revisions.last().unwrap()).is_some());
    }

    #[test]
    fn deterministic_race_between_dispatch_and_config_commit() {
        let gate = PublicationGate::new();
        let (started_tx, started_rx) = mpsc::channel();
        let (bumped_tx, bumped_rx) = mpsc::channel();
        let worker_gate = gate.clone();
        let worker = std::thread::spawn(move || {
            let permit = worker_gate.begin(0).expect("dispatch starts at rev 0");
            started_tx.send(()).unwrap();
            bumped_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("config commit happens while the send is in flight");
            drop(permit);
            worker_gate
        });
        started_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("dispatch started");
        let new_revision = gate.bump();
        bumped_tx.send(()).unwrap();
        let gate = worker.join().expect("worker");
        assert!(gate.take_dirty());
        assert!(gate.begin(0).is_none());
        assert!(gate.begin(new_revision).is_some());
    }

    #[test]
    fn a_connect_time_bump_leaves_no_open_dispatch_boundary() {
        let gate = PublicationGate::new();
        // A handshake started for revision 0. No permit is held during the
        // handshake; the revision moves before the post-connect boundary.
        gate.bump();
        assert!(
            gate.begin(0).is_none(),
            "the post-connect boundary must reject the old revision"
        );
        assert!(gate.begin(1).is_some(), "the rebuilt dispatch may proceed");
    }
}
