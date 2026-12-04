//! Update de-duplication and client-side rate limiting.
//!
//! Discord documents a limit of five activity updates per 20 seconds. We enforce
//! a rolling five-per-20s window plus a four-second minimum gap, so a burst can
//! never exceed the documented budget. The transport coalesces intermediate
//! states and always sends the latest desired activity when a slot opens.

use std::collections::VecDeque;

use crate::activity::Activity;

pub const DISCORD_WINDOW_MS: i64 = 20_000;
pub const DISCORD_MAX_UPDATES: usize = 5;
pub const DISCORD_MIN_GAP_MS: i64 = 4_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GateDecision {
    Send,
    Duplicate,
    /// Wait this many milliseconds before trying again.
    Wait(i64),
}

#[derive(Clone, Debug)]
pub struct UpdateGate {
    window_ms: i64,
    max_updates: usize,
    min_gap_ms: i64,
    sends: VecDeque<i64>,
    last_key: Option<(String, Option<Activity>)>,
    last_app_id: Option<String>,
}

impl Default for UpdateGate {
    fn default() -> Self {
        Self::new(DISCORD_WINDOW_MS, DISCORD_MAX_UPDATES, DISCORD_MIN_GAP_MS)
    }
}

impl UpdateGate {
    pub fn new(window_ms: i64, max_updates: usize, min_gap_ms: i64) -> Self {
        Self {
            window_ms: window_ms.max(1),
            max_updates: max_updates.max(1),
            min_gap_ms: min_gap_ms.max(0),
            sends: VecDeque::new(),
            last_key: None,
            last_app_id: None,
        }
    }

    pub fn evaluate(
        &mut self,
        app_id: &str,
        activity: Option<&Activity>,
        now_ms: i64,
    ) -> GateDecision {
        let key = (app_id.to_string(), activity.cloned());
        if self.last_key.as_ref() == Some(&key) {
            return GateDecision::Duplicate;
        }

        self.prune(now_ms);

        let mut wait_until = now_ms;
        if self.sends.len() >= self.max_updates {
            if let Some(oldest) = self.sends.front() {
                wait_until = wait_until.max(oldest.saturating_add(self.window_ms));
            }
        }
        if let Some(last) = self.sends.back() {
            wait_until = wait_until.max(last.saturating_add(self.min_gap_ms));
        }

        if wait_until > now_ms {
            GateDecision::Wait(wait_until - now_ms)
        } else {
            GateDecision::Send
        }
    }

    /// Safety clears are not ordinary cosmetic activity updates. They may skip
    /// the self-imposed minimum gap so a revoked presence is removed promptly,
    /// but they still count against Discord's documented rolling update budget.
    /// This is intentionally not a full bypass: five updates in twenty seconds
    /// remains the hard ceiling.
    pub fn evaluate_safety_clear(&mut self, app_id: &str, now_ms: i64) -> GateDecision {
        let key = (app_id.to_string(), None);
        if self.last_key.as_ref() == Some(&key) {
            return GateDecision::Duplicate;
        }
        self.prune(now_ms);
        if self.sends.len() >= self.max_updates {
            if let Some(oldest) = self.sends.front() {
                let wait = oldest.saturating_add(self.window_ms).saturating_sub(now_ms);
                if wait > 0 {
                    return GateDecision::Wait(wait);
                }
            }
        }
        GateDecision::Send
    }

    pub fn mark_sent(&mut self, app_id: &str, activity: Option<Activity>, now_ms: i64) {
        self.prune(now_ms);
        self.sends.push_back(now_ms);
        while self.sends.len() > self.max_updates {
            self.sends.pop_front();
        }
        self.last_key = Some((app_id.to_string(), activity));
        self.last_app_id = Some(app_id.to_string());
    }

    /// A reconnect does not reset Discord's per-user budget, but a new
    /// application identity starts a new logical stream. Timestamps are kept.
    pub fn note_app_change(&mut self, app_id: &str) {
        if self.last_app_id.as_deref() != Some(app_id) {
            self.last_key = None;
            self.last_app_id = Some(app_id.to_string());
        }
    }

    pub fn last_sent_at(&self) -> Option<i64> {
        self.sends.back().copied()
    }

    /// Forget the de-duplication key after a reconnect so the current activity
    /// is republished. The rate-limit timestamps intentionally survive.
    pub fn forget_last(&mut self) {
        self.last_key = None;
    }

    fn prune(&mut self, now_ms: i64) {
        while let Some(front) = self.sends.front() {
            if *front <= now_ms.saturating_sub(self.window_ms) {
                self.sends.pop_front();
            } else {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activity(label: &str) -> Activity {
        Activity {
            details: Some(label.to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn first_update_is_allowed() {
        let mut gate = UpdateGate::default();
        assert_eq!(
            gate.evaluate("app", Some(&activity("a")), 0),
            GateDecision::Send
        );
    }

    #[test]
    fn duplicate_is_suppressed() {
        let mut gate = UpdateGate::default();
        let activity = activity("a");
        gate.mark_sent("app", Some(activity.clone()), 0);
        assert_eq!(
            gate.evaluate("app", Some(&activity), 10_000),
            GateDecision::Duplicate
        );
    }

    #[test]
    fn minimum_gap_is_enforced() {
        let mut gate = UpdateGate::default();
        gate.mark_sent("app", Some(activity("a")), 0);
        assert_eq!(
            gate.evaluate("app", Some(&activity("b")), 1_000),
            GateDecision::Wait(3_000)
        );
        assert_eq!(
            gate.evaluate("app", Some(&activity("b")), 4_000),
            GateDecision::Send
        );
    }

    #[test]
    fn rolling_window_matches_documented_budget() {
        let mut gate = UpdateGate::default();
        for (index, now) in [0, 4_000, 8_000, 12_000, 16_000].iter().enumerate() {
            assert_eq!(
                gate.evaluate("app", Some(&activity(&format!("{index}"))), *now),
                GateDecision::Send
            );
            gate.mark_sent("app", Some(activity(&format!("{index}"))), *now);
        }
        // Five updates used; the sixth must wait until the first leaves the
        // 20-second window.
        assert_eq!(
            gate.evaluate("app", Some(&activity("6")), 17_000),
            GateDecision::Wait(3_000)
        );
        assert_eq!(
            gate.evaluate("app", Some(&activity("6")), 20_000),
            GateDecision::Send
        );
    }

    #[test]
    fn clear_is_deduplicated_after_first_clear() {
        let mut gate = UpdateGate::default();
        assert_eq!(gate.evaluate("app", None, 0), GateDecision::Send);
        gate.mark_sent("app", None, 0);
        assert_eq!(gate.evaluate("app", None, 10_000), GateDecision::Duplicate);
    }

    #[test]
    fn app_change_is_not_a_duplicate() {
        let mut gate = UpdateGate::default();
        gate.mark_sent("app-a", Some(activity("a")), 0);
        assert_eq!(
            gate.evaluate("app-b", Some(&activity("a")), 1_000),
            GateDecision::Wait(3_000)
        );
    }

    #[test]
    fn different_activity_after_gap_is_sent() {
        let mut gate = UpdateGate::default();
        gate.mark_sent("app", Some(activity("a")), 0);
        assert_eq!(
            gate.evaluate("app", Some(&activity("b")), 5_000),
            GateDecision::Send
        );
    }

    #[test]
    fn safety_clear_bypasses_the_minimum_gap() {
        let mut gate = UpdateGate::default();
        gate.mark_sent("app", Some(activity("a")), 0);
        assert_eq!(
            gate.evaluate("app", Some(&activity("b")), 100),
            GateDecision::Wait(3_900)
        );
        assert_eq!(
            gate.evaluate_safety_clear("app", 100),
            GateDecision::Send,
            "a revoked presence must not wait for the cosmetic update gap"
        );
    }

    #[test]
    fn safety_clear_still_respects_the_rolling_budget() {
        let mut gate = UpdateGate::default();
        for (index, now) in [0, 1_000, 2_000, 3_000, 4_000].iter().enumerate() {
            gate.mark_sent("app", Some(activity(&format!("{index}"))), *now);
        }
        assert_eq!(
            gate.evaluate_safety_clear("app", 5_000),
            GateDecision::Wait(15_000),
            "the documented five-per-twenty-second ceiling still applies"
        );
        assert_eq!(
            gate.evaluate_safety_clear("app", 20_000),
            GateDecision::Send
        );
    }
}
