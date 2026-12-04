//! Deterministic activity arbitration with hysteresis.
//!
//! Exactly one profile may be selected. The arbiter is pure: time, mode, and the
//! candidate set are supplied by the runtime, which makes switching behavior
//! fully testable without Discord, Windows APIs, or real clocks.

use serde::{Deserialize, Serialize};

use crate::model::{Category, SelectionMode, SelectionSource};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub profile_id: String,
    pub category: Category,
    pub priority: i32,
    pub session_start_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArbitrationInput {
    pub now_ms: i64,
    pub mode: SelectionMode,
    pub pinned_profile_id: Option<String>,
    pub idle: bool,
    pub amwin_running: bool,
    pub auto_pause_with_amwin: bool,
    pub fallback_to_priority: bool,
    pub debounce_ms: u64,
    pub foreground_profile_id: Option<String>,
    /// Running, enabled profiles in deterministic order.
    pub candidates: Vec<Candidate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArbitrationResult {
    pub profile_id: Option<String>,
    pub source: SelectionSource,
    pub reason: String,
}

#[derive(Clone, Debug, Default)]
pub struct Arbiter {
    current: Option<String>,
    pending: Option<Pending>,
}

#[derive(Clone, Debug)]
struct Pending {
    profile_id: String,
    since_ms: i64,
    source: SelectionSource,
    reason: String,
}

impl Arbiter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub fn reset(&mut self) {
        self.current = None;
        self.pending = None;
    }

    pub fn evaluate(&mut self, input: &ArbitrationInput) -> ArbitrationResult {
        if input.mode == SelectionMode::Paused {
            self.reset();
            return result(None, SelectionSource::Paused, "Publishing is paused");
        }

        if input.auto_pause_with_amwin && input.amwin_running {
            self.reset();
            return result(
                None,
                SelectionSource::Paused,
                "Another Discord Rich Presence client was detected. Compatibility auto-pause is enabled.",
            );
        }

        let pinned_ignores_idle = input.mode == SelectionMode::Pinned;
        if input.idle && !pinned_ignores_idle {
            self.reset();
            return result(None, SelectionSource::Paused, "System is idle");
        }

        let preferred = match input.mode {
            SelectionMode::Paused => None,
            SelectionMode::Pinned => {
                let pinned = input.pinned_profile_id.as_deref().unwrap_or("");
                match input
                    .candidates
                    .iter()
                    .find(|candidate| candidate.profile_id == pinned)
                {
                    Some(candidate) => {
                        // Pinning is an explicit user action; no debounce.
                        self.current = Some(candidate.profile_id.clone());
                        self.pending = None;
                        return result(
                            Some(candidate.profile_id.clone()),
                            SelectionSource::Pinned,
                            "Pinned by you",
                        );
                    }
                    None => {
                        self.reset();
                        return result(
                            None,
                            SelectionSource::Pinned,
                            "Pinned application is not running",
                        );
                    }
                }
            }
            SelectionMode::Foreground => {
                if let Some(foreground) = input.foreground_profile_id.as_deref() {
                    if let Some(candidate) = input
                        .candidates
                        .iter()
                        .find(|candidate| candidate.profile_id == foreground)
                    {
                        Some((
                            candidate,
                            SelectionSource::Foreground,
                            "Foreground application",
                        ))
                    } else if input.fallback_to_priority {
                        best_overall(&input.candidates).map(|candidate| {
                            (
                                candidate,
                                SelectionSource::Priority,
                                "Foreground app is not monitored; using priority order",
                            )
                        })
                    } else {
                        None
                    }
                } else if input.fallback_to_priority {
                    best_overall(&input.candidates).map(|candidate| {
                        (
                            candidate,
                            SelectionSource::Priority,
                            "No monitored foreground app; using priority order",
                        )
                    })
                } else {
                    None
                }
            }
            SelectionMode::ActiveAgent => best_agent(&input.candidates).map(|candidate| {
                (
                    candidate,
                    SelectionSource::ActiveAgent,
                    "Highest-priority running coding agent",
                )
            }),
            SelectionMode::Priority => best_overall(&input.candidates)
                .map(|candidate| (candidate, SelectionSource::Priority, "Priority order")),
        };

        let Some((candidate, source, reason)) = preferred else {
            self.reset();
            return result(None, input.mode.mode_source(), "No eligible application");
        };

        // First selection is immediate; subsequent switches honor hysteresis.
        if self.current.is_none() {
            self.current = Some(candidate.profile_id.clone());
            self.pending = None;
            return result(Some(candidate.profile_id.clone()), source, reason);
        }

        if self.current.as_deref() == Some(candidate.profile_id.as_str()) {
            self.pending = None;
            return result(Some(candidate.profile_id.clone()), source, reason);
        }

        let current_still_running = input
            .candidates
            .iter()
            .any(|other| Some(other.profile_id.as_str()) == self.current.as_deref());
        if !current_still_running {
            // Never hold a stale selection for an application that exited.
            self.current = Some(candidate.profile_id.clone());
            self.pending = None;
            return result(Some(candidate.profile_id.clone()), source, reason);
        }

        let already_pending = self
            .pending
            .as_ref()
            .map(|pending| pending.profile_id == candidate.profile_id)
            .unwrap_or(false);
        if already_pending {
            let elapsed = self
                .pending
                .as_ref()
                .map(|pending| input.now_ms.saturating_sub(pending.since_ms) as u64)
                .unwrap_or(0);
            if elapsed >= input.debounce_ms {
                let pending = self.pending.take().unwrap();
                self.current = Some(pending.profile_id.clone());
                return result(Some(pending.profile_id), pending.source, pending.reason);
            }
            return result(
                self.current.clone(),
                source,
                "Waiting for the selection to settle",
            );
        }

        self.pending = Some(Pending {
            profile_id: candidate.profile_id.clone(),
            since_ms: input.now_ms,
            source,
            reason: reason.to_string(),
        });
        result(
            self.current.clone(),
            source,
            "Waiting for the selection to settle",
        )
    }
}

fn result(
    profile_id: Option<String>,
    source: SelectionSource,
    reason: impl Into<String>,
) -> ArbitrationResult {
    ArbitrationResult {
        profile_id,
        source,
        reason: reason.into(),
    }
}

fn best_overall(candidates: &[Candidate]) -> Option<&Candidate> {
    candidates.iter().max_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| a.session_start_ms.cmp(&b.session_start_ms))
            // Reverse id ordering so the deterministic winner is the smallest
            // id when everything else ties.
            .then_with(|| b.profile_id.cmp(&a.profile_id))
    })
}

fn best_agent(candidates: &[Candidate]) -> Option<&Candidate> {
    let agents: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| candidate.category.is_agent())
        .collect();
    if agents.is_empty() {
        return None;
    }
    agents.into_iter().max_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| a.session_start_ms.cmp(&b.session_start_ms))
            .then_with(|| b.profile_id.cmp(&a.profile_id))
    })
}

impl SelectionMode {
    fn mode_source(self) -> SelectionSource {
        match self {
            SelectionMode::Foreground => SelectionSource::Foreground,
            SelectionMode::ActiveAgent => SelectionSource::ActiveAgent,
            SelectionMode::Priority => SelectionSource::Priority,
            SelectionMode::Pinned => SelectionSource::Pinned,
            SelectionMode::Paused => SelectionSource::Paused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: &str, category: Category, priority: i32, start: i64) -> Candidate {
        Candidate {
            profile_id: id.to_string(),
            category,
            priority,
            session_start_ms: start,
        }
    }

    fn input(mode: SelectionMode, candidates: Vec<Candidate>) -> ArbitrationInput {
        ArbitrationInput {
            now_ms: 10_000,
            mode,
            pinned_profile_id: None,
            idle: false,
            amwin_running: false,
            auto_pause_with_amwin: false,
            fallback_to_priority: true,
            debounce_ms: 1200,
            foreground_profile_id: None,
            candidates,
        }
    }

    #[test]
    fn first_selection_is_immediate() {
        let mut arbiter = Arbiter::new();
        let mut input = input(
            SelectionMode::Priority,
            vec![candidate("vscode", Category::Development, 60, 1_000)],
        );
        input.now_ms = 100;
        let decision = arbiter.evaluate(&input);
        assert_eq!(decision.profile_id.as_deref(), Some("vscode"));
        assert_eq!(decision.source, SelectionSource::Priority);
    }

    #[test]
    fn foreground_wins_and_debounces() {
        let mut arbiter = Arbiter::new();
        let mut base = input(
            SelectionMode::Foreground,
            vec![
                candidate("vscode", Category::Development, 60, 1_000),
                candidate("opencode", Category::Agent, 100, 2_000),
            ],
        );
        base.foreground_profile_id = Some("vscode".into());
        let first = arbiter.evaluate(&base);
        assert_eq!(first.profile_id.as_deref(), Some("vscode"));

        // Switch foreground to opencode: hold vscode during debounce.
        base.now_ms = 5_000;
        base.foreground_profile_id = Some("opencode".into());
        let held = arbiter.evaluate(&base);
        assert_eq!(held.profile_id.as_deref(), Some("vscode"));

        base.now_ms = 6_500;
        let switched = arbiter.evaluate(&base);
        assert_eq!(switched.profile_id.as_deref(), Some("opencode"));
        assert_eq!(switched.source, SelectionSource::Foreground);
    }

    #[test]
    fn rapid_flapping_does_not_switch() {
        let mut arbiter = Arbiter::new();
        let mut base = input(
            SelectionMode::Foreground,
            vec![
                candidate("vscode", Category::Development, 60, 1_000),
                candidate("blender", Category::Creative, 55, 2_000),
            ],
        );
        base.foreground_profile_id = Some("vscode".into());
        assert_eq!(
            arbiter.evaluate(&base).profile_id.as_deref(),
            Some("vscode")
        );
        base.now_ms = 2_000;
        base.foreground_profile_id = Some("blender".into());
        assert_eq!(
            arbiter.evaluate(&base).profile_id.as_deref(),
            Some("vscode")
        );
        base.now_ms = 2_500;
        base.foreground_profile_id = Some("vscode".into());
        assert_eq!(
            arbiter.evaluate(&base).profile_id.as_deref(),
            Some("vscode")
        );
        base.now_ms = 4_000;
        base.foreground_profile_id = Some("blender".into());
        assert_eq!(
            arbiter.evaluate(&base).profile_id.as_deref(),
            Some("vscode")
        );
        // Blender has now been preferred since 4_000; switch after debounce.
        base.now_ms = 5_500;
        assert_eq!(
            arbiter.evaluate(&base).profile_id.as_deref(),
            Some("blender")
        );
    }

    #[test]
    fn process_exit_switches_immediately() {
        let mut arbiter = Arbiter::new();
        let mut base = input(
            SelectionMode::Foreground,
            vec![
                candidate("vscode", Category::Development, 60, 1_000),
                candidate("blender", Category::Creative, 55, 2_000),
            ],
        );
        base.foreground_profile_id = Some("vscode".into());
        arbiter.evaluate(&base);
        base.candidates.retain(|c| c.profile_id != "vscode");
        base.foreground_profile_id = None;
        base.now_ms = 2_500;
        let decision = arbiter.evaluate(&base);
        assert_eq!(decision.profile_id.as_deref(), Some("blender"));
    }

    #[test]
    fn pinned_ignores_debounce_and_idle() {
        let mut arbiter = Arbiter::new();
        let mut base = input(
            SelectionMode::Pinned,
            vec![
                candidate("vscode", Category::Development, 60, 1_000),
                candidate("opencode", Category::Agent, 100, 2_000),
            ],
        );
        base.pinned_profile_id = Some("vscode".into());
        base.idle = true;
        let decision = arbiter.evaluate(&base);
        assert_eq!(decision.profile_id.as_deref(), Some("vscode"));
        assert_eq!(decision.source, SelectionSource::Pinned);
    }

    #[test]
    fn paused_clears_even_pinned() {
        let mut arbiter = Arbiter::new();
        let mut base = input(
            SelectionMode::Paused,
            vec![candidate("vscode", Category::Development, 60, 1_000)],
        );
        base.pinned_profile_id = Some("vscode".into());
        let decision = arbiter.evaluate(&base);
        assert!(decision.profile_id.is_none());
        assert_eq!(decision.source, SelectionSource::Paused);
    }

    #[test]
    fn idle_clears_but_pin_survives() {
        let mut arbiter = Arbiter::new();
        let mut base = input(
            SelectionMode::Priority,
            vec![candidate("vscode", Category::Development, 60, 1_000)],
        );
        base.idle = true;
        assert!(arbiter.evaluate(&base).profile_id.is_none());

        let mut pinned = input(
            SelectionMode::Pinned,
            vec![candidate("vscode", Category::Development, 60, 1_000)],
        );
        pinned.idle = true;
        pinned.pinned_profile_id = Some("vscode".into());
        assert_eq!(
            arbiter.evaluate(&pinned).profile_id.as_deref(),
            Some("vscode")
        );
    }

    #[test]
    fn active_agent_mode_only_selects_agents() {
        let mut arbiter = Arbiter::new();
        let base = input(
            SelectionMode::ActiveAgent,
            vec![
                candidate("vscode", Category::Development, 900, 1_000),
                candidate("opencode", Category::Agent, 100, 2_000),
                candidate("codex-desktop", Category::Agent, 98, 3_000),
            ],
        );
        let decision = arbiter.evaluate(&base);
        assert_eq!(decision.profile_id.as_deref(), Some("opencode"));
        assert_eq!(decision.source, SelectionSource::ActiveAgent);
    }

    #[test]
    fn active_agent_with_none_running_clears() {
        let mut arbiter = Arbiter::new();
        let base = input(
            SelectionMode::ActiveAgent,
            vec![candidate("vscode", Category::Development, 900, 1_000)],
        );
        assert!(arbiter.evaluate(&base).profile_id.is_none());
    }

    #[test]
    fn priority_is_deterministic_on_ties() {
        let mut arbiter = Arbiter::new();
        let base = input(
            SelectionMode::Priority,
            vec![
                candidate("b-app", Category::Other, 50, 1_000),
                candidate("a-app", Category::Other, 50, 1_000),
            ],
        );
        assert_eq!(arbiter.evaluate(&base).profile_id.as_deref(), Some("a-app"));
    }

    #[test]
    fn amwin_auto_pause_clears() {
        let mut arbiter = Arbiter::new();
        let mut base = input(
            SelectionMode::Priority,
            vec![candidate("vscode", Category::Development, 60, 1_000)],
        );
        base.amwin_running = true;
        base.auto_pause_with_amwin = true;
        let decision = arbiter.evaluate(&base);
        assert!(decision.profile_id.is_none());
        assert_eq!(decision.source, SelectionSource::Paused);
        assert_eq!(
            decision.reason,
            "Another Discord Rich Presence client was detected. Compatibility auto-pause is enabled."
        );
    }

    #[test]
    fn foreground_fallback_respects_priority() {
        let mut arbiter = Arbiter::new();
        let base = input(
            SelectionMode::Foreground,
            vec![
                candidate("vscode", Category::Development, 60, 1_000),
                candidate("opencode", Category::Agent, 100, 2_000),
            ],
        );
        let decision = arbiter.evaluate(&base);
        assert_eq!(decision.profile_id.as_deref(), Some("opencode"));
        assert_eq!(decision.source, SelectionSource::Priority);
    }
}
