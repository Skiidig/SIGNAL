//! Standalone FX-H1 harness for the synthetic history consumer.
//!
//! This file is compiled directly by:
//!
//! ```text
//! rustc --edition 2021 --test --crate-name signal_history_fixture -D warnings \
//!   -o <temporary-output>/history-tests.exe src-tauri/src/history/tests.rs
//! ```
//!
//! It is not a Cargo target and is not referenced by `lib.rs` or `main.rs`.
//! The `#[path]` declaration below is test-local; it is not application
//! registration and does not add `cfg(test)` to the application.
//!
//! Every timestamp and every profile reference is an artificial fixture value.

#![forbid(unsafe_code)]

#[path = "mod.rs"]
mod history;

use history::{
    CompletedInterval, Cue, CueKind, CueOutcome, DiscardReason, EnqueueOutcome, HistoryConsumer,
    IntervalHandle, NormalEnd, ProfileRef, MAX_COMPLETED, MAX_PENDING, RETENTION_MS,
};

const A: ProfileRef = ProfileRef::new(1);
const B: ProfileRef = ProfileRef::new(2);
const T0: i64 = 1_700_000_000_000;

struct Fixture {
    c: HistoryConsumer,
    next_seq: u64,
    next_token: u64,
}

impl Fixture {
    fn new(epoch: u64) -> Self {
        Self {
            c: HistoryConsumer::new(epoch),
            next_seq: 1,
            next_token: 1,
        }
    }

    fn enable(&mut self) {
        self.c.enable();
    }

    fn seq(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        seq
    }

    fn token(&mut self) -> u64 {
        let token = self.next_token;
        self.next_token = self.next_token.saturating_add(1);
        token
    }

    fn enqueue(&mut self, kind: CueKind) -> EnqueueOutcome {
        let seq = self.seq();
        self.c.enqueue(Cue::new(seq, kind))
    }

    fn start(&mut self, profile_ref: Option<ProfileRef>, at_utc_ms: i64) -> IntervalHandle {
        let token = self.token();
        let outcome = self.enqueue(CueKind::Start {
            token,
            profile_ref,
            at_utc_ms,
        });
        assert_eq!(outcome, EnqueueOutcome::Queued);
        let outcomes = self.c.flush(at_utc_ms);
        match outcomes.as_slice() {
            [CueOutcome::Opened(handle)] => *handle,
            other => panic!("expected one opened interval, got {other:?}"),
        }
    }

    fn close(
        &mut self,
        handle: IntervalHandle,
        reason: NormalEnd,
        at_utc_ms: i64,
        elapsed_ms: u64,
    ) -> CueOutcome {
        self.close_with_now(handle, reason, at_utc_ms, elapsed_ms, at_utc_ms)
    }

    fn close_with_now(
        &mut self,
        handle: IntervalHandle,
        reason: NormalEnd,
        at_utc_ms: i64,
        elapsed_ms: u64,
        now_ms: i64,
    ) -> CueOutcome {
        let outcome = self.enqueue(CueKind::End {
            handle: Some(handle),
            normal: Some(reason),
            discard: None,
            at_utc_ms,
            elapsed_ms,
        });
        assert_eq!(outcome, EnqueueOutcome::Queued);
        let outcomes = self.c.flush(now_ms);
        assert_eq!(outcomes.len(), 1, "expected one end outcome: {outcomes:?}");
        outcomes[0]
    }

    fn discard(
        &mut self,
        handle: IntervalHandle,
        reason: DiscardReason,
        at_utc_ms: i64,
    ) -> CueOutcome {
        let outcome = self.enqueue(CueKind::End {
            handle: Some(handle),
            normal: None,
            discard: Some(reason),
            at_utc_ms,
            elapsed_ms: 0,
        });
        assert_eq!(outcome, EnqueueOutcome::Queued);
        let outcomes = self.c.flush(at_utc_ms);
        assert_eq!(
            outcomes.len(),
            1,
            "expected one discard outcome: {outcomes:?}"
        );
        outcomes[0]
    }

    fn simultaneous(
        &mut self,
        handle: IntervalHandle,
        normal: NormalEnd,
        discard: DiscardReason,
        at_utc_ms: i64,
        elapsed_ms: u64,
    ) -> CueOutcome {
        let outcome = self.enqueue(CueKind::End {
            handle: Some(handle),
            normal: Some(normal),
            discard: Some(discard),
            at_utc_ms,
            elapsed_ms,
        });
        assert_eq!(outcome, EnqueueOutcome::Queued);
        let outcomes = self.c.flush(at_utc_ms);
        assert_eq!(
            outcomes.len(),
            1,
            "expected one simultaneous outcome: {outcomes:?}"
        );
        outcomes[0]
    }

    fn switch(
        &mut self,
        profile_ref: Option<ProfileRef>,
        at_utc_ms: i64,
        elapsed_ms: u64,
    ) -> CueOutcome {
        // A switch that only closes does not open an interval, so it does not
        // consume a fixture token. The consumer ignores the token when there is
        // no profile reference.
        let token = if profile_ref.is_some() {
            self.token()
        } else {
            0
        };
        let outcome = self.enqueue(CueKind::Switch {
            token,
            profile_ref,
            at_utc_ms,
            elapsed_ms,
        });
        assert_eq!(outcome, EnqueueOutcome::Queued);
        let outcomes = self.c.flush(at_utc_ms);
        assert_eq!(
            outcomes.len(),
            1,
            "expected one switch outcome: {outcomes:?}"
        );
        outcomes[0]
    }
}

#[test]
fn default_off_accepts_no_input() {
    let mut c = HistoryConsumer::new(7);
    assert!(!c.is_enabled());
    assert_eq!(c.retained_len(), 0);
    assert_eq!(c.pending_len(), 0);

    let cue = Cue::new(
        1,
        CueKind::Start {
            token: 1,
            profile_ref: Some(A),
            at_utc_ms: T0,
        },
    );
    assert_eq!(c.enqueue(cue), EnqueueOutcome::Disabled);
    assert_eq!(c.pending_len(), 0);
    assert!(c.flush(T0).is_empty());
    assert_eq!(c.retained_len(), 0);
    assert!(!c.is_open());
}

#[test]
fn enable_does_not_auto_open_or_backfill() {
    let mut c = HistoryConsumer::new(7);
    c.enable();
    assert!(c.is_enabled());
    assert!(!c.is_open());
    assert_eq!(c.retained_len(), 0);
    assert!(c.flush(T0).is_empty());
    assert_eq!(c.retained_len(), 0);
}

#[test]
fn start_and_normal_close_retain_one_interval() {
    let mut fx = Fixture::new(7);
    fx.enable();
    let handle = fx.start(Some(A), T0);
    assert_eq!(handle.id().epoch(), 7);
    assert_eq!(handle.id().token(), 1);

    let outcome = fx.close(handle, NormalEnd::Pause, T0 + 500, 500);
    assert_eq!(
        outcome,
        CueOutcome::Closed {
            id: handle.id(),
            retained: true
        }
    );
    assert_eq!(fx.c.retained_len(), 1);
    let record = fx.c.retained()[0];
    assert_eq!(record.id, handle.id());
    assert_eq!(record.profile_ref, Some(A));
    assert_eq!(record.opened_at_ms, T0);
    assert_eq!(record.closed_at_ms, T0 + 500);
    assert_eq!(record.elapsed_ms, 500);
    assert!(!fx.c.is_open());
}

#[test]
fn fixture_assigned_ids_ignore_time() {
    let mut fx = Fixture::new(11);
    fx.enable();
    let first = fx.start(Some(A), T0);
    fx.close(first, NormalEnd::Pause, T0 + 1, 1);

    let second = fx.start(Some(A), T0 - 10_000);
    assert_eq!(second.id().epoch(), 11);
    assert_eq!(second.id().token(), 2);
    assert_ne!(first.id(), second.id());
}

#[test]
fn duplicate_start_does_not_open_twice() {
    let mut fx = Fixture::new(7);
    fx.enable();
    let first = fx.start(Some(A), T0);

    let token = fx.token();
    let outcome = fx.enqueue(CueKind::Start {
        token,
        profile_ref: Some(A),
        at_utc_ms: T0 + 1,
    });
    assert_eq!(outcome, EnqueueOutcome::Queued);
    let outcomes = fx.c.flush(T0 + 1);
    assert_eq!(outcomes, vec![CueOutcome::AlreadyOpen]);
    assert_eq!(fx.c.current_handle(), Some(first));
    assert_eq!(fx.c.retained_len(), 0);

    let closed = fx.close(first, NormalEnd::Pause, T0 + 2, 2);
    assert!(matches!(closed, CueOutcome::Closed { retained: true, .. }));
    assert_eq!(fx.c.retained_len(), 1);
}

#[test]
fn duplicate_close_does_not_append_another_record() {
    let mut fx = Fixture::new(7);
    fx.enable();
    let handle = fx.start(Some(A), T0);
    let first = fx.close(handle, NormalEnd::Pause, T0 + 10, 10);
    assert!(matches!(first, CueOutcome::Closed { retained: true, .. }));

    let duplicate = fx.enqueue(CueKind::End {
        handle: Some(handle),
        normal: Some(NormalEnd::Pause),
        discard: None,
        at_utc_ms: T0 + 20,
        elapsed_ms: 20,
    });
    assert_eq!(duplicate, EnqueueOutcome::Queued);
    let outcomes = fx.c.flush(T0 + 20);
    assert_eq!(outcomes, vec![CueOutcome::NoOpenInterval]);
    assert_eq!(fx.c.retained_len(), 1);
    assert!(!fx.c.is_open());
}

#[test]
fn reused_interval_token_is_rejected() {
    let mut fx = Fixture::new(7);
    fx.enable();
    let first = fx.start(Some(A), T0);
    fx.close(first, NormalEnd::Pause, T0 + 1, 1);

    let seq = fx.seq();
    let cue = Cue::new(
        seq,
        CueKind::Start {
            token: first.id().token(),
            profile_ref: Some(B),
            at_utc_ms: T0 + 2,
        },
    );
    assert_eq!(fx.c.enqueue(cue), EnqueueOutcome::Queued);
    let outcomes = fx.c.flush(T0 + 2);
    assert_eq!(outcomes, vec![CueOutcome::StaleCue]);
    assert!(!fx.c.is_open());
    assert_eq!(fx.c.retained_len(), 1);
}

#[test]
fn stale_and_reordered_cues_do_not_append_records() {
    let mut fx = Fixture::new(7);
    fx.enable();
    let handle = fx.start(Some(A), T0);
    fx.close(handle, NormalEnd::Pause, T0 + 1, 1);

    let stale = Cue::new(
        2,
        CueKind::End {
            handle: Some(handle),
            normal: Some(NormalEnd::Pause),
            discard: None,
            at_utc_ms: T0 + 2,
            elapsed_ms: 2,
        },
    );
    assert_eq!(fx.c.enqueue(stale), EnqueueOutcome::Stale);
    assert_eq!(fx.c.retained_len(), 1);

    let newer = Cue::new(
        4,
        CueKind::Start {
            token: 2,
            profile_ref: Some(B),
            at_utc_ms: T0 + 3,
        },
    );
    let older = Cue::new(
        3,
        CueKind::Start {
            token: 3,
            profile_ref: Some(A),
            at_utc_ms: T0 + 3,
        },
    );
    assert_eq!(fx.c.enqueue(newer), EnqueueOutcome::Queued);
    assert_eq!(fx.c.enqueue(older), EnqueueOutcome::Stale);
    let outcomes = fx.c.flush(T0 + 3);
    assert_eq!(outcomes.len(), 1);
    assert!(matches!(outcomes[0], CueOutcome::Opened(_)));
    assert_eq!(fx.c.retained_len(), 1);
}

#[test]
fn switch_closes_prior_and_opens_next() {
    let mut fx = Fixture::new(7);
    fx.enable();
    let a = fx.start(Some(A), T0);

    let switched = fx.switch(Some(B), T0 + 100, 100);
    match switched {
        CueOutcome::Switched {
            closed: Some(closed),
            opened: Some(opened),
        } => {
            assert_eq!(closed, a.id());
            assert_eq!(opened.id().token(), 2);
            assert_ne!(opened.id(), a.id());
        }
        other => panic!("expected switch with close and open, got {other:?}"),
    }
    assert_eq!(fx.c.retained_len(), 1);
    assert_eq!(fx.c.retained()[0].profile_ref, Some(A));
    assert_eq!(fx.c.retained()[0].elapsed_ms, 100);

    let close_only = fx.switch(None, T0 + 200, 200);
    match close_only {
        CueOutcome::Switched {
            closed: Some(closed),
            opened: None,
        } => assert_eq!(closed.token(), 2),
        other => panic!("expected switch close only, got {other:?}"),
    }
    assert_eq!(fx.c.retained_len(), 2);
    assert!(!fx.c.is_open());

    assert_eq!(fx.switch(None, T0 + 300, 0), CueOutcome::NoOpenInterval);

    let reopened = fx.switch(Some(A), T0 + 400, 0);
    match reopened {
        CueOutcome::Switched {
            closed: None,
            opened: Some(handle),
        } => assert_eq!(handle.id().token(), 3),
        other => panic!("expected switch open only, got {other:?}"),
    }
    assert!(fx.c.is_open());
    assert_eq!(fx.c.retained_len(), 2);
}

#[test]
fn all_normal_end_reasons_close_the_prior_interval() {
    for reason in [
        NormalEnd::Pause,
        NormalEnd::ClearIntent,
        NormalEnd::IdleSuppressed,
        NormalEnd::ProcessExited,
        NormalEnd::AmwinAutoPause,
        NormalEnd::PinTerminated,
    ] {
        let mut fx = Fixture::new(1);
        fx.enable();
        let handle = fx.start(Some(A), T0);
        let outcome = fx.close(handle, reason, T0 + 10, 10);
        assert!(
            matches!(outcome, CueOutcome::Closed { retained: true, .. }),
            "reason {reason:?} should close and retain"
        );
        assert_eq!(fx.c.retained_len(), 1);
        assert!(!fx.c.is_open());
    }
}

#[test]
fn amwin_auto_pause_and_pin_termination_close_prior() {
    for reason in [NormalEnd::AmwinAutoPause, NormalEnd::PinTerminated] {
        let mut fx = Fixture::new(1);
        fx.enable();
        let handle = fx.start(Some(A), T0);
        let outcome = fx.close(handle, reason, T0 + 10, 10);
        assert!(
            matches!(outcome, CueOutcome::Closed { retained: true, .. }),
            "reason {reason:?} should close and retain"
        );
        assert_eq!(fx.c.retained_len(), 1);
        assert!(!fx.c.is_open());
    }
}

#[test]
fn privacy_exclusion_and_revocation_discard() {
    for reason in [
        DiscardReason::Private,
        DiscardReason::Excluded,
        DiscardReason::Revoked,
    ] {
        let mut fx = Fixture::new(1);
        fx.enable();
        let handle = fx.start(Some(A), T0);
        let outcome = fx.discard(handle, reason, T0 + 10);
        assert_eq!(outcome, CueOutcome::Discarded { id: handle.id() });
        assert_eq!(fx.c.retained_len(), 0);
        assert!(!fx.c.is_open());
    }
}

#[test]
fn discard_overrides_simultaneous_normal_close() {
    for (normal, discard) in [
        (NormalEnd::AmwinAutoPause, DiscardReason::Private),
        (NormalEnd::PinTerminated, DiscardReason::Revoked),
    ] {
        let mut fx = Fixture::new(1);
        fx.enable();
        let handle = fx.start(Some(A), T0);
        let outcome = fx.simultaneous(handle, normal, discard, T0 + 10, 10);
        assert_eq!(outcome, CueOutcome::Discarded { id: handle.id() });
        assert_eq!(fx.c.retained_len(), 0);
        assert!(!fx.c.is_open());
    }
}

#[test]
fn discard_without_open_never_starts_collection() {
    let mut c = HistoryConsumer::new(1);
    c.enable();
    let cue = Cue::new(
        1,
        CueKind::End {
            handle: None,
            normal: None,
            discard: Some(DiscardReason::Excluded),
            at_utc_ms: T0,
            elapsed_ms: 0,
        },
    );
    assert_eq!(c.enqueue(cue), EnqueueOutcome::Queued);
    assert_eq!(c.flush(T0), vec![CueOutcome::NoOpenInterval]);
    assert!(!c.is_open());
    assert_eq!(c.retained_len(), 0);
}

#[test]
fn prior_completed_intervals_survive_a_later_discard() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let a = fx.start(Some(A), T0);
    fx.close(a, NormalEnd::Pause, T0 + 10, 10);
    assert_eq!(fx.c.retained_len(), 1);

    let b = fx.start(Some(B), T0 + 20);
    let outcome = fx.discard(b, DiscardReason::Revoked, T0 + 30);
    assert_eq!(outcome, CueOutcome::Discarded { id: b.id() });
    assert_eq!(fx.c.retained_len(), 1);
    assert_eq!(fx.c.retained()[0].profile_ref, Some(A));
    assert!(!fx.c.is_open());
}

#[test]
fn clock_rollback_keeps_elapsed_authoritative() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let handle = fx.start(Some(A), T0 + 10_000);
    let outcome = fx.close_with_now(handle, NormalEnd::Pause, T0 + 5_000, 500, T0 + 10_000);
    assert!(matches!(outcome, CueOutcome::Closed { retained: true, .. }));
    let record = fx.c.retained()[0];
    assert_eq!(record.opened_at_ms, T0 + 10_000);
    assert_eq!(record.closed_at_ms, T0 + 5_000);
    assert_eq!(record.elapsed_ms, 500);
    assert!(record.closed_at_ms < record.opened_at_ms);

    assert_eq!(fx.c.expire(T0 + 5_000 + RETENTION_MS - 1), 0);
    assert_eq!(fx.c.expire(T0 + 5_000 + RETENTION_MS), 1);
    assert_eq!(fx.c.retained_len(), 0);
}

#[test]
fn backward_now_does_not_extend_retention() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let handle = fx.start(Some(A), T0);
    fx.close(handle, NormalEnd::Pause, T0, 1);
    assert_eq!(fx.c.retained_len(), 1);

    assert_eq!(fx.c.expire(T0 + RETENTION_MS - 1), 0);
    assert_eq!(fx.c.expire(T0), 0);
    assert_eq!(fx.c.retained_len(), 1);
    assert_eq!(fx.c.expire(T0 + RETENTION_MS), 1);
    assert_eq!(fx.c.retained_len(), 0);
}

#[test]
fn retention_boundary_is_exact() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let handle = fx.start(Some(A), T0);
    fx.close_with_now(handle, NormalEnd::Pause, T0, 1, T0 + RETENTION_MS - 1);
    assert_eq!(fx.c.retained_len(), 1);
    assert_eq!(fx.c.expire(T0 + RETENTION_MS), 1);
    assert_eq!(fx.c.retained_len(), 0);
}

#[test]
fn retention_cap_evicts_oldest_completed() {
    let mut fx = Fixture::new(1);
    fx.enable();
    for i in 0..(MAX_COMPLETED + 1) {
        let at = T0 + i as i64;
        let handle = fx.start(Some(A), at);
        let outcome = fx.close(handle, NormalEnd::Pause, at + 1, 1);
        assert!(
            matches!(outcome, CueOutcome::Closed { retained: true, .. }),
            "iteration {i} should retain the new record"
        );
    }
    assert_eq!(fx.c.retained_len(), MAX_COMPLETED);
    assert_eq!(fx.c.retained()[0].id.token(), 2);
    assert_eq!(
        fx.c.retained().last().expect("retained record").id.token(),
        (MAX_COMPLETED + 1) as u64
    );
}

#[test]
fn retention_tie_break_is_stable() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let a = fx.start(Some(A), T0);
    fx.close(a, NormalEnd::Pause, T0 + 100, 1);
    let b = fx.start(Some(B), T0 + 100);
    fx.close(b, NormalEnd::Pause, T0 + 100, 1);

    assert_eq!(fx.c.retained_len(), 2);
    assert_eq!(fx.c.retained()[0].id.token(), 1);
    assert_eq!(fx.c.retained()[1].id.token(), 2);
    assert_eq!(fx.c.retained()[0].profile_ref, Some(A));
    assert_eq!(fx.c.retained()[1].profile_ref, Some(B));
}

#[test]
fn immediate_expiry_reports_unretained_close() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let handle = fx.start(Some(A), T0);
    let outcome = fx.close_with_now(handle, NormalEnd::Pause, T0, 1, T0 + RETENTION_MS);
    assert_eq!(
        outcome,
        CueOutcome::Closed {
            id: handle.id(),
            retained: false
        }
    );
    assert_eq!(fx.c.retained_len(), 0);
    assert!(!fx.c.is_open());
}

#[test]
fn abrupt_end_loses_unfinished_interval() {
    let old = {
        let mut fx = Fixture::new(1);
        fx.enable();
        fx.start(Some(A), T0)
    };

    let mut fresh = Fixture::new(2);
    fresh.enable();
    assert_eq!(fresh.c.retained_len(), 0);
    assert!(!fresh.c.is_open());

    let new = fresh.start(Some(A), T0);
    assert_eq!(new.id().epoch(), 2);
    assert_eq!(new.id().token(), 1);
    assert_ne!(old.id(), new.id());
    assert_eq!(fresh.c.retained_len(), 0);
}

#[test]
fn opt_out_drops_pending_and_open() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let token = fx.token();
    let seq = fx.seq();
    let queued = fx.c.enqueue(Cue::new(
        seq,
        CueKind::Start {
            token,
            profile_ref: Some(A),
            at_utc_ms: T0,
        },
    ));
    assert_eq!(queued, EnqueueOutcome::Queued);
    fx.c.opt_out();
    assert!(!fx.c.is_enabled());
    assert_eq!(fx.c.pending_len(), 0);
    assert!(!fx.c.is_open());
    assert!(fx.c.flush(T0).is_empty());
    assert_eq!(fx.c.retained_len(), 0);

    fx.enable();
    let handle = fx.start(Some(A), T0 + 1);
    let seq = fx.seq();
    let queued = fx.c.enqueue(Cue::new(
        seq,
        CueKind::End {
            handle: Some(handle),
            normal: Some(NormalEnd::Pause),
            discard: None,
            at_utc_ms: T0 + 2,
            elapsed_ms: 1,
        },
    ));
    assert_eq!(queued, EnqueueOutcome::Queued);
    fx.c.opt_out();
    assert!(!fx.c.is_open());
    assert_eq!(fx.c.pending_len(), 0);
    assert!(fx.c.flush(T0 + 2).is_empty());
    assert_eq!(fx.c.retained_len(), 0);
}

#[test]
fn opt_out_preserves_completed_until_expiry_or_delete() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let handle = fx.start(Some(A), T0);
    fx.close(handle, NormalEnd::Pause, T0 + 1, 1);
    assert_eq!(fx.c.retained_len(), 1);

    fx.c.opt_out();
    assert_eq!(fx.c.retained_len(), 1);
    assert!(!fx.c.is_enabled());

    fx.enable();
    assert!(fx.c.is_enabled());
    assert!(!fx.c.is_open());
    assert_eq!(fx.c.retained_len(), 1);
    assert!(fx.c.flush(T0 + 2).is_empty());

    assert_eq!(fx.c.expire(T0 + 1 + RETENTION_MS), 1);
    assert_eq!(fx.c.retained_len(), 0);
}

#[test]
fn delayed_cue_after_reopt_in_is_stale() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let a = fx.start(Some(A), T0);
    fx.close(a, NormalEnd::Pause, T0 + 1, 1);
    fx.c.opt_out();
    fx.enable();
    let b = fx.start(Some(B), T0 + 2);

    // Sequence 2 is the old close; sequence 3 is the new start.
    let delayed = Cue::new(
        2,
        CueKind::End {
            handle: None,
            normal: Some(NormalEnd::Pause),
            discard: None,
            at_utc_ms: T0 + 3,
            elapsed_ms: 1,
        },
    );
    assert_eq!(fx.c.enqueue(delayed), EnqueueOutcome::Stale);
    assert!(fx.c.is_open());
    assert_eq!(fx.c.current_handle(), Some(b));
    assert_eq!(fx.c.retained_len(), 1);
}

#[test]
fn delete_all_clears_completed_open_and_pending() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let a = fx.start(Some(A), T0);
    fx.close(a, NormalEnd::Pause, T0 + 1, 1);
    let b = fx.start(Some(B), T0 + 2);

    let token = fx.token();
    let seq = fx.seq();
    assert_eq!(
        fx.c.enqueue(Cue::new(
            seq,
            CueKind::Start {
                token,
                profile_ref: Some(A),
                at_utc_ms: T0 + 3,
            },
        )),
        EnqueueOutcome::Queued
    );

    assert_eq!(fx.c.delete_all(), 3);
    assert_eq!(fx.c.retained_len(), 0);
    assert_eq!(fx.c.pending_len(), 0);
    assert!(!fx.c.is_open());
    assert!(fx.c.flush(T0 + 3).is_empty());
    assert_eq!(fx.c.delete_all(), 0);

    let new = fx.start(Some(A), T0 + 4);
    assert!(new.id().token() > b.id().token());
}

#[test]
fn delete_profile_is_scoped_and_idempotent() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let a = fx.start(Some(A), T0);
    fx.close(a, NormalEnd::Pause, T0 + 1, 1);
    let b = fx.start(Some(B), T0 + 2);
    fx.close(b, NormalEnd::Pause, T0 + 3, 1);
    assert_eq!(fx.c.retained_len(), 2);

    assert_eq!(fx.c.delete_profile(A), 1);
    assert_eq!(fx.c.retained_len(), 1);
    assert_eq!(fx.c.retained()[0].profile_ref, Some(B));
    assert_eq!(fx.c.delete_profile(A), 0);
    assert_eq!(fx.c.delete_profile(B), 1);
    assert_eq!(fx.c.retained_len(), 0);
    assert_eq!(fx.c.delete_all(), 0);
}

#[test]
fn delete_profile_clears_matching_open_and_pending() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let a = fx.start(Some(A), T0);
    fx.close(a, NormalEnd::Pause, T0 + 1, 1);
    let b = fx.start(Some(B), T0 + 2);

    let token = fx.token();
    let seq = fx.seq();
    assert_eq!(
        fx.c.enqueue(Cue::new(
            seq,
            CueKind::Start {
                token,
                profile_ref: Some(A),
                at_utc_ms: T0 + 3,
            },
        )),
        EnqueueOutcome::Queued
    );

    assert_eq!(fx.c.delete_profile(A), 2);
    assert_eq!(fx.c.retained_len(), 0);
    assert_eq!(fx.c.pending_len(), 0);
    assert!(fx.c.is_open());
    assert_eq!(fx.c.current_handle(), Some(b));

    let close = fx.close(b, NormalEnd::Pause, T0 + 4, 1);
    assert!(matches!(close, CueOutcome::Closed { retained: true, .. }));
    assert_eq!(fx.c.retained_len(), 1);
    assert_eq!(fx.c.retained()[0].profile_ref, Some(B));
}

#[test]
fn delete_profile_clears_matching_open() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let a = fx.start(Some(A), T0);
    assert_eq!(fx.c.delete_profile(A), 1);
    assert!(!fx.c.is_open());
    assert_eq!(fx.c.retained_len(), 0);
    let outcome = fx.close(a, NormalEnd::Pause, T0 + 1, 1);
    assert_eq!(outcome, CueOutcome::NoOpenInterval);
}

#[test]
fn delete_profile_clears_pending_end_for_matching_open() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let a = fx.start(Some(A), T0);
    let seq = fx.seq();
    assert_eq!(
        fx.c.enqueue(Cue::new(
            seq,
            CueKind::End {
                handle: Some(a),
                normal: Some(NormalEnd::Pause),
                discard: None,
                at_utc_ms: T0 + 1,
                elapsed_ms: 1,
            },
        )),
        EnqueueOutcome::Queued
    );
    assert_eq!(fx.c.delete_profile(A), 2);
    assert!(!fx.c.is_open());
    assert_eq!(fx.c.pending_len(), 0);
    assert_eq!(fx.c.retained_len(), 0);
    assert!(fx.c.flush(T0 + 1).is_empty());
}

#[test]
fn delete_profile_does_not_remove_unscoped_records() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let handle = fx.start(None, T0);
    fx.close(handle, NormalEnd::Pause, T0 + 1, 1);
    assert_eq!(fx.c.retained_len(), 1);
    assert_eq!(fx.c.delete_profile(A), 0);
    assert_eq!(fx.c.retained_len(), 1);
    assert_eq!(fx.c.delete_all(), 1);
    assert_eq!(fx.c.retained_len(), 0);
}

#[test]
fn pending_queue_is_bounded() {
    let mut fx = Fixture::new(1);
    fx.enable();
    for _ in 0..MAX_PENDING {
        let token = fx.token();
        let seq = fx.seq();
        assert_eq!(
            fx.c.enqueue(Cue::new(
                seq,
                CueKind::Start {
                    token,
                    profile_ref: Some(A),
                    at_utc_ms: T0,
                },
            )),
            EnqueueOutcome::Queued
        );
    }
    let token = fx.token();
    let seq = fx.seq();
    assert_eq!(
        fx.c.enqueue(Cue::new(
            seq,
            CueKind::Start {
                token,
                profile_ref: Some(A),
                at_utc_ms: T0,
            },
        )),
        EnqueueOutcome::QueueFull
    );
    assert_eq!(fx.c.pending_len(), MAX_PENDING);

    let outcomes = fx.c.flush(T0);
    assert_eq!(outcomes.len(), MAX_PENDING);
    assert!(matches!(outcomes[0], CueOutcome::Opened(_)));
    assert!(outcomes[1..]
        .iter()
        .all(|outcome| *outcome == CueOutcome::AlreadyOpen));
    assert_eq!(fx.c.retained_len(), 0);
    assert!(fx.c.is_open());
}

#[test]
fn empty_end_is_rejected_without_state_change() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let handle = fx.start(Some(A), T0);
    let seq = fx.seq();
    assert_eq!(
        fx.c.enqueue(Cue::new(
            seq,
            CueKind::End {
                handle: Some(handle),
                normal: None,
                discard: None,
                at_utc_ms: T0 + 1,
                elapsed_ms: 0,
            },
        )),
        EnqueueOutcome::Queued
    );
    assert_eq!(fx.c.flush(T0 + 1), vec![CueOutcome::EmptyEnd]);
    assert!(fx.c.is_open());
    assert_eq!(fx.c.retained_len(), 0);
}

#[test]
fn handle_mismatch_is_rejected() {
    let mut fx = Fixture::new(1);
    fx.enable();
    let a = fx.start(Some(A), T0);
    fx.close(a, NormalEnd::Pause, T0 + 1, 1);
    let b = fx.start(Some(B), T0 + 2);

    let seq = fx.seq();
    assert_eq!(
        fx.c.enqueue(Cue::new(
            seq,
            CueKind::End {
                handle: Some(a),
                normal: Some(NormalEnd::Pause),
                discard: None,
                at_utc_ms: T0 + 3,
                elapsed_ms: 1,
            },
        )),
        EnqueueOutcome::Queued
    );
    assert_eq!(fx.c.flush(T0 + 3), vec![CueOutcome::HandleMismatch]);
    assert!(fx.c.is_open());
    assert_eq!(fx.c.current_handle(), Some(b));
    assert_eq!(fx.c.retained_len(), 1);
}

#[test]
fn completed_interval_is_copy_and_debug_is_opaque() {
    fn assert_copy<T: Copy>() {}
    assert_copy::<CompletedInterval>();
    assert_eq!(A.value(), 1);

    let mut fx = Fixture::new(1);
    fx.enable();
    let handle = fx.start(Some(A), T0);
    fx.close(handle, NormalEnd::Pause, T0 + 1, 1);

    let text = format!("{:?}", fx.c.retained()[0]);
    assert!(text.contains("ProfileRef(1)"));
    assert!(text.contains("IntervalId"));
    assert!(!text.contains('"'));
}
