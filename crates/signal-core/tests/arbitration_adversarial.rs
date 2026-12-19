//! Adversarial, deterministic integration tests for arbitration, discovery
//! grouping, session anchoring, and the Discord publisher state machine.
//!
//! Everything here is driven by a tiny seeded xorshift64 PRNG and injected
//! time. There are no sleeps, no threads, no real clocks, and no external
//! crates, so every failure reproduces exactly from the seed in the test.

use std::sync::Arc;

use signal_core::arbitration::{Arbiter, ArbitrationInput, Candidate};
use signal_core::config::{Config, ReconnectConfig};
use signal_core::discord::mock::MockTransport;
use signal_core::discord::publisher::{ClearCause, Publisher, PublisherState, ShutdownClear};
use signal_core::discovery::{DiscoverySnapshot, ProcessEntry};
use signal_core::identity::is_helper_process;
use signal_core::model::{Category, SelectionMode, SelectionSource};
use signal_core::publication::PublicationGate;
use signal_core::registry::Registry;
use signal_core::session::{ProcessIdentity, ProfileProcesses, SessionTracker};
use signal_core::universal::running_apps;
use signal_core::Activity;

// ---------------------------------------------------------------------------
// Deterministic PRNG (xorshift64, zero dependencies)
// ---------------------------------------------------------------------------

struct XorShift64 {
    state: u64,
}

impl XorShift64 {
    fn new(seed: u64) -> Self {
        // Zero is a fixed point of xorshift; remap it to a nonzero constant.
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    /// Value in `0..n`. Modulo bias is irrelevant for deterministic tests.
    fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "below(0) is meaningless");
        self.next_u64() % n
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

fn shuffle<T>(rng: &mut XorShift64, values: &mut [T]) {
    for i in (1..values.len()).rev() {
        let j = rng.below((i + 1) as u64) as usize;
        values.swap(i, j);
    }
}

// ---------------------------------------------------------------------------
// Arbitration: shared generation + an independent preferred-candidate model
// ---------------------------------------------------------------------------

const MODES: [SelectionMode; 5] = [
    SelectionMode::Foreground,
    SelectionMode::Priority,
    SelectionMode::ActiveAgent,
    SelectionMode::Pinned,
    SelectionMode::Paused,
];

const POOL: &[(&str, Category)] = &[
    ("opencode", Category::Agent),
    ("codex-cli", Category::Agent),
    ("claude-desktop", Category::Agent),
    ("vscode", Category::Development),
    ("cursor", Category::Development),
    ("blender", Category::Creative),
    ("figma", Category::Creative),
    ("comet", Category::Browser),
    ("chrome", Category::Browser),
    ("other-app", Category::Other),
];

fn candidate(
    id: &str,
    category: Category,
    priority: i32,
    start_ms: i64,
    has_window: bool,
) -> Candidate {
    Candidate {
        profile_id: id.to_string(),
        category,
        priority,
        session_start_ms: start_ms,
        has_window,
    }
}

fn pick_existing(rng: &mut XorShift64, candidates: &[Candidate]) -> Option<String> {
    if candidates.is_empty() {
        None
    } else {
        let index = rng.below(candidates.len() as u64) as usize;
        Some(candidates[index].profile_id.clone())
    }
}

fn random_reference(rng: &mut XorShift64, candidates: &[Candidate], ghost: &str) -> Option<String> {
    match rng.below(3) {
        0 => None,
        1 => pick_existing(rng, candidates),
        _ => Some(ghost.to_string()),
    }
}

fn random_input(rng: &mut XorShift64, now_ms: i64) -> ArbitrationInput {
    let mut candidates = Vec::new();
    for &(id, category) in POOL {
        if rng.chance(55) {
            // A deliberately coarse priority/start grid forces frequent ties,
            // which is where deterministic ordering bugs hide.
            let priority = [10, 35, 50, 60, 82, 100][rng.below(6) as usize];
            let start_ms = 1_700_000_000_000 + (rng.below(4) as i64) * 1_000;
            candidates.push(candidate(id, category, priority, start_ms, rng.chance(50)));
        }
    }
    let mode = MODES[rng.below(MODES.len() as u64) as usize];
    let debounce_ms = [0, 200, 1_200, 5_000][rng.below(4) as usize];
    ArbitrationInput {
        now_ms,
        mode,
        // Bias the pin at a live candidate so the pinned-survives-idle path is
        // exercised often, not just in theory.
        pinned_profile_id: match rng.below(10) {
            0..=6 => pick_existing(rng, &candidates).or_else(|| Some("ghost-app".to_string())),
            7 => Some("ghost-app".to_string()),
            _ => None,
        },
        idle: rng.chance(35),
        amwin_running: rng.chance(30),
        auto_pause_with_amwin: rng.chance(50),
        fallback_to_priority: rng.chance(50),
        debounce_ms,
        foreground_profile_id: random_reference(rng, &candidates, "ghost-app"),
        candidates,
    }
}

/// Independent re-derivation of the preferred candidate (before gates and
/// before hysteresis). Ordering: windowed first when `windowed_first`, then
/// highest priority, then newest session start, then smallest profile id.
fn best_expected(
    candidates: &[Candidate],
    windowed_first: bool,
    agents_only: bool,
) -> Option<String> {
    let mut best: Option<&Candidate> = None;
    for cand in candidates
        .iter()
        .filter(|cand| !agents_only || cand.category.is_agent())
    {
        let better = match best {
            None => true,
            Some(current) => {
                if windowed_first && cand.has_window != current.has_window {
                    cand.has_window
                } else if cand.priority != current.priority {
                    cand.priority > current.priority
                } else if cand.session_start_ms != current.session_start_ms {
                    cand.session_start_ms > current.session_start_ms
                } else {
                    cand.profile_id < current.profile_id
                }
            }
        };
        if better {
            best = Some(cand);
        }
    }
    best.map(|cand| cand.profile_id.clone())
}

/// Preferred candidate ignoring the hard gates (Paused / AMWin / idle).
fn preferred_candidate(input: &ArbitrationInput) -> Option<(String, SelectionSource)> {
    match input.mode {
        SelectionMode::Paused => None,
        SelectionMode::Pinned => {
            let pinned = input.pinned_profile_id.as_deref().unwrap_or("");
            input
                .candidates
                .iter()
                .find(|cand| cand.profile_id == pinned)
                .map(|cand| (cand.profile_id.clone(), SelectionSource::Pinned))
        }
        SelectionMode::Foreground => {
            if let Some(foreground) = input.foreground_profile_id.as_deref() {
                if input
                    .candidates
                    .iter()
                    .any(|cand| cand.profile_id == foreground)
                {
                    return Some((foreground.to_string(), SelectionSource::Foreground));
                }
            }
            if input.fallback_to_priority {
                best_expected(&input.candidates, true, false)
                    .map(|id| (id, SelectionSource::Priority))
            } else {
                None
            }
        }
        SelectionMode::ActiveAgent => best_expected(&input.candidates, false, true)
            .map(|id| (id, SelectionSource::ActiveAgent)),
        SelectionMode::Priority => {
            best_expected(&input.candidates, false, false).map(|id| (id, SelectionSource::Priority))
        }
    }
}

fn mode_source(mode: SelectionMode) -> SelectionSource {
    match mode {
        SelectionMode::Foreground => SelectionSource::Foreground,
        SelectionMode::ActiveAgent => SelectionSource::ActiveAgent,
        SelectionMode::Priority => SelectionSource::Priority,
        SelectionMode::Pinned => SelectionSource::Pinned,
        SelectionMode::Paused => SelectionSource::Paused,
    }
}

fn is_gated(input: &ArbitrationInput) -> bool {
    input.mode == SelectionMode::Paused
        || (input.auto_pause_with_amwin && input.amwin_running)
        || (input.idle && input.mode != SelectionMode::Pinned)
}

/// Expected outcome for a fresh arbiter: gates first, then the preferred
/// candidate, otherwise the mode's own source with no selection.
fn expected_fresh(input: &ArbitrationInput) -> (Option<String>, SelectionSource) {
    if input.mode == SelectionMode::Paused {
        return (None, SelectionSource::Paused);
    }
    if input.auto_pause_with_amwin && input.amwin_running {
        return (None, SelectionSource::Paused);
    }
    if input.idle && input.mode != SelectionMode::Pinned {
        return (None, SelectionSource::Paused);
    }
    match preferred_candidate(input) {
        Some((id, source)) => (Some(id), source),
        None => (None, mode_source(input.mode)),
    }
}

// ---------------------------------------------------------------------------
// Mode & gate invariants: 2,500 randomized fresh ticks (every mode)
// ---------------------------------------------------------------------------

#[test]
fn fresh_arbiter_fuzz_enforces_every_hard_gate_invariant() {
    let mut rng = XorShift64::new(0x5A17_2026_1225_0001);
    let mut now_ms: i64 = 1_700_000_000_000;
    let mut paused_ticks = 0u32;
    let mut amwin_ticks = 0u32;
    let mut idle_ticks = 0u32;
    let mut pinned_survived_idle = 0u32;
    let mut agent_selections = 0u32;
    let mut fallback_windowed = 0u32;

    for tick in 0..2_500_u32 {
        now_ms += rng.below(5_000) as i64;
        let input = random_input(&mut rng, now_ms);
        let ctx = format!(
            "tick {tick} mode {:?} idle {} amwin {} auto_pause {} fallback {} fg {:?} pin {:?} candidates {:?}",
            input.mode,
            input.idle,
            input.amwin_running,
            input.auto_pause_with_amwin,
            input.fallback_to_priority,
            input.foreground_profile_id,
            input.pinned_profile_id,
            input
                .candidates
                .iter()
                .map(|c| (c.profile_id.clone(), c.priority, c.has_window))
                .collect::<Vec<_>>()
        );

        // Fresh arbiter: first selection is immediate, so every hard
        // invariant must hold literally on this tick.
        let mut arbiter = Arbiter::new();
        let result = arbiter.evaluate(&input);
        let (expected_id, expected_source) = expected_fresh(&input);
        assert_eq!(result.profile_id, expected_id, "{ctx}");
        assert_eq!(result.source, expected_source, "{ctx}");

        if input.mode == SelectionMode::Paused {
            paused_ticks += 1;
            assert!(
                result.profile_id.is_none(),
                "Paused must select None: {ctx}"
            );
            assert_eq!(result.source, SelectionSource::Paused, "{ctx}");
        }
        if input.auto_pause_with_amwin && input.amwin_running {
            amwin_ticks += 1;
            assert!(
                result.profile_id.is_none(),
                "AMWin auto-pause must beat every mode including Pinned: {ctx}"
            );
        }
        if input.idle && input.mode != SelectionMode::Pinned {
            idle_ticks += 1;
            assert!(result.profile_id.is_none(), "idle must clear: {ctx}");
        }
        if input.mode == SelectionMode::Pinned
            && input.idle
            && !(input.auto_pause_with_amwin && input.amwin_running)
            && input
                .pinned_profile_id
                .as_deref()
                .is_some_and(|pin| input.candidates.iter().any(|c| c.profile_id == pin))
        {
            pinned_survived_idle += 1;
            assert_eq!(
                result.profile_id.as_deref(),
                input.pinned_profile_id.as_deref(),
                "Pinned must survive idle when the pinned app is present: {ctx}"
            );
        }
        if let Some(selected) = result.profile_id.as_deref() {
            let chosen = input
                .candidates
                .iter()
                .find(|c| c.profile_id == selected)
                .unwrap_or_else(|| panic!("ghost selection of {selected}: {ctx}"));
            if input.mode == SelectionMode::ActiveAgent && !is_gated(&input) {
                assert!(
                    chosen.category.is_agent(),
                    "ActiveAgent selected a non-agent: {ctx}"
                );
                agent_selections += 1;
            }
            let foreground_is_candidate = input
                .foreground_profile_id
                .as_deref()
                .is_some_and(|fg| input.candidates.iter().any(|c| c.profile_id == fg));
            if input.mode == SelectionMode::Foreground
                && input.fallback_to_priority
                && !foreground_is_candidate
                && !is_gated(&input)
                && input.candidates.iter().any(|c| c.has_window)
            {
                assert!(
                    chosen.has_window,
                    "windowed fallback candidate must beat windowless higher priority: {ctx}"
                );
                fallback_windowed += 1;
            }
        }
    }

    // Coverage guards: the fuzz must actually reach the interesting paths.
    assert!(paused_ticks > 100, "paused ticks: {paused_ticks}");
    assert!(amwin_ticks > 100, "amwin gate ticks: {amwin_ticks}");
    assert!(idle_ticks > 100, "idle ticks: {idle_ticks}");
    assert!(
        pinned_survived_idle > 20,
        "pinned-survives-idle ticks: {pinned_survived_idle}"
    );
    assert!(
        agent_selections > 20,
        "agent selections: {agent_selections}"
    );
    assert!(
        fallback_windowed > 20,
        "windowed fallback ticks: {fallback_windowed}"
    );
}

// ---------------------------------------------------------------------------
// Mode & gate invariants: one stateful arbiter across 2,500 ticks.
// Gates and ghost-freedom are hard every tick; a non-agent held during
// ActiveAgent debounce must be exactly the previously held selection.
// ---------------------------------------------------------------------------

#[test]
fn stateful_arbiter_fuzz_never_ghosts_and_honors_gates_each_tick() {
    let mut rng = XorShift64::new(0x5A17_2026_1225_0002);
    let mut arbiter = Arbiter::new();
    let mut now_ms: i64 = 1_700_000_000_000;

    for tick in 0..2_500_u32 {
        now_ms += rng.below(3_000) as i64;
        let input = random_input(&mut rng, now_ms);
        let before_current = arbiter.current().map(str::to_string);
        let ctx = format!(
            "tick {tick} mode {:?} idle {} amwin {} auto_pause {} now {} before {:?}",
            input.mode,
            input.idle,
            input.amwin_running,
            input.auto_pause_with_amwin,
            input.now_ms,
            before_current
        );

        let result = arbiter.evaluate(&input);

        if input.mode == SelectionMode::Paused {
            assert!(result.profile_id.is_none(), "Paused: {ctx}");
            assert_eq!(result.source, SelectionSource::Paused, "{ctx}");
            assert!(arbiter.current().is_none(), "Paused resets current: {ctx}");
        }
        if input.auto_pause_with_amwin && input.amwin_running {
            assert!(result.profile_id.is_none(), "AMWin gate beats pin: {ctx}");
            assert!(arbiter.current().is_none(), "{ctx}");
        }
        if input.idle && input.mode != SelectionMode::Pinned {
            assert!(result.profile_id.is_none(), "idle clears: {ctx}");
            assert!(arbiter.current().is_none(), "{ctx}");
        }

        match result.profile_id.as_deref() {
            None => {
                assert!(arbiter.current().is_none(), "None implies reset: {ctx}");
                if !is_gated(&input) {
                    assert!(
                        preferred_candidate(&input).is_none(),
                        "ungated tick with an eligible candidate must not clear: {ctx}"
                    );
                }
            }
            Some(selected) => {
                let chosen = input
                    .candidates
                    .iter()
                    .find(|c| c.profile_id == selected)
                    .unwrap_or_else(|| panic!("ghost selection: {ctx}"));
                assert_eq!(
                    arbiter.current(),
                    Some(selected),
                    "reported selection must be the arbiter's current: {ctx}"
                );
                // A reported selection is either the held current selection or
                // the candidate preferred on this very tick. Nothing else.
                let preferred_id = if is_gated(&input) {
                    None
                } else {
                    preferred_candidate(&input).map(|(id, _)| id)
                };
                assert!(
                    before_current.as_deref() == Some(selected)
                        || preferred_id.as_deref() == Some(selected),
                    "selection is neither held current nor preferred: {ctx}"
                );
                if input.mode == SelectionMode::ActiveAgent && !chosen.category.is_agent() {
                    assert_eq!(
                        before_current.as_deref(),
                        Some(selected),
                        "non-agent in ActiveAgent mode may only be a debounce hold: {ctx}"
                    );
                }
                if input.mode == SelectionMode::Pinned && !is_gated(&input) {
                    assert_eq!(
                        preferred_id.as_deref(),
                        Some(selected),
                        "Pinned is immediate and never debounced: {ctx}"
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Rapid foreground flap & hysteresis
// ---------------------------------------------------------------------------

fn flap_candidates() -> Vec<Candidate> {
    vec![
        candidate("vscode", Category::Development, 60, 1_000, true),
        candidate("blender", Category::Creative, 55, 2_000, true),
        candidate("figma", Category::Creative, 50, 3_000, true),
        candidate("opencode", Category::Agent, 100, 4_000, true),
    ]
}

fn flap_input(
    now_ms: i64,
    foreground: Option<&str>,
    candidates: &[Candidate],
    debounce_ms: u64,
) -> ArbitrationInput {
    ArbitrationInput {
        now_ms,
        mode: SelectionMode::Foreground,
        pinned_profile_id: None,
        idle: false,
        amwin_running: false,
        auto_pause_with_amwin: false,
        fallback_to_priority: true,
        debounce_ms,
        foreground_profile_id: foreground.map(str::to_string),
        candidates: candidates.to_vec(),
    }
}

#[test]
fn flap_fuzz_thousand_steps_never_switches_before_debounce() {
    let candidates = flap_candidates();
    let debounce_ms: u64 = 1_200;
    let mut rng = XorShift64::new(0xF1A9_2026_1225_0003);
    let mut arbiter = Arbiter::new();
    let mut now_ms: i64 = 100_000;

    let mut prev_result: Option<String> = None;
    let mut prev_preferred: Option<String> = None;
    let mut preferred_since: i64 = now_ms;
    let mut switches = 0u32;
    let mut streak_target: Option<String> = None;
    let mut streak_remaining: u32 = 0;

    for step in 0..1_000_u32 {
        // Every ~64 steps, hold one challenger in the foreground long enough
        // to settle legitimately, so legal switches really occur under fuzz.
        if step % 64 == 32 {
            let current = arbiter.current().map(str::to_string);
            streak_target = candidates
                .iter()
                .find(|c| Some(c.profile_id.as_str()) != current.as_deref())
                .map(|c| c.profile_id.clone());
            streak_remaining = 6;
        }
        let (foreground_id, advance) = if streak_remaining > 0 {
            streak_remaining -= 1;
            (streak_target.clone().expect("streak target"), 300_i64)
        } else {
            let id = candidates[rng.below(candidates.len() as u64) as usize]
                .profile_id
                .clone();
            (id, 50 + rng.below(351) as i64)
        };
        now_ms += advance;

        if prev_preferred.as_deref() != Some(foreground_id.as_str()) {
            prev_preferred = Some(foreground_id.clone());
            preferred_since = now_ms;
        }

        let held_before = arbiter.current().map(str::to_string);
        let result = arbiter.evaluate(&flap_input(
            now_ms,
            Some(&foreground_id),
            &candidates,
            debounce_ms,
        ));

        let selected = result
            .profile_id
            .clone()
            .expect("foreground candidate is always present in flap fuzz");
        assert!(
            candidates.iter().any(|c| c.profile_id == selected),
            "step {step}: ghost selection {selected}"
        );
        assert_eq!(
            arbiter.current(),
            Some(selected.as_str()),
            "step {step}: arbiter current must match the reported selection"
        );
        assert!(
            held_before.as_deref() == Some(selected.as_str())
                || selected == foreground_id,
            "step {step}: selection {selected} is neither held {held_before:?} nor foreground {foreground_id}"
        );

        if prev_result.as_deref() != Some(selected.as_str()) {
            if prev_result.is_some() {
                // The only legal non-first switch is a candidate preferred
                // continuously for at least debounce_ms. The previous app
                // never exits in this fuzz, so no exit shortcut applies.
                let held_for = now_ms - preferred_since;
                assert!(
                    held_for >= debounce_ms as i64,
                    "step {step}: premature switch to {selected} after {held_for}ms of preference (debounce {debounce_ms}ms)"
                );
                switches += 1;
            }
            prev_result = Some(selected);
        }
    }
    assert!(
        switches >= 5,
        "forced streaks must produce legal switches: {switches}"
    );
}

#[test]
fn debounce_boundary_is_exact_and_returning_to_current_cancels_pending() {
    let candidates = flap_candidates();
    let debounce_ms = 1_200;
    let mut arbiter = Arbiter::new();

    let first = arbiter.evaluate(&flap_input(
        10_000,
        Some("vscode"),
        &candidates,
        debounce_ms,
    ));
    assert_eq!(first.profile_id.as_deref(), Some("vscode"));

    // Pending starts at 20_000; one ms early must still hold.
    let held = arbiter.evaluate(&flap_input(
        20_000,
        Some("blender"),
        &candidates,
        debounce_ms,
    ));
    assert_eq!(held.profile_id.as_deref(), Some("vscode"));
    let held = arbiter.evaluate(&flap_input(
        21_199,
        Some("blender"),
        &candidates,
        debounce_ms,
    ));
    assert_eq!(
        held.profile_id.as_deref(),
        Some("vscode"),
        "debounce_ms - 1 must hold"
    );

    // Returning to the current app cancels the pending switch entirely.
    let back = arbiter.evaluate(&flap_input(
        21_500,
        Some("vscode"),
        &candidates,
        debounce_ms,
    ));
    assert_eq!(back.profile_id.as_deref(), Some("vscode"));

    // Blender again: the timer restarts at 30_000, so the old (already
    // elapsed) deadline must not settle it.
    let _ = arbiter.evaluate(&flap_input(
        30_000,
        Some("blender"),
        &candidates,
        debounce_ms,
    ));
    let held = arbiter.evaluate(&flap_input(
        31_199,
        Some("blender"),
        &candidates,
        debounce_ms,
    ));
    assert_eq!(
        held.profile_id.as_deref(),
        Some("vscode"),
        "restarted pending must hold at debounce-1"
    );
    let settled = arbiter.evaluate(&flap_input(
        31_200,
        Some("blender"),
        &candidates,
        debounce_ms,
    ));
    assert_eq!(
        settled.profile_id.as_deref(),
        Some("blender"),
        "exactly debounce_ms must settle"
    );
}

#[test]
fn pending_third_app_restarts_timer_and_pending_disappearance_cancels_cleanly() {
    let candidates = flap_candidates();
    let debounce_ms = 1_000;
    let mut arbiter = Arbiter::new();
    assert_eq!(
        arbiter
            .evaluate(&flap_input(0, Some("vscode"), &candidates, debounce_ms))
            .profile_id
            .as_deref(),
        Some("vscode")
    );
    // Blender pending from 5_000, then Figma takes over the foreground.
    assert_eq!(
        arbiter
            .evaluate(&flap_input(
                5_000,
                Some("blender"),
                &candidates,
                debounce_ms
            ))
            .profile_id
            .as_deref(),
        Some("vscode")
    );
    assert_eq!(
        arbiter
            .evaluate(&flap_input(5_900, Some("figma"), &candidates, debounce_ms))
            .profile_id
            .as_deref(),
        Some("vscode")
    );
    // Blender's original deadline (6_000) must not settle anything now.
    assert_eq!(
        arbiter
            .evaluate(&flap_input(6_000, Some("figma"), &candidates, debounce_ms))
            .profile_id
            .as_deref(),
        Some("vscode")
    );
    assert_eq!(
        arbiter
            .evaluate(&flap_input(6_899, Some("figma"), &candidates, debounce_ms))
            .profile_id
            .as_deref(),
        Some("vscode")
    );
    assert_eq!(
        arbiter
            .evaluate(&flap_input(6_900, Some("figma"), &candidates, debounce_ms))
            .profile_id
            .as_deref(),
        Some("figma")
    );

    // Pending target disappears: fallback prefers the current app, pending is
    // cancelled, and its later return must debounce from scratch.
    let mut arbiter = Arbiter::new();
    assert_eq!(
        arbiter
            .evaluate(&flap_input(
                100_000,
                Some("vscode"),
                &candidates,
                debounce_ms
            ))
            .profile_id
            .as_deref(),
        Some("vscode")
    );
    assert_eq!(
        arbiter
            .evaluate(&flap_input(
                101_000,
                Some("blender"),
                &candidates,
                debounce_ms
            ))
            .profile_id
            .as_deref(),
        Some("vscode")
    );
    let without_blender: Vec<Candidate> = candidates
        .iter()
        .filter(|c| c.profile_id != "blender")
        .cloned()
        .collect();
    assert_eq!(
        arbiter
            .evaluate(&flap_input(105_000, None, &without_blender, debounce_ms))
            .profile_id
            .as_deref(),
        Some("vscode"),
        "fallback to the running current app holds it"
    );
    // Blender returns long after its first pending deadline: still debounced.
    assert_eq!(
        arbiter
            .evaluate(&flap_input(
                106_000,
                Some("blender"),
                &candidates,
                debounce_ms
            ))
            .profile_id
            .as_deref(),
        Some("vscode")
    );
    assert_eq!(
        arbiter
            .evaluate(&flap_input(
                106_999,
                Some("blender"),
                &candidates,
                debounce_ms
            ))
            .profile_id
            .as_deref(),
        Some("vscode")
    );
    assert_eq!(
        arbiter
            .evaluate(&flap_input(
                107_000,
                Some("blender"),
                &candidates,
                debounce_ms
            ))
            .profile_id
            .as_deref(),
        Some("blender")
    );
}

#[test]
fn current_process_exit_switches_immediately_mid_pending_and_without_pending() {
    let candidates = flap_candidates();
    let debounce_ms = 60_000;

    // Mid-pending: Blender was just queued, then VS Code exits this tick.
    let mut arbiter = Arbiter::new();
    let _ = arbiter.evaluate(&flap_input(0, Some("vscode"), &candidates, debounce_ms));
    let _ = arbiter.evaluate(&flap_input(
        1_000,
        Some("blender"),
        &candidates,
        debounce_ms,
    ));
    let survivors: Vec<Candidate> = candidates
        .iter()
        .filter(|c| c.profile_id != "vscode")
        .cloned()
        .collect();
    let switched = arbiter.evaluate(&flap_input(1_001, Some("blender"), &survivors, debounce_ms));
    assert_eq!(
        switched.profile_id.as_deref(),
        Some("blender"),
        "exit of the selected process must not wait out the debounce"
    );

    // No pending at all: the exit tick itself discovers the new foreground.
    let mut arbiter = Arbiter::new();
    let _ = arbiter.evaluate(&flap_input(0, Some("vscode"), &candidates, debounce_ms));
    let switched = arbiter.evaluate(&flap_input(10, Some("figma"), &survivors, debounce_ms));
    assert_eq!(switched.profile_id.as_deref(), Some("figma"));
}

#[test]
fn clock_edges_equal_zero_debounce_backwards_and_saturating_extremes() {
    let candidates = flap_candidates();

    // Equal timestamps: no elapsed time, so a positive debounce holds;
    // exactly debounce later it settles.
    let mut arbiter = Arbiter::new();
    let _ = arbiter.evaluate(&flap_input(5_000, Some("vscode"), &candidates, 1_200));
    let _ = arbiter.evaluate(&flap_input(6_000, Some("blender"), &candidates, 1_200));
    assert_eq!(
        arbiter
            .evaluate(&flap_input(6_000, Some("blender"), &candidates, 1_200))
            .profile_id
            .as_deref(),
        Some("vscode"),
        "same-timestamp tick has zero elapsed preference"
    );
    assert_eq!(
        arbiter
            .evaluate(&flap_input(7_200, Some("blender"), &candidates, 1_200))
            .profile_id
            .as_deref(),
        Some("blender")
    );

    // Zero debounce: the pending-creation tick still reports the held
    // current selection; the next tick (even at the same time) settles.
    let mut arbiter = Arbiter::new();
    let _ = arbiter.evaluate(&flap_input(9_000, Some("vscode"), &candidates, 0));
    assert_eq!(
        arbiter
            .evaluate(&flap_input(9_000, Some("blender"), &candidates, 0))
            .profile_id
            .as_deref(),
        Some("vscode"),
        "pending is created on this tick and reported as held"
    );
    assert_eq!(
        arbiter
            .evaluate(&flap_input(9_000, Some("blender"), &candidates, 0))
            .profile_id
            .as_deref(),
        Some("blender"),
        "zero debounce settles on the following tick"
    );

    // Backwards clock: the implementation computes elapsed with
    // saturating_sub and casts to u64, so a negative elapsed wraps to a
    // huge value and settles the pending candidate instead of holding.
    // Pin that observable behaviour explicitly so changing it is a
    // deliberate decision; the key safety property is no panic and no
    // selection outside {held current, pending candidate}.
    let mut arbiter = Arbiter::new();
    let _ = arbiter.evaluate(&flap_input(10_000, Some("vscode"), &candidates, 1_200));
    let _ = arbiter.evaluate(&flap_input(11_000, Some("blender"), &candidates, 1_200));
    let backwards = arbiter.evaluate(&flap_input(10_500, Some("blender"), &candidates, 1_200));
    assert_eq!(
        backwards.profile_id.as_deref(),
        Some("blender"),
        "negative saturating_sub cast to u64 settles pending (documented current behaviour)"
    );

    // Saturating extremes must not overflow-panic: pending anchored near
    // i64::MIN, observed at i64::MAX, saturates to a huge elapsed and
    // settles to the pending candidate (never a ghost, never a panic).
    let mut arbiter = Arbiter::new();
    let _ = arbiter.evaluate(&flap_input(i64::MIN, Some("vscode"), &candidates, 1_200));
    let _ = arbiter.evaluate(&flap_input(i64::MIN, Some("blender"), &candidates, 1_200));
    let extreme = arbiter.evaluate(&flap_input(i64::MAX, Some("blender"), &candidates, 1_200));
    assert_eq!(extreme.profile_id.as_deref(), Some("blender"));

    // The reverse extreme (pending near MAX-observed at MIN) also saturates
    // and settles, again without panic or a foreign selection.
    let mut arbiter = Arbiter::new();
    let _ = arbiter.evaluate(&flap_input(i64::MAX, Some("vscode"), &candidates, 1_200));
    let _ = arbiter.evaluate(&flap_input(i64::MAX, Some("blender"), &candidates, 1_200));
    let extreme = arbiter.evaluate(&flap_input(i64::MIN, Some("blender"), &candidates, 1_200));
    assert_eq!(extreme.profile_id.as_deref(), Some("blender"));
}

// ---------------------------------------------------------------------------
// Orphan helper processes (opencode-pty.exe / opencode-cli.exe)
// ---------------------------------------------------------------------------

const DESKTOP_PATH: &str = r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\OpenCode.exe";
const PTY_ORPHAN_PATH: &str =
    r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode-pty.exe";
const CLI_ORPHAN_PATH: &str =
    r"C:\Users\user\AppData\Roaming\rune-opencode.stable\cli\2.6.0-x64\opencode-cli.exe";
const PTY_CHILD_PATH: &str =
    r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\opencode-pty.exe";
const CLI_CHILD_PATH: &str =
    r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\opencode-cli.exe";
const MISSING_PARENT: u32 = 888_888;
const OWN_PID: u32 = 999_999;

fn proc_entry(
    pid: u32,
    parent_pid: u32,
    name: &str,
    path: &str,
    start_ms: i64,
    has_window: bool,
) -> ProcessEntry {
    ProcessEntry {
        pid,
        parent_pid,
        exe_name: name.to_string(),
        exe_path: path.to_string(),
        start_ms,
        company: String::new(),
        product_name: String::new(),
        has_window,
        package_family: None,
        verified_package_process: false,
    }
}

fn snapshot(
    processes: Vec<ProcessEntry>,
    foreground_pid: Option<u32>,
    taken_at_ms: i64,
) -> DiscoverySnapshot {
    DiscoverySnapshot {
        taken_at_ms,
        processes_taken_at_ms: taken_at_ms,
        processes,
        foreground_pid,
        idle_ms: 0,
    }
}

fn helper_entry(
    pid: u32,
    parent_pid: u32,
    kind: u64,
    start_ms: i64,
    has_window: bool,
) -> ProcessEntry {
    if kind.is_multiple_of(2) {
        proc_entry(
            pid,
            parent_pid,
            "opencode-pty.exe",
            PTY_ORPHAN_PATH,
            start_ms,
            has_window,
        )
    } else {
        proc_entry(
            pid,
            parent_pid,
            "opencode-cli.exe",
            CLI_ORPHAN_PATH,
            start_ms,
            has_window,
        )
    }
}

#[test]
fn helper_names_are_classified_as_helpers() {
    assert!(is_helper_process("opencode-pty.exe"));
    assert!(is_helper_process("opencode-cli.exe"));
    assert!(is_helper_process("OPENCODE-PTY.EXE"));
}

#[test]
fn orphan_helpers_alone_never_create_group_session_or_running_app_randomized() {
    let registry = Registry::build(&Config::default());
    let mut rng = XorShift64::new(0x0E12_2026_1225_0010);

    for iteration in 0..240_u32 {
        let base_pid = 1_000 + (rng.below(5_000) as u32) * 10;
        let base_start = 1_700_000_000_000 + (rng.below(1_000_000) as i64) * 1_000;
        let count = 1 + rng.below(3); // 1..=3 helpers, sometimes chained
        let mut processes = Vec::new();
        for index in 0..count {
            let pid = base_pid + index as u32;
            let parent_pid = match rng.below(4) {
                0 => 0,
                1 => MISSING_PARENT,
                2 if index > 0 => base_pid + (index as u32) - 1,
                _ => 1,
            };
            let start_ms = base_start + ((rng.below(2_000_000) as i64) - 1_000_000) * 1_000;
            processes.push(helper_entry(
                pid,
                parent_pid,
                index,
                start_ms,
                rng.chance(50),
            ));
        }
        let foreground_pid = match rng.below(3) {
            0 => None,
            1 => Some(base_pid + (rng.below(count) as u32)),
            _ => Some(987_654),
        };
        let taken = base_start + 5_000_000;
        shuffle(&mut rng, &mut processes);
        let snap = snapshot(processes, foreground_pid, taken);
        let ctx = format!("iteration {iteration} fg {foreground_pid:?}");

        let (groups, foreground, _) = snap.group(&registry);
        assert!(groups.is_empty(), "orphan helpers created a group: {ctx}");
        assert!(
            foreground.is_none(),
            "orphan helper resolved foreground: {ctx}"
        );

        let mut tracker = SessionTracker::default();
        tracker.update(&groups, taken);
        assert_eq!(
            tracker.sessions().count(),
            0,
            "orphan helper created a session: {ctx}"
        );
        assert!(tracker.get("opencode").is_none(), "{ctx}");

        let running = running_apps(&snap, &registry, OWN_PID, 60);
        assert!(
            running.is_empty(),
            "orphan helper appeared as running app: {ctx}"
        );
    }
}

#[test]
fn orphan_helpers_beside_desktop_randomized_never_anchor_or_join_group() {
    let registry = Registry::build(&Config::default());
    let mut rng = XorShift64::new(0x0E12_2026_1225_0011);

    for iteration in 0..400_u32 {
        let base_pid = 1_000 + (rng.below(5_000) as u32) * 10;
        let desktop_pid = base_pid;
        let orphan_pids = [base_pid + 1, base_pid + 2];
        let child_pid = base_pid + 3;
        let desktop_start = 1_700_000_000_000 + (rng.below(10_000_000) as i64) * 1_000;

        // Orphans older than, newer than, or exactly as old as the desktop.
        let orphan_offset = match rng.below(3) {
            0 => -((rng.below(1_000_000) as i64) + 1) * 1_000,
            1 => ((rng.below(1_000_000) as i64) + 1) * 1_000,
            _ => 0,
        };
        let orphan_count = 1 + rng.below(2) as usize; // 1 or 2 orphans
        let child_present = rng.chance(50);
        let child_offset = (rng.below(3_000) as i64) - 1_500; // within the 2s parent-walk guard

        let mut processes = vec![proc_entry(
            desktop_pid,
            1,
            "OpenCode.exe",
            DESKTOP_PATH,
            desktop_start,
            true,
        )];
        for (index, &orphan_pid) in orphan_pids.iter().enumerate().take(orphan_count) {
            processes.push(helper_entry(
                orphan_pid,
                MISSING_PARENT,
                index as u64,
                desktop_start + orphan_offset + (index as i64) * 1_000,
                rng.chance(30),
            ));
        }
        if child_present {
            let (name, path) = if rng.chance(50) {
                ("opencode-pty.exe", PTY_CHILD_PATH)
            } else {
                ("opencode-cli.exe", CLI_CHILD_PATH)
            };
            processes.push(proc_entry(
                child_pid,
                desktop_pid,
                name,
                path,
                desktop_start + child_offset,
                false,
            ));
        }
        let foreground_pid = if rng.chance(80) {
            Some(desktop_pid)
        } else {
            None
        };
        shuffle(&mut rng, &mut processes);
        let taken = desktop_start + 50_000_000;
        let snap = snapshot(processes, foreground_pid, taken);
        let ctx = format!(
            "iteration {iteration} desktop_start {desktop_start} offset {orphan_offset} child {child_present} fg {foreground_pid:?}"
        );

        let (groups, foreground, _) = snap.group(&registry);
        // Foreground identity only exists when the snapshot carries a
        // foreground pid; the windowed desktop anchors the group either way.
        let expected_foreground = foreground_pid.map(|_| "opencode");
        assert_eq!(foreground.as_deref(), expected_foreground, "{ctx}");
        assert_eq!(groups.len(), 1, "exactly one profile group expected: {ctx}");
        let group = &groups[0];
        assert_eq!(group.profile_id, "opencode", "{ctx}");
        assert!(
            group.has_window,
            "windowed desktop must anchor the group: {ctx}"
        );
        assert_eq!(
            group.processes,
            vec![ProcessIdentity {
                pid: desktop_pid,
                start_ms: desktop_start
            }],
            "group must contain only the desktop root identity: {ctx}"
        );

        let mut tracker = SessionTracker::default();
        tracker.update(&groups, taken);
        let session = tracker
            .get("opencode")
            .unwrap_or_else(|| panic!("missing opencode session: {ctx}"));
        assert_eq!(
            session.start_ms, desktop_start,
            "orphan dragged the anchor: {ctx}"
        );
        assert_eq!(session.process_count, 1, "{ctx}");

        let running = running_apps(&snap, &registry, OWN_PID, 60);
        assert_eq!(running.len(), 1, "{ctx}");
        assert_eq!(running[0].profile_id.as_deref(), Some("opencode"), "{ctx}");
        assert_eq!(
            running[0].session_start_ms,
            Some(desktop_start),
            "running-apps anchor must be the desktop: {ctx}"
        );
        assert_eq!(
            running[0].process_count,
            if child_present { 2 } else { 1 },
            "child helper folds into process count; orphans never do: {ctx}"
        );
        assert_eq!(running[0].window_count, 1, "{ctx}");
    }
}

#[test]
fn desktop_exit_grace_expiry_and_relaunch_randomized_orphan_survives() {
    let registry = Registry::build(&Config::default());
    let mut rng = XorShift64::new(0x0E12_2026_1225_0012);
    let grace_ms: i64 = 4_000;

    for iteration in 0..120_u32 {
        let base_pid = 2_000 + (rng.below(4_000) as u32) * 10;
        let desktop1_pid = base_pid;
        let orphan_pid = base_pid + 1;
        let desktop1_start = 1_700_000_000_000 + (rng.below(1_000_000) as i64) * 1_000;
        let orphan_offset = if rng.chance(50) {
            -((rng.below(1_000_000) as i64) + 1) * 1_000
        } else {
            ((rng.below(1_000_000) as i64) + 1) * 1_000
        };
        let orphan = helper_entry(
            orphan_pid,
            MISSING_PARENT,
            rng.below(2),
            desktop1_start + orphan_offset,
            false,
        );
        let relaunch_within_grace = rng.chance(50);
        let pid_reuse = rng.chance(50);

        let ctx = format!("iteration {iteration}");
        let mut tracker = SessionTracker::new(grace_ms);

        let desktop1 = proc_entry(
            desktop1_pid,
            1,
            "OpenCode.exe",
            DESKTOP_PATH,
            desktop1_start,
            true,
        );
        let snap1 = snapshot(
            vec![orphan.clone(), desktop1],
            Some(desktop1_pid),
            desktop1_start + 10_000,
        );
        let (groups1, _, _) = snap1.group(&registry);
        let seen_at = desktop1_start + 10_000;
        tracker.update(&groups1, seen_at);
        assert_eq!(
            tracker.get("opencode").expect("session").start_ms,
            desktop1_start,
            "{ctx}"
        );

        // Desktop exits; only the surviving orphan helper remains.
        let orphan_only = snapshot(vec![orphan.clone()], None, seen_at + 1_000);
        let (orphan_groups, _, _) = orphan_only.group(&registry);
        assert!(orphan_groups.is_empty(), "{ctx}");
        let missing_since = seen_at + 1_000;
        let expired = tracker.update(&orphan_groups, missing_since);
        assert!(expired.is_empty(), "within grace must not expire: {ctx}");
        assert_eq!(
            tracker.get("opencode").expect("grace session").start_ms,
            desktop1_start,
            "{ctx}"
        );
        let expired = tracker.update(&orphan_groups, missing_since + grace_ms - 1);
        assert!(expired.is_empty(), "grace-1 must not expire: {ctx}");

        if relaunch_within_grace {
            let desktop2_pid = if pid_reuse {
                desktop1_pid
            } else {
                desktop1_pid + 50
            };
            let desktop2_start = missing_since + 2_500;
            let desktop2 = proc_entry(
                desktop2_pid,
                1,
                "OpenCode.exe",
                DESKTOP_PATH,
                desktop2_start,
                true,
            );
            let snap2 = snapshot(
                vec![orphan.clone(), desktop2],
                Some(desktop2_pid),
                desktop2_start + 500,
            );
            let (groups2, _, _) = snap2.group(&registry);
            let expired = tracker.update(&groups2, desktop2_start + 500);
            assert!(
                expired.is_empty(),
                "identity reset reports no expiry: {ctx}"
            );
            let session = tracker.get("opencode").expect("relaunched session");
            assert_eq!(
                session.start_ms, desktop2_start,
                "relaunch (reuse={pid_reuse}) must reset the anchor despite the orphan: {ctx}"
            );
            assert!(
                !session.identities.contains(&ProcessIdentity {
                    pid: orphan_pid,
                    start_ms: desktop1_start + orphan_offset
                }),
                "orphan identity must never enter the session: {ctx}"
            );
        } else {
            let expired = tracker.update(&orphan_groups, missing_since + grace_ms);
            assert_eq!(expired, vec!["opencode".to_string()], "grace expiry: {ctx}");
            assert!(tracker.get("opencode").is_none(), "{ctx}");

            let desktop2_pid = if pid_reuse {
                desktop1_pid
            } else {
                desktop1_pid + 50
            };
            let desktop2_start = missing_since + grace_ms + 20_000;
            let desktop2 = proc_entry(
                desktop2_pid,
                1,
                "OpenCode.exe",
                DESKTOP_PATH,
                desktop2_start,
                true,
            );
            let snap2 = snapshot(
                vec![orphan, desktop2],
                Some(desktop2_pid),
                desktop2_start + 1_000,
            );
            let (groups2, _, _) = snap2.group(&registry);
            tracker.update(&groups2, desktop2_start + 1_000);
            assert_eq!(
                tracker
                    .get("opencode")
                    .expect("post-expiry session")
                    .start_ms,
                desktop2_start,
                "{ctx}"
            );
        }
    }
}

fn profile_group(id: &str, identities: &[(u32, i64)]) -> ProfileProcesses {
    ProfileProcesses {
        profile_id: id.to_string(),
        processes: identities
            .iter()
            .map(|&(pid, start_ms)| ProcessIdentity { pid, start_ms })
            .collect(),
        has_window: false,
    }
}

#[test]
fn session_pid_reuse_resets_unless_a_complete_identity_survives() {
    // Same pid, distinct start_ms, no surviving identity: a new session even
    // when the relaunch lands well inside the grace window.
    let mut tracker = SessionTracker::new(4_000);
    tracker.update(&[profile_group("opencode", &[(200, 5_000)])], 10_000);
    tracker.update(&[profile_group("opencode", &[(200, 9_000)])], 11_000);
    assert_eq!(tracker.get("opencode").unwrap().start_ms, 9_000);

    // One pid is reused while another complete (pid, start_ms) identity
    // survives: the original anchor is retained.
    let mut tracker = SessionTracker::new(4_000);
    tracker.update(
        &[profile_group("opencode", &[(200, 5_000), (201, 5_500)])],
        10_000,
    );
    tracker.update(
        &[profile_group("opencode", &[(200, 9_000), (201, 5_500)])],
        11_000,
    );
    assert_eq!(
        tracker.get("opencode").unwrap().start_ms,
        5_000,
        "surviving identity must retain the anchor"
    );

    // Every identity replaced (same pids, all new starts): reset.
    tracker.update(
        &[profile_group("opencode", &[(200, 20_000), (201, 20_500)])],
        21_000,
    );
    assert_eq!(tracker.get("opencode").unwrap().start_ms, 20_000);
}

#[test]
fn discovery_pid_reuse_with_surviving_classified_child_retains_anchor() {
    let registry = Registry::build(&Config::default());
    let mut tracker = SessionTracker::new(4_000);

    let desktop = proc_entry(200, 1, "OpenCode.exe", DESKTOP_PATH, 5_000, true);
    let child = proc_entry(
        201,
        200,
        "opencode.exe",
        r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\opencode.exe",
        5_500,
        false,
    );
    let orphan = helper_entry(100, MISSING_PARENT, 0, 1_000, false);
    let snap = snapshot(
        vec![orphan.clone(), desktop, child.clone()],
        Some(200),
        10_000,
    );
    let (groups, _, _) = snap.group(&registry);
    tracker.update(&groups, 10_000);
    assert_eq!(tracker.get("opencode").unwrap().start_ms, 5_000);
    assert_eq!(tracker.get("opencode").unwrap().process_count, 2);

    // Desktop pid 200 is reused with a new start 1.5s after the surviving
    // child started (inside the 2s parent-walk guard), so the child identity
    // still folds into the relaunched tree and retains the anchor.
    let relaunched = proc_entry(200, 1, "OpenCode.exe", DESKTOP_PATH, 7_000, true);
    let snap = snapshot(vec![orphan, relaunched, child], Some(200), 11_000);
    let (groups, _, _) = snap.group(&registry);
    let expired = tracker.update(&groups, 11_000);
    assert!(expired.is_empty());
    let session = tracker.get("opencode").unwrap();
    assert_eq!(
        session.start_ms, 5_000,
        "surviving child identity retains anchor"
    );
    assert_eq!(session.process_count, 2);
}

// ---------------------------------------------------------------------------
// Publisher: rate limits, delivery, clears, gate closure
// ---------------------------------------------------------------------------

const APP_A: &str = "111111111111111111";
const APP_B: &str = "222222222222222222";

fn pub_activity(label: &str) -> Activity {
    Activity {
        details: Some(label.to_string()),
        ..Default::default()
    }
}

fn pub_named(name: &str, label: &str) -> Activity {
    Activity {
        name: Some(name.to_string()),
        details: Some(label.to_string()),
        ..Default::default()
    }
}

fn make_publisher_with_gate(gate: Arc<PublicationGate>) -> Publisher<MockTransport> {
    Publisher::new(
        MockTransport::new(),
        4242,
        &ReconnectConfig {
            initial_delay_ms: 1_000,
            max_delay_ms: 30_000,
            jitter_percent: 0,
        },
        gate,
    )
}

fn make_publisher() -> Publisher<MockTransport> {
    make_publisher_with_gate(PublicationGate::new())
}

fn sent_details(publisher: &mut Publisher<MockTransport>) -> Vec<Option<String>> {
    publisher
        .transport_mut()
        .sends
        .iter()
        .map(|(_, activity)| activity.as_ref().and_then(|act| act.details.clone()))
        .collect()
}

fn publisher_settled(publisher: &Publisher<MockTransport>) -> bool {
    let status = publisher.status();
    !status.queued && !status.rate_limited && !status.clear_pending && !status.publication_pending
}

fn assert_publisher_settled(publisher: &Publisher<MockTransport>) {
    let status = publisher.status();
    assert_eq!(
        status.state,
        PublisherState::Ready,
        "must settle Ready: {status:?}"
    );
    assert!(!status.queued, "must not remain queued: {status:?}");
    assert!(
        !status.rate_limited,
        "must not remain rate_limited: {status:?}"
    );
    assert!(
        !status.clear_pending,
        "must not remain clear_pending: {status:?}"
    );
    assert!(
        !status.publication_pending,
        "must not remain publication_pending: {status:?}"
    );
}

#[test]
fn publisher_rate_limit_coalesces_rapid_switches_and_settles_to_latest() {
    let mut publisher = make_publisher();
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);
    assert_eq!(
        sent_details(&mut publisher),
        vec![Some("aa-first".to_string())]
    );

    publisher.set_activity(APP_A, Some(pub_activity("bb-second")), 1_000);
    let status = publisher.status();
    assert!(
        status.rate_limited,
        "second update inside the gap is rate limited"
    );
    assert!(status.queued);
    assert!(status.publication_pending);

    // Rapid switches coalesce: intermediates never reach the wire.
    publisher.set_activity(APP_A, Some(pub_activity("cc-third")), 2_000);
    publisher.set_activity(APP_A, Some(pub_activity("dd-latest")), 3_000);
    publisher.tick(3_999);
    assert_eq!(
        sent_details(&mut publisher).len(),
        1,
        "nothing sends before the gate opens"
    );

    publisher.tick(4_000);
    assert_eq!(
        sent_details(&mut publisher),
        vec![Some("aa-first".to_string()), Some("dd-latest".to_string())],
        "only the first and the latest intents may be sent"
    );
    assert_publisher_settled(&publisher);

    // A stale delayed tick must not resend anything.
    publisher.tick(60_000);
    assert_eq!(sent_details(&mut publisher).len(), 2);
}

#[test]
fn publisher_rolling_window_delays_sixth_update_then_settles() {
    let mut publisher = make_publisher();
    for index in 0..5_i64 {
        let at = index * 4_000;
        publisher.set_activity(APP_A, Some(pub_activity(&format!("label-{index}"))), at);
        publisher.tick(at);
    }
    assert_eq!(sent_details(&mut publisher).len(), 5);

    // Sixth distinct update inside the rolling 20s window waits for the
    // oldest send to leave the window, then settles cleanly.
    publisher.set_activity(APP_A, Some(pub_activity("label-sixth")), 17_000);
    let status = publisher.status();
    assert!(status.rate_limited && status.queued && status.publication_pending);
    publisher.tick(19_999);
    assert_eq!(sent_details(&mut publisher).len(), 5);
    publisher.tick(20_000);
    assert_eq!(sent_details(&mut publisher).len(), 6);
    assert_eq!(
        sent_details(&mut publisher).last().cloned(),
        Some(Some("label-sixth".to_string()))
    );
    assert_publisher_settled(&publisher);
}

#[test]
fn publisher_connect_failures_back_off_without_storm_then_send_only_latest() {
    let mut publisher = make_publisher();
    publisher.transport_mut().connect_failures_remaining = 2;

    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);
    let status = publisher.status();
    assert_eq!(status.state, PublisherState::Backoff);
    assert_eq!(status.reconnect_attempt, 1);
    assert_eq!(status.next_attempt_at, Some(1_000));
    assert!(publisher.transport_mut().sends.is_empty());

    // A newer intent during backoff replaces the queued one.
    publisher.set_activity(APP_A, Some(pub_activity("bb-latest")), 500);
    publisher.tick(999);
    assert_eq!(
        publisher.status().reconnect_attempt,
        1,
        "no connect attempt may happen before the backoff deadline"
    );

    publisher.tick(1_000);
    let status = publisher.status();
    assert_eq!(status.state, PublisherState::Backoff);
    assert_eq!(status.reconnect_attempt, 2);
    assert_eq!(status.next_attempt_at, Some(3_000));

    publisher.tick(2_999);
    assert_eq!(publisher.status().reconnect_attempt, 2);
    publisher.tick(3_000);
    assert_eq!(
        sent_details(&mut publisher),
        vec![Some("bb-latest".to_string())],
        "only the latest intent reaches the wire after recovery"
    );
    assert_publisher_settled(&publisher);
    assert_eq!(publisher.status().reconnect_attempt, 0);
}

#[test]
fn publisher_transient_send_failure_peer_close_and_write_timeout_recover() {
    // Transient I/O failure on the first send.
    let mut publisher = make_publisher();
    publisher.transport_mut().send_failures_remaining = 1;
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);
    assert_eq!(publisher.status().state, PublisherState::Backoff);
    assert!(publisher.transport_mut().sends.is_empty());
    publisher.set_activity(APP_A, Some(pub_activity("bb-latest")), 1_000);
    assert!(
        publisher.transport_mut().sends.is_empty(),
        "backoff must not be bypassed"
    );
    publisher.tick(5_000);
    assert_eq!(
        sent_details(&mut publisher),
        vec![Some("bb-latest".to_string())]
    );
    assert_publisher_settled(&publisher);

    // Peer closes the pipe after an acknowledgement: the acked identity is
    // retained while disconnected, then republished verbatim on recovery.
    let mut publisher = make_publisher();
    publisher.set_activity(APP_A, Some(pub_named("Claude Desktop", "aa-chat")), 0);
    assert_eq!(
        publisher.status().last_acked_name.as_deref(),
        Some("Claude Desktop")
    );
    publisher.transport_mut().peer_closed = true;
    publisher.tick(100);
    let status = publisher.status();
    assert_eq!(status.state, PublisherState::Backoff);
    assert_eq!(status.connected_app_id, None);
    assert!(status.publication_pending);
    assert_eq!(
        status.last_acked_name.as_deref(),
        Some("Claude Desktop"),
        "a dropped pipe must not pretend the remote activity is gone"
    );
    publisher.transport_mut().peer_closed = false;
    let retry_at = publisher
        .status()
        .next_attempt_at
        .expect("backoff deadline");
    publisher.tick(retry_at - 1);
    assert_eq!(
        publisher.transport_mut().sends.len(),
        1,
        "no early reconnect attempt"
    );
    publisher.tick(retry_at);
    assert_eq!(
        publisher.transport_mut().sends.len(),
        2,
        "activity republished after reconnect"
    );
    assert_eq!(
        publisher.transport_mut().sends[1]
            .1
            .as_ref()
            .unwrap()
            .details
            .as_deref(),
        Some("aa-chat")
    );
    assert_publisher_settled(&publisher);

    // Write timeout: sends time out (and disconnect) until the flag clears.
    let mut publisher = make_publisher();
    publisher.transport_mut().write_timeout = true;
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);
    assert_eq!(publisher.status().state, PublisherState::Backoff);
    publisher.set_activity(APP_A, Some(pub_activity("bb-latest")), 1_000);
    publisher.transport_mut().write_timeout = false;
    publisher.tick(5_000);
    assert_eq!(
        sent_details(&mut publisher),
        vec![Some("bb-latest".to_string())]
    );
    assert_publisher_settled(&publisher);
}

#[test]
fn publisher_transport_rate_limit_failure_preserves_named_intent_and_budget() {
    let mut publisher = make_publisher();
    publisher.transport_mut().simulated = false;
    publisher.transport_mut().rate_limit_failures_remaining = 2;

    publisher.set_activity(APP_A, Some(pub_named("OpenCode", "aa-session")), 0);
    assert_eq!(publisher.status().state, PublisherState::Backoff);
    assert_eq!(
        publisher.status().dynamic_name,
        signal_core::model::DynamicNameStatus::Unknown,
        "a transport rate limit must not disable dynamic naming"
    );
    publisher.set_activity(APP_A, Some(pub_named("Codex Desktop", "bb-session")), 1_000);

    publisher.tick(5_000); // consumes the second rate-limit failure
    assert_eq!(publisher.status().state, PublisherState::Backoff);
    assert!(publisher.transport_mut().sends.is_empty());

    // Two successful connects inside a minute now engage the connection
    // budget; the third attempt waits for the oldest to leave the window.
    publisher.tick(10_000);
    assert_eq!(publisher.status().state, PublisherState::Backoff);
    assert_eq!(publisher.status().next_attempt_at, Some(60_000));
    publisher.tick(59_999);
    assert!(publisher.transport_mut().sends.is_empty());
    publisher.tick(60_000);

    let status = publisher.status();
    assert_eq!(
        status.dynamic_name,
        signal_core::model::DynamicNameStatus::Acknowledged
    );
    let sends = &publisher.transport_mut().sends;
    assert_eq!(sends.len(), 1);
    assert_eq!(
        sends[0].1.as_ref().unwrap().name.as_deref(),
        Some("Codex Desktop")
    );
    assert_eq!(
        sends[0].1.as_ref().unwrap().details.as_deref(),
        Some("bb-session")
    );
    assert_publisher_settled(&publisher);
}

#[test]
fn publisher_app_switch_failed_old_clear_keeps_acknowledged_name_then_settles() {
    let mut publisher = make_publisher();
    publisher.transport_mut().simulated = false;
    publisher.set_activity(APP_A, Some(pub_named("Claude Desktop", "aa-chat")), 0);
    assert_eq!(
        publisher.status().last_acked_name.as_deref(),
        Some("Claude Desktop")
    );

    publisher.transport_mut().send_failures_remaining = 1;
    publisher.set_activity(APP_B, Some(pub_named("OpenCode", "bb-coding")), 1_000);
    let status = publisher.status();
    assert_eq!(status.connected_app_id.as_deref(), Some(APP_B));
    assert!(status.rate_limited);
    assert_eq!(
        status.last_acked_name.as_deref(),
        Some("Claude Desktop"),
        "a failed old-identity clear must not claim the old presence is gone"
    );
    assert_eq!(
        publisher.transport_mut().sends.len(),
        1,
        "failed clear is not recorded"
    );

    publisher.tick(4_000);
    assert_eq!(
        publisher.status().last_acked_name.as_deref(),
        Some("OpenCode")
    );
    assert_publisher_settled(&publisher);
    assert_eq!(sent_details(&mut publisher).len(), 2);
}

#[test]
fn publisher_user_clear_blocks_queued_replacement_until_acknowledged() {
    let mut publisher = make_publisher();
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);

    publisher.clear(ClearCause::User, 100);
    let status = publisher.status();
    assert!(
        status.clear_pending,
        "user clear waits out the ordinary update gap"
    );
    assert_eq!(status.clear_cause, Some(ClearCause::User));

    publisher.set_activity(APP_A, Some(pub_activity("bb-replacement")), 200);
    assert!(
        publisher.status().clear_pending,
        "replacement must not overwrite the user clear"
    );

    publisher.tick(3_999);
    assert_eq!(
        sent_details(&mut publisher).len(),
        1,
        "neither clear nor replacement yet"
    );

    publisher.tick(4_000);
    let status = publisher.status();
    assert!(!status.clear_pending);
    assert_eq!(status.clear_ack_at, Some(4_000));
    assert!(
        status.queued,
        "replacement is still owed after the clear ack"
    );
    assert_eq!(
        sent_details(&mut publisher),
        vec![Some("aa-first".to_string()), None],
        "the clear frame must precede any replacement"
    );

    publisher.tick(7_999);
    assert_eq!(sent_details(&mut publisher).len(), 2);
    publisher.tick(8_000);
    assert_eq!(
        sent_details(&mut publisher),
        vec![
            Some("aa-first".to_string()),
            None,
            Some("bb-replacement".to_string())
        ]
    );
    assert_publisher_settled(&publisher);
}

#[test]
fn publisher_revocation_clear_bypasses_gap_and_blocks_replacement() {
    let mut publisher = make_publisher();
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);

    publisher.clear(ClearCause::Revocation, 100);
    let status = publisher.status();
    assert!(
        !status.clear_pending,
        "revocation is a safety clear: no cosmetic gap"
    );
    assert_eq!(status.clear_ack_at, Some(100));
    assert_eq!(
        sent_details(&mut publisher),
        vec![Some("aa-first".to_string()), None]
    );

    publisher.set_activity(APP_A, Some(pub_activity("bb-replacement")), 200);
    assert!(
        publisher.status().queued,
        "replacement waits out the rate gap after the clear"
    );
    publisher.tick(4_099);
    assert_eq!(sent_details(&mut publisher).len(), 2);
    publisher.tick(4_100);
    assert_eq!(sent_details(&mut publisher).len(), 3);
    assert_publisher_settled(&publisher);
}

#[test]
fn publisher_clear_cause_matrix_failed_clear_blocks_only_user_and_revocation() {
    for (cause, blocks_replacement) in [
        (ClearCause::User, true),
        (ClearCause::Revocation, true),
        (ClearCause::Policy, false),
        (ClearCause::Shutdown, false),
    ] {
        let mut publisher = make_publisher();
        publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);

        // Open the ordinary gap, then fail the clear attempt itself.
        publisher.transport_mut().send_failures_remaining = 1;
        publisher.clear(cause, 4_000);
        let status = publisher.status();
        assert_eq!(status.state, PublisherState::Backoff, "cause {cause:?}");
        assert!(status.clear_pending, "cause {cause:?}");
        assert_eq!(status.clear_cause, Some(cause), "cause {cause:?}");

        // Queue a replacement during backoff: it must not be sent early.
        publisher.set_activity(APP_A, Some(pub_activity("bb-replacement")), 5_000);
        assert_eq!(sent_details(&mut publisher).len(), 1, "cause {cause:?}");

        publisher.tick(20_000);
        if blocks_replacement {
            let status = publisher.status();
            assert!(!status.clear_pending, "cause {cause:?} clear acked first");
            assert_eq!(status.clear_ack_at, Some(20_000), "cause {cause:?}");
            assert!(status.queued, "cause {cause:?} replacement still owed");
            assert_eq!(
                sent_details(&mut publisher),
                vec![Some("aa-first".to_string()), None],
                "cause {cause:?} must dispatch the clear before any replacement"
            );
            publisher.tick(25_000);
            assert_eq!(
                sent_details(&mut publisher),
                vec![
                    Some("aa-first".to_string()),
                    None,
                    Some("bb-replacement".to_string())
                ],
                "cause {cause:?}"
            );
        } else {
            assert_eq!(
                sent_details(&mut publisher),
                vec![
                    Some("aa-first".to_string()),
                    Some("bb-replacement".to_string())
                ],
                "cause {cause:?} is satisfied by the replacement acknowledgement"
            );
            assert!(!publisher.status().clear_pending, "cause {cause:?}");
        }
        assert_publisher_settled(&publisher);
    }
}

#[test]
fn publisher_shutdown_clear_paths_are_terminal() {
    // Explicit shutdown clear on a connected publisher.
    let mut publisher = make_publisher();
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);
    assert_eq!(publisher.shutdown(true, 5_000), ShutdownClear::Acknowledged);
    assert_eq!(
        sent_details(&mut publisher),
        vec![Some("aa-first".to_string()), None]
    );
    assert_eq!(publisher.shutdown(true, 6_000), ShutdownClear::Acknowledged);
    assert_eq!(
        publisher.transport_mut().sends.len(),
        2,
        "second shutdown is a cached no-op"
    );
    assert_eq!(publisher.status().state, PublisherState::Closed);
    publisher.set_activity(APP_A, Some(pub_activity("bb-later")), 10_000);
    publisher.clear(ClearCause::User, 11_000);
    publisher.tick(12_000);
    assert_eq!(
        publisher.transport_mut().sends.len(),
        2,
        "Closed is terminal"
    );
    assert_eq!(publisher.transport_mut().connects.len(), 1);

    // Shutdown attempts a pending (rate-limited) user clear directly.
    let mut publisher = make_publisher();
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);
    publisher.clear(ClearCause::User, 100);
    assert!(publisher.status().clear_pending);
    assert_eq!(publisher.shutdown(false, 200), ShutdownClear::Acknowledged);
    assert_eq!(
        sent_details(&mut publisher),
        vec![Some("aa-first".to_string()), None]
    );
    assert!(!publisher.status().clear_pending);
    assert_eq!(publisher.status().state, PublisherState::Closed);

    // Shutdown while the write path is dead reports Unconfirmed and stays
    // terminal: no later tick may resurrect a send.
    let mut publisher = make_publisher();
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);
    publisher.transport_mut().write_timeout = true;
    assert_eq!(publisher.shutdown(true, 5_000), ShutdownClear::Unconfirmed);
    assert_eq!(publisher.transport_mut().sends.len(), 1);
    assert_eq!(publisher.status().state, PublisherState::Closed);
    publisher.transport_mut().write_timeout = false;
    publisher.tick(60_000);
    publisher.set_activity(APP_A, Some(pub_activity("bb-later")), 61_000);
    assert_eq!(publisher.transport_mut().sends.len(), 1);

    // Nothing was ever published.
    let mut publisher = make_publisher();
    assert_eq!(publisher.shutdown(true, 0), ShutdownClear::NothingToClear);
    assert!(publisher.transport_mut().connects.is_empty());
    assert!(publisher.transport_mut().sends.is_empty());
}

#[test]
fn publication_gate_close_stops_all_outbound_immediately() {
    // Closed before the first publish: no connect work at all.
    let gate = PublicationGate::new();
    gate.close();
    let mut publisher = make_publisher_with_gate(gate);
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);
    publisher.tick(10_000);
    publisher.clear(ClearCause::User, 20_000);
    publisher.tick(30_000);
    assert!(
        publisher.transport_mut().connects.is_empty(),
        "closed gate must not connect"
    );
    assert!(
        publisher.transport_mut().sends.is_empty(),
        "closed gate must not send"
    );

    // Closed while an update is rate-limited queued: the queue never drains.
    let gate = PublicationGate::new();
    let mut publisher = make_publisher_with_gate(gate.clone());
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);
    publisher.set_activity(APP_A, Some(pub_activity("bb-queued")), 1_000);
    assert!(publisher.status().rate_limited);
    gate.close();
    publisher.tick(100_000);
    publisher.set_activity(APP_A, Some(pub_activity("cc-later")), 110_000);
    publisher.clear(ClearCause::User, 120_000);
    publisher.tick(130_000);
    assert_eq!(publisher.transport_mut().connects.len(), 1);
    assert_eq!(
        sent_details(&mut publisher),
        vec![Some("aa-first".to_string())]
    );

    // Closed while a backoff retry is scheduled: the retry never fires.
    let gate = PublicationGate::new();
    let mut publisher = make_publisher_with_gate(gate.clone());
    publisher.transport_mut().send_failures_remaining = 1;
    publisher.set_activity(APP_A, Some(pub_activity("aa-first")), 0);
    assert_eq!(publisher.status().state, PublisherState::Backoff);
    gate.close();
    publisher.transport_mut().send_failures_remaining = 0;
    publisher.tick(100_000);
    publisher.set_activity(APP_A, Some(pub_activity("bb-later")), 110_000);
    assert_eq!(publisher.transport_mut().connects.len(), 1);
    assert!(publisher.transport_mut().sends.is_empty());
}

#[test]
fn publisher_random_state_machine_never_overwrites_blocking_clears_and_settles() {
    let mut rng = XorShift64::new(0xD15C_2026_1225_0020);
    let mut publisher = make_publisher();
    let mut now_ms: i64 = 0;
    let mut counter: u32 = 0;
    let mut issued: Vec<String> = Vec::new();
    let mut last_set: Option<(String, String)>;

    counter += 1;
    let initial = format!("act-{counter:03}");
    publisher.set_activity(APP_A, Some(pub_activity(&initial)), 0);
    issued.push(initial.clone());
    last_set = Some((APP_A.to_string(), initial));

    for step in 0..300_u32 {
        now_ms += rng.below(3_000) as i64;
        let before = publisher.status();
        let blocking_before = before.clear_pending
            && matches!(
                before.clear_cause,
                Some(ClearCause::User | ClearCause::Revocation)
            );
        let sends_before = publisher.transport_mut().sends.len();
        let connects_before = publisher.transport_mut().connects.len();
        let ctx = format!("step {step} now {now_ms} before_state {:?}", before.state);

        match rng.below(100) {
            0..=44 => {
                let app_id = if rng.chance(70) { APP_A } else { APP_B };
                let label = if rng.chance(10) {
                    match &last_set {
                        Some((_, label)) => label.clone(),
                        None => {
                            counter += 1;
                            format!("act-{counter:03}")
                        }
                    }
                } else {
                    counter += 1;
                    format!("act-{counter:03}")
                };
                if !issued.contains(&label) {
                    issued.push(label.clone());
                }
                publisher.set_activity(app_id, Some(pub_activity(&label)), now_ms);
                last_set = Some((app_id.to_string(), label));
            }
            45..=69 => publisher.tick(now_ms),
            70..=79 => {
                let cause = [
                    ClearCause::User,
                    ClearCause::Policy,
                    ClearCause::Revocation,
                    ClearCause::Shutdown,
                ][rng.below(4) as usize];
                publisher.clear(cause, now_ms);
            }
            80..=84 => {
                let transport = publisher.transport_mut();
                match rng.below(5) {
                    0 => transport.send_failures_remaining += 1,
                    1 => transport.connect_failures_remaining += 1,
                    2 => transport.rate_limit_failures_remaining += 1,
                    3 => transport.peer_closed = !transport.peer_closed,
                    _ => transport.write_timeout = !transport.write_timeout,
                }
            }
            85..=89 => publisher.force_reconnect(now_ms),
            90..=94 => publisher.invalidate(),
            _ => {
                now_ms += 20_000;
                publisher.tick(now_ms);
            }
        }

        let after = publisher.status();
        assert!(
            publisher.transport_mut().sends.len() >= sends_before,
            "sends are append-only: {ctx}"
        );
        assert!(
            publisher.transport_mut().connects.len() >= connects_before,
            "connects are append-only: {ctx}"
        );

        let all_details = sent_details(&mut publisher);
        for send in &all_details[sends_before..] {
            if blocking_before {
                assert!(
                    send.is_none(),
                    "User/Revocation clear was overwritten by a queued update: {ctx} \
                     before cause {:?} sent {send:?}",
                    before.clear_cause
                );
            }
            if let Some(label) = send {
                assert!(
                    issued.contains(label),
                    "publisher sent a label that was never issued ({label}): {ctx}"
                );
            }
        }
        if let Some(name) = after.last_acked_name.as_deref() {
            assert!(
                issued.iter().any(|label| label == name),
                "last_acked_name {name} was never issued: {ctx}"
            );
        }
        assert_ne!(
            after.state,
            PublisherState::Error,
            "no fatal/invalid input exists in this fuzz, so Error is unreachable: {ctx}"
        );
    }

    // Drain: clear every simulated failure source, then keep offering the
    // final intent on a coarse clock. Rate windows, backoff, the connection
    // budget, and any blocking clear must all settle to the acked intent.
    {
        let transport = publisher.transport_mut();
        transport.send_failures_remaining = 0;
        transport.connect_failures_remaining = 0;
        transport.rate_limit_failures_remaining = 0;
        transport.peer_closed = false;
        transport.write_timeout = false;
        transport.ack_failure_after_write = false;
        transport.fatal_connect = false;
        transport.reject_named_activity = false;
    }
    let mut settled = false;
    for _ in 0..60 {
        now_ms += 10_000;
        publisher.set_activity(APP_A, Some(pub_activity("final-aa")), now_ms);
        publisher.tick(now_ms);
        if publisher_settled(&publisher) {
            settled = true;
            break;
        }
    }
    assert!(
        settled,
        "publisher did not settle after drain: {:?}",
        publisher.status()
    );
    assert_publisher_settled(&publisher);
    assert_eq!(
        sent_details(&mut publisher).last().cloned(),
        Some(Some("final-aa".to_string())),
        "the settled wire state must be the final intent"
    );
}
