//! Session tracking. A session begins when an application is first observed
//! running and ends after a short grace period with no matching processes.
//! Process start time anchors the timer, so switching focus does not reset it.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProcessIdentity {
    pub pid: u32,
    /// Process creation time in Unix epoch milliseconds. Guards against PID reuse.
    pub start_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileProcesses {
    pub profile_id: String,
    pub processes: Vec<ProcessIdentity>,
    /// True when the group was anchored by a windowed/foreground process
    /// tree (a real GUI window), false for windowless background processes.
    pub has_window: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSession {
    pub profile_id: String,
    pub start_ms: i64,
    pub last_seen_ms: i64,
    pub process_count: u32,
    pub identities: BTreeSet<ProcessIdentity>,
}

impl AppSession {
    pub fn duration_ms(&self, now_ms: i64) -> i64 {
        (now_ms - self.start_ms).max(0)
    }
}

#[derive(Clone, Debug)]
pub struct SessionTracker {
    sessions: BTreeMap<String, InternalSession>,
    grace_ms: i64,
}

#[derive(Clone, Debug)]
struct InternalSession {
    start_ms: i64,
    last_seen_ms: i64,
    identities: BTreeSet<ProcessIdentity>,
    missing_since_ms: Option<i64>,
}

impl Default for SessionTracker {
    fn default() -> Self {
        Self::new(4_000)
    }
}

impl SessionTracker {
    pub fn new(grace_ms: i64) -> Self {
        Self {
            sessions: BTreeMap::new(),
            grace_ms: grace_ms.max(0),
        }
    }

    /// Update with the current process-to-profile mapping. Returns profiles whose
    /// sessions expired during this tick.
    pub fn update(&mut self, groups: &[ProfileProcesses], now_ms: i64) -> Vec<String> {
        let mut seen = BTreeSet::new();

        for group in groups {
            if group.processes.is_empty() {
                continue;
            }
            let identities: BTreeSet<ProcessIdentity> = group
                .processes
                .iter()
                .copied()
                .filter(|identity| identity.pid != 0 && identity.start_ms > 0)
                .collect();
            if identities.is_empty() {
                continue;
            }
            // Only a group with at least one verified (pid, start_ms)
            // identity counts as seen. A zero-start ghost group must not
            // keep an existing session alive forever: it falls through to
            // the grace-period expiry below.
            seen.insert(group.profile_id.clone());
            let earliest = identities
                .iter()
                .map(|identity| identity.start_ms)
                .min()
                .unwrap_or(now_ms);

            match self.sessions.get_mut(&group.profile_id) {
                Some(session) => {
                    let overlap = session
                        .identities
                        .iter()
                        .any(|identity| identities.contains(identity));
                    if overlap {
                        session.start_ms = session.start_ms.min(earliest);
                        session.last_seen_ms = now_ms;
                        session.missing_since_ms = None;
                        session.identities = identities;
                    } else {
                        // Every process we knew about was replaced. This is a new
                        // session even if the executable is identical.
                        session.start_ms = earliest;
                        session.last_seen_ms = now_ms;
                        session.missing_since_ms = None;
                        session.identities = identities;
                    }
                }
                None => {
                    self.sessions.insert(
                        group.profile_id.clone(),
                        InternalSession {
                            start_ms: earliest,
                            last_seen_ms: now_ms,
                            identities,
                            missing_since_ms: None,
                        },
                    );
                }
            }
        }

        let mut expired = Vec::new();
        for (profile_id, session) in self.sessions.iter_mut() {
            if seen.contains(profile_id) {
                continue;
            }
            let missing_since = *session.missing_since_ms.get_or_insert(now_ms);
            if now_ms.saturating_sub(missing_since) >= self.grace_ms {
                expired.push(profile_id.clone());
            }
        }
        for profile_id in &expired {
            self.sessions.remove(profile_id);
        }
        expired
    }

    pub fn get(&self, profile_id: &str) -> Option<AppSession> {
        self.sessions.get(profile_id).map(|session| AppSession {
            profile_id: profile_id.to_string(),
            start_ms: session.start_ms,
            last_seen_ms: session.last_seen_ms,
            process_count: session.identities.len() as u32,
            identities: session.identities.clone(),
        })
    }

    pub fn sessions(&self) -> impl Iterator<Item = AppSession> + '_ {
        self.sessions.iter().map(|(id, session)| AppSession {
            profile_id: id.clone(),
            start_ms: session.start_ms,
            last_seen_ms: session.last_seen_ms,
            process_count: session.identities.len() as u32,
            identities: session.identities.clone(),
        })
    }

    pub fn clear(&mut self) {
        self.sessions.clear();
    }

    /// After sleep/resume, a session may still be valid, but the transport and
    /// debounce state are stale. Keeping the start time preserves truthful
    /// session duration.
    pub fn mark_resumed(&mut self, now_ms: i64) {
        for session in self.sessions.values_mut() {
            session.missing_since_ms = None;
            session.last_seen_ms = now_ms;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(id: &str, pid: u32, start: i64) -> ProfileProcesses {
        ProfileProcesses {
            profile_id: id.to_string(),
            processes: vec![ProcessIdentity {
                pid,
                start_ms: start,
            }],
            has_window: false,
        }
    }

    #[test]
    fn creates_session_with_process_start() {
        let mut tracker = SessionTracker::new(4000);
        tracker.update(&[group("vscode", 10, 1_000)], 2_000);
        let session = tracker.get("vscode").unwrap();
        assert_eq!(session.start_ms, 1_000);
        assert_eq!(session.process_count, 1);
    }

    #[test]
    fn timer_does_not_reset_when_switching_focus() {
        let mut tracker = SessionTracker::new(4000);
        tracker.update(&[group("vscode", 10, 1_000)], 2_000);
        tracker.update(&[group("vscode", 10, 1_000)], 60_000);
        assert_eq!(tracker.get("vscode").unwrap().start_ms, 1_000);
    }

    #[test]
    fn grace_period_keeps_session_alive() {
        let mut tracker = SessionTracker::new(4000);
        tracker.update(&[group("vscode", 10, 1_000)], 2_000);
        let expired = tracker.update(&[], 3_000);
        assert!(expired.is_empty());
        assert_eq!(tracker.get("vscode").unwrap().start_ms, 1_000);
        let expired = tracker.update(&[], 7_000);
        assert_eq!(expired, vec!["vscode".to_string()]);
        assert!(tracker.get("vscode").is_none());
    }

    #[test]
    fn quick_restart_with_new_pid_is_new_session() {
        let mut tracker = SessionTracker::new(4000);
        tracker.update(&[group("vscode", 10, 1_000)], 2_000);
        tracker.update(&[group("vscode", 99, 9_000)], 10_000);
        assert_eq!(tracker.get("vscode").unwrap().start_ms, 9_000);
    }

    #[test]
    fn pid_reuse_with_different_start_is_new_session() {
        let mut tracker = SessionTracker::new(4000);
        tracker.update(&[group("vscode", 10, 1_000)], 2_000);
        tracker.update(&[group("vscode", 10, 20_000)], 21_000);
        assert_eq!(tracker.get("vscode").unwrap().start_ms, 20_000);
    }

    #[test]
    fn multiple_processes_use_earliest_start() {
        let mut tracker = SessionTracker::new(4000);
        tracker.update(
            &[ProfileProcesses {
                profile_id: "vscode".into(),
                processes: vec![
                    ProcessIdentity {
                        pid: 10,
                        start_ms: 1_500,
                    },
                    ProcessIdentity {
                        pid: 11,
                        start_ms: 1_000,
                    },
                ],
                has_window: false,
            }],
            2_000,
        );
        assert_eq!(tracker.get("vscode").unwrap().start_ms, 1_000);
        assert_eq!(tracker.get("vscode").unwrap().process_count, 2);
    }

    #[test]
    fn expired_session_is_removed_and_can_restart() {
        let mut tracker = SessionTracker::new(1000);
        tracker.update(&[group("vscode", 10, 1_000)], 2_000);
        tracker.update(&[], 4_000);
        tracker.update(&[group("vscode", 11, 5_000)], 6_000);
        assert_eq!(tracker.get("vscode").unwrap().start_ms, 5_000);
    }

    #[test]
    fn zero_start_ghost_group_never_creates_a_session() {
        let mut tracker = SessionTracker::new(4000);
        tracker.update(&[group("vscode", 10, 0)], 2_000);
        assert!(tracker.get("vscode").is_none());
        assert_eq!(tracker.sessions().count(), 0);
    }

    #[test]
    fn zero_start_ghost_group_does_not_keep_a_session_alive() {
        let mut tracker = SessionTracker::new(4000);
        tracker.update(&[group("vscode", 10, 1_000)], 2_000);
        assert!(tracker.get("vscode").is_some());
        // Only zero-start identities: the group is not "seen", so the
        // session enters its grace period instead of living forever.
        let expired = tracker.update(&[group("vscode", 10, 0)], 3_000);
        assert!(expired.is_empty());
        assert!(tracker.get("vscode").is_some(), "still within grace");
        let expired = tracker.update(&[group("vscode", 10, 0)], 8_000);
        assert_eq!(expired, vec!["vscode".to_string()]);
        assert!(tracker.get("vscode").is_none());
    }

    #[test]
    fn mixed_zero_and_valid_identities_still_create_a_session() {
        let mut tracker = SessionTracker::new(4000);
        tracker.update(
            &[ProfileProcesses {
                profile_id: "vscode".into(),
                processes: vec![
                    ProcessIdentity {
                        pid: 10,
                        start_ms: 0,
                    },
                    ProcessIdentity {
                        pid: 11,
                        start_ms: 1_500,
                    },
                ],
                has_window: false,
            }],
            2_000,
        );
        let session = tracker.get("vscode").unwrap();
        assert_eq!(session.start_ms, 1_500);
        assert_eq!(session.process_count, 1);
    }

    #[test]
    fn fx_p1_partial_identity_survival_retains_anchor() {
        let mut tracker = SessionTracker::new(4000);
        let both = |reused_start: i64| {
            vec![ProfileProcesses {
                profile_id: "vscode".into(),
                processes: vec![
                    ProcessIdentity {
                        pid: 10,
                        start_ms: reused_start,
                    },
                    ProcessIdentity {
                        pid: 11,
                        start_ms: 1_000,
                    },
                ],
                has_window: false,
            }]
        };
        tracker.update(&both(1_000), 2_000);
        // pid 10 is reused (new start); pid 11 survives as a complete
        // (pid, start_ms) identity, so the anchor is retained.
        tracker.update(&both(20_000), 21_000);
        assert_eq!(tracker.get("vscode").unwrap().start_ms, 1_000);
        // No complete identity survives: anchor resets to the new process.
        tracker.update(&[group("vscode", 10, 30_000)], 31_000);
        assert_eq!(tracker.get("vscode").unwrap().start_ms, 30_000);
    }
}
