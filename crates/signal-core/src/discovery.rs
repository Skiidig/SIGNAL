//! Platform-neutral discovery snapshot and grouping rules. Windows APIs produce
//! this data in the app crate; everything here is deterministic and testable.

use std::collections::{BTreeMap, BTreeSet};

use crate::registry::Registry;
use crate::session::{ProcessIdentity, ProfileProcesses};

pub const AMWIN_PROCESS_NAMES: &[&str] = &["amwin-richpresence.exe"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessEntry {
    pub pid: u32,
    pub parent_pid: u32,
    pub exe_name: String,
    /// Absolute image path used only for local matching. It is never logged or
    /// published. May be empty when Windows denies access.
    pub exe_path: String,
    /// Process creation time in Unix epoch milliseconds.
    pub start_ms: i64,
    /// Publisher/company from version metadata when it was read for a candidate.
    /// Empty when unavailable or not requested.
    pub company: String,
    /// Product or file description from version metadata for a candidate.
    pub product_name: String,
    /// True when the process owns at least one visible, non-cloaked top-level
    /// window. This is an observation, never an inference from the executable.
    pub has_window: bool,
    /// Verified package family for a full-trust MSIX process, when available.
    pub package_family: Option<String>,
    /// Package family and creation time both came from the current process
    /// handle. Path inference and cached start times never set this flag.
    pub verified_package_process: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscoverySnapshot {
    pub taken_at_ms: i64,
    /// Acquisition time of the process list, preserved through foreground-only samples.
    pub processes_taken_at_ms: i64,
    pub processes: Vec<ProcessEntry>,
    pub foreground_pid: Option<u32>,
    /// Milliseconds since the last keyboard or mouse input.
    pub idle_ms: u64,
}

impl DiscoverySnapshot {
    pub fn amwin_running(&self) -> bool {
        self.processes.iter().any(|process| {
            let name = process.exe_name.to_ascii_lowercase();
            AMWIN_PROCESS_NAMES.contains(&name.as_str())
        })
    }

    /// Group running processes by profile and resolve the foreground profile,
    /// walking parent processes for Electron renderers.
    ///
    /// When a profile has at least one windowed or foreground anchor root
    /// (resolved via [`crate::universal::resolve_root`]), that desktop tree
    /// anchors the profile's session so older unrelated background processes
    /// cannot drag the session start backwards. Profiles with no windowed
    /// anchor (such as legitimate CLI-only agents or tray-minimized apps) keep
    /// all classified processes.
    /// Build the pid index once so a discovery tick can share it across
    /// grouping and running-application derivation.
    pub fn process_index(&self) -> BTreeMap<u32, &ProcessEntry> {
        self.processes
            .iter()
            .map(|process| (process.pid, process))
            .collect()
    }

    pub fn group(&self, registry: &Registry) -> (Vec<ProfileProcesses>, Option<String>, bool) {
        let by_pid = self.process_index();
        self.group_with_index(registry, &by_pid)
    }

    pub fn group_with_index<'a>(
        &'a self,
        registry: &Registry,
        by_pid: &BTreeMap<u32, &'a ProcessEntry>,
    ) -> (Vec<ProfileProcesses>, Option<String>, bool) {
        let mut all_grouped: BTreeMap<String, Vec<ProcessIdentity>> = BTreeMap::new();
        let mut classified_pids: BTreeMap<u32, String> = BTreeMap::new();
        for process in &self.processes {
            if let Some(profile) = registry.classify_observed(
                &process.exe_name,
                &process.exe_path,
                &process.company,
                process.package_family.as_deref(),
            ) {
                classified_pids.insert(process.pid, profile.id.clone());
                all_grouped
                    .entry(profile.id.clone())
                    .or_default()
                    .push(ProcessIdentity {
                        pid: process.pid,
                        start_ms: process.start_ms,
                    });
            }
        }

        let mut anchored_roots: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
        for process in &self.processes {
            let is_anchor = process.has_window || self.foreground_pid == Some(process.pid);
            if !is_anchor {
                continue;
            }
            if crate::identity::is_system_process(&process.exe_name)
                && !crate::identity::is_helper_process(&process.exe_name)
            {
                continue;
            }
            let Some(root) = crate::universal::resolve_root(process.pid, by_pid) else {
                continue;
            };
            if let Some(profile_id) = classified_pids.get(&root.pid) {
                anchored_roots
                    .entry(profile_id.clone())
                    .or_default()
                    .insert(root.pid);
            }
        }

        let mut windowed_grouped: BTreeMap<String, Vec<ProcessIdentity>> = BTreeMap::new();
        for (profile_id, roots) in &anchored_roots {
            let group = windowed_grouped.entry(profile_id.clone()).or_default();
            for &root_pid in roots {
                if let Some(root) = by_pid.get(&root_pid) {
                    group.push(ProcessIdentity {
                        pid: root.pid,
                        start_ms: root.start_ms,
                    });
                }
            }
            for process in &self.processes {
                if classified_pids.get(&process.pid).map(String::as_str)
                    != Some(profile_id.as_str())
                {
                    continue;
                }
                if roots.contains(&process.pid) {
                    continue;
                }
                if self.descends_from_any(process.pid, roots, by_pid) {
                    group.push(ProcessIdentity {
                        pid: process.pid,
                        start_ms: process.start_ms,
                    });
                }
            }
        }

        let groups = all_grouped
            .into_iter()
            .map(|(profile_id, all_processes)| {
                let anchored = windowed_grouped
                    .remove(&profile_id)
                    .filter(|anchored| !anchored.is_empty());
                let has_window = anchored.is_some();
                let mut processes = anchored.unwrap_or(all_processes);
                processes.sort();
                processes.dedup();
                ProfileProcesses {
                    profile_id,
                    processes,
                    has_window,
                }
            })
            .collect();

        let foreground_profile = self
            .foreground_pid
            .and_then(|pid| self.resolve_profile_for_pid(registry, pid, by_pid));

        (groups, foreground_profile, self.amwin_running())
    }

    fn descends_from_any(
        &self,
        pid: u32,
        roots: &BTreeSet<u32>,
        by_pid: &BTreeMap<u32, &ProcessEntry>,
    ) -> bool {
        let mut current = pid;
        let mut visited = BTreeSet::new();
        for _ in 0..8 {
            if !visited.insert(current) {
                return false;
            }
            let Some(process) = by_pid.get(&current) else {
                return false;
            };
            if process.parent_pid == 0 || process.parent_pid == current {
                return false;
            }
            if let Some(parent) = by_pid.get(&process.parent_pid) {
                if parent.start_ms > 0
                    && process.start_ms > 0
                    && parent.start_ms > process.start_ms + 2_000
                {
                    return false;
                }
            }
            if roots.contains(&process.parent_pid) {
                return true;
            }
            current = process.parent_pid;
        }
        false
    }

    fn resolve_profile_for_pid(
        &self,
        registry: &Registry,
        pid: u32,
        by_pid: &BTreeMap<u32, &ProcessEntry>,
    ) -> Option<String> {
        let mut current = pid;
        let mut visited = std::collections::BTreeSet::new();
        for _ in 0..8 {
            if !visited.insert(current) {
                return None;
            }
            let process = by_pid.get(&current)?;
            if let Some(profile) = registry.classify_observed(
                &process.exe_name,
                &process.exe_path,
                &process.company,
                process.package_family.as_deref(),
            ) {
                return Some(profile.id.clone());
            }
            if process.parent_pid == 0 || process.parent_pid == current {
                return None;
            }
            current = process.parent_pid;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::registry::Registry;

    fn process(pid: u32, parent: u32, name: &str, path: &str, start: i64) -> ProcessEntry {
        ProcessEntry {
            pid,
            parent_pid: parent,
            exe_name: name.to_string(),
            exe_path: path.to_string(),
            start_ms: start,
            company: String::new(),
            product_name: String::new(),
            has_window: false,
            package_family: None,
            verified_package_process: false,
        }
    }

    fn registry() -> Registry {
        Registry::build(&Config::default())
    }

    #[test]
    fn groups_multiple_processes_by_profile() {
        let snapshot = DiscoverySnapshot {
            processes: vec![
                process(1, 0, "Code.exe", r"C:\vscode\Code.exe", 1_000),
                process(2, 1, "Code.exe", r"C:\vscode\Code.exe", 1_100),
                process(3, 0, "Blender.exe", r"C:\blender\blender.exe", 2_000),
            ],
            ..Default::default()
        };
        let (groups, _, _) = snapshot.group(&registry());
        let vscode = groups.iter().find(|g| g.profile_id == "vscode").unwrap();
        assert_eq!(vscode.processes.len(), 2);
        let blender = groups.iter().find(|g| g.profile_id == "blender").unwrap();
        assert_eq!(blender.processes.len(), 1);
    }

    #[test]
    fn orca_desktop_and_daemon_host_form_one_profile_group() {
        let snapshot = DiscoverySnapshot {
            processes: vec![
                process(
                    1,
                    0,
                    "Orca.exe",
                    r"C:\Users\user\AppData\Local\Programs\orca\Orca.exe",
                    1_000,
                ),
                process(
                    2,
                    1,
                    "Orca.exe",
                    r"C:\Users\user\AppData\Local\Orca\daemon-host-profiles\profile\1.4.290\build\Orca.exe",
                    1_100,
                ),
                process(
                    3,
                    1,
                    "claude.exe",
                    r"C:\Users\user\AppData\Local\Orca\daemon-host-profiles\profile\worktree\claude.exe",
                    1_200,
                ),
            ],
            foreground_pid: Some(2),
            ..Default::default()
        };
        let (groups, foreground, _) = snapshot.group(&registry());
        let orca: Vec<_> = groups
            .iter()
            .filter(|group| group.profile_id == "orca")
            .collect();
        assert_eq!(orca.len(), 1, "one Orca entry despite multiple processes");
        assert_eq!(orca[0].processes.len(), 2);
        assert_eq!(foreground.as_deref(), Some("orca"));
        assert!(groups.iter().any(|group| group.profile_id == "claude-code"));
    }

    #[test]
    fn foreground_renderer_walks_to_parent_profile() {
        let snapshot = DiscoverySnapshot {
            processes: vec![
                process(1, 0, "Code.exe", r"C:\vscode\Code.exe", 1_000),
                process(2, 1, "Code.exe", r"C:\vscode\Code.exe", 1_100),
            ],
            foreground_pid: Some(2),
            ..Default::default()
        };
        let (_, foreground, _) = snapshot.group(&registry());
        assert_eq!(foreground.as_deref(), Some("vscode"));
    }

    #[test]
    fn foreground_in_unrelated_terminal_does_not_match() {
        // WindowsTerminal.exe is now the windows-terminal built-in, so use
        // Alacritty, which has no built-in profile.
        let snapshot = DiscoverySnapshot {
            processes: vec![
                process(
                    1,
                    0,
                    "alacritty.exe",
                    r"C:\alacritty\alacritty.exe",
                    1_000,
                ),
                process(2, 0, "opencode.exe", r"C:\opencode\opencode.exe", 1_100),
            ],
            foreground_pid: Some(1),
            ..Default::default()
        };
        let (_, foreground, _) = snapshot.group(&registry());
        assert!(foreground.is_none());
    }

    #[test]
    fn amwin_detection_is_exact() {
        let mut snapshot = DiscoverySnapshot {
            processes: vec![process(
                1,
                0,
                "AMWin-RichPresence.exe",
                r"D:\AMWin\AMWin-RichPresence.exe",
                1_000,
            )],
            ..Default::default()
        };
        assert!(snapshot.amwin_running());
        snapshot.processes[0].exe_name = "AMWin-NotReally.exe".into();
        assert!(!snapshot.amwin_running());
    }

    #[test]
    fn cycle_in_parent_chain_is_safe() {
        let snapshot = DiscoverySnapshot {
            processes: vec![
                process(1, 2, "Unknown.exe", "", 1_000),
                process(2, 1, "Other.exe", "", 1_000),
            ],
            foreground_pid: Some(1),
            ..Default::default()
        };
        let (_, foreground, _) = snapshot.group(&registry());
        assert!(foreground.is_none());
    }

    fn windowed(mut p: ProcessEntry) -> ProcessEntry {
        p.has_window = true;
        p
    }

    #[test]
    fn older_pty_helper_does_not_drag_opencode_desktop_session_anchor() {
        // Reproduces LIVE-003-F01: older opencode-pty.exe (13:19:24) alongside
        // newer OpenCode.exe desktop window (23:49:06).
        let pty_start = 1_796_707_164_717;
        let desktop_start = 1_796_744_946_108;
        let now = 1_796_796_160_957;

        let snapshot = DiscoverySnapshot {
            taken_at_ms: now,
            processes: vec![
                process(
                    100,
                    999,
                    "opencode-pty.exe",
                    r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode-pty.exe",
                    pty_start,
                ),
                windowed(process(
                    200,
                    1,
                    "OpenCode.exe",
                    r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\OpenCode.exe",
                    desktop_start,
                )),
                process(
                    201,
                    200,
                    "opencode-pty.exe",
                    r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\opencode-pty.exe",
                    desktop_start + 500,
                ),
            ],
            foreground_pid: Some(200),
            ..Default::default()
        };

        let reg = registry();
        let (groups, fg, _) = snapshot.group(&reg);
        assert_eq!(fg.as_deref(), Some("opencode"));

        let mut tracker = crate::session::SessionTracker::default();
        tracker.update(&groups, now);
        let session = tracker.get("opencode").expect("opencode session");
        assert_eq!(
            session.start_ms, desktop_start,
            "session must anchor on OpenCode.exe, not the older opencode-pty.exe"
        );

        let running = crate::universal::running_apps(&snapshot, &reg, std::process::id(), 60);
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].profile_id.as_deref(), Some("opencode"));
        assert_eq!(running[0].session_start_ms, Some(desktop_start));
        // Child opencode-pty.exe (201) folds into OpenCode.exe's process_count,
        // while orphan opencode-pty.exe (100) does not.
        assert_eq!(running[0].process_count, 2);

        let built = crate::presence::build_presence(crate::presence::BuildInput {
            profile: reg.get("opencode").unwrap(),
            session_start_ms: session.start_ms,
            metadata: None,
            privacy: &crate::config::PrivacyConfig::default(),
            discord_app_id: Some("123456789012345678".into()),
            neutral_artwork: &crate::config::ArtworkConfig::default(),
            allow_dynamic_name: true,
            source: crate::model::SelectionSource::Foreground,
            now_ms: now,
            window_title: None,
        })
        .unwrap();
        assert_eq!(built.snapshot.session_start_ms, desktop_start);
        assert_eq!(
            built.snapshot.activity.timestamps.as_ref().unwrap().start,
            Some(desktop_start / 1_000)
        );
        assert_eq!(
            Some(built.snapshot.session_start_ms),
            running[0].session_start_ms
        );
    }

    #[test]
    fn orphan_pty_helper_alone_is_never_detected_or_shown() {
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 10_000,
            processes: vec![process(
                100,
                999,
                "opencode-pty.exe",
                r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode-pty.exe",
                1_000,
            )],
            ..Default::default()
        };
        let reg = registry();
        let (groups, fg, _) = snapshot.group(&reg);
        assert!(
            groups.is_empty(),
            "orphan helper must not create a profile group"
        );
        assert!(fg.is_none());
        let running = crate::universal::running_apps(&snapshot, &reg, std::process::id(), 60);
        assert!(
            running.is_empty(),
            "orphan helper must not appear in running apps"
        );
    }

    #[test]
    fn orphan_opencode_cli_daemon_alone_is_never_detected_or_shown() {
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 10_000,
            processes: vec![process(
                100,
                999,
                "opencode-cli.exe",
                r"C:\Users\user\AppData\Roaming\rune-opencode.stable\cli\2.6.0-x64\opencode-cli.exe",
                1_000,
            )],
            ..Default::default()
        };
        let reg = registry();
        let (groups, fg, _) = snapshot.group(&reg);
        assert!(
            groups.is_empty(),
            "orphan opencode-cli helper must not create a profile group"
        );
        assert!(fg.is_none());
        let running = crate::universal::running_apps(&snapshot, &reg, std::process::id(), 60);
        assert!(
            running.is_empty(),
            "orphan opencode-cli helper must not appear in running apps"
        );
        assert!(crate::identity::is_helper_process("opencode-cli.exe"));
    }

    #[test]
    fn child_opencode_cli_folds_into_desktop_without_dragging_session_anchor() {
        let cli_start = 1_000;
        let desktop_start = 5_000;
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 50_000,
            processes: vec![
                // Older orphaned daemon: must never anchor the session.
                process(
                    100,
                    999,
                    "opencode-cli.exe",
                    r"C:\Users\user\AppData\Roaming\rune-opencode.stable\cli\2.6.0-x64\opencode-cli.exe",
                    cli_start,
                ),
                windowed(process(
                    200,
                    1,
                    "OpenCode.exe",
                    r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\OpenCode.exe",
                    desktop_start,
                )),
                // Child service process under the desktop root.
                process(
                    201,
                    200,
                    "opencode-cli.exe",
                    r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\opencode-cli.exe",
                    desktop_start + 500,
                ),
            ],
            foreground_pid: Some(200),
            ..Default::default()
        };
        let reg = registry();
        let (groups, fg, _) = snapshot.group(&reg);
        assert_eq!(fg.as_deref(), Some("opencode"));
        let group = groups
            .iter()
            .find(|group| group.profile_id == "opencode")
            .expect("one opencode group");
        assert!(group.has_window, "windowed desktop anchors the group");
        let mut tracker = crate::session::SessionTracker::default();
        tracker.update(&groups, 50_000);
        assert_eq!(
            tracker.get("opencode").unwrap().start_ms,
            desktop_start,
            "session must anchor on the desktop window, not an older opencode-cli daemon"
        );
        let running = crate::universal::running_apps(&snapshot, &reg, std::process::id(), 60);
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].profile_id.as_deref(), Some("opencode"));
        assert_eq!(running[0].session_start_ms, Some(desktop_start));
        // Child opencode-cli.exe (201) folds into the desktop process count,
        // while the orphan daemon (100) does not.
        assert_eq!(running[0].process_count, 2);
    }

    #[test]
    fn group_has_window_reflects_the_windowed_anchor() {
        let reg = registry();
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 50_000,
            processes: vec![
                windowed(process(1, 0, "Code.exe", r"C:\vscode\Code.exe", 1_000)),
                process(
                    2,
                    999,
                    "codex.exe",
                    r"C:\Users\user\AppData\Roaming\npm\node_modules\@openai\codex\bin\codex.exe",
                    2_000,
                ),
            ],
            ..Default::default()
        };
        let (groups, _, _) = snapshot.group(&reg);
        assert!(groups
            .iter()
            .find(|group| group.profile_id == "vscode")
            .unwrap()
            .has_window);
        assert!(!groups
            .iter()
            .find(|group| group.profile_id == "codex-cli")
            .unwrap()
            .has_window);
    }

    #[test]
    fn desktop_termination_and_relaunch_resets_session_despite_surviving_pty_helper() {
        let reg = registry();
        let mut tracker = crate::session::SessionTracker::new(4_000);
        let pty = process(
            100,
            999,
            "opencode-pty.exe",
            r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode-pty.exe",
            1_000,
        );

        // Initial desktop session
        let s1 = DiscoverySnapshot {
            taken_at_ms: 10_000,
            processes: vec![
                pty.clone(),
                windowed(process(
                    200,
                    1,
                    "OpenCode.exe",
                    r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\OpenCode.exe",
                    5_000,
                )),
            ],
            foreground_pid: Some(200),
            ..Default::default()
        };
        let (g1, _, _) = s1.group(&reg);
        tracker.update(&g1, 10_000);
        assert_eq!(tracker.get("opencode").unwrap().start_ms, 5_000);

        // Desktop exits; only orphan PTY helper remains -> expires after grace period
        let s2 = DiscoverySnapshot {
            taken_at_ms: 15_000,
            processes: vec![pty.clone()],
            ..Default::default()
        };
        let (g2, _, _) = s2.group(&reg);
        tracker.update(&g2, 11_000);
        let expired = tracker.update(&g2, 16_000);
        assert_eq!(expired, vec!["opencode".to_string()]);
        assert!(tracker.get("opencode").is_none());

        // Desktop relaunches with new PID and start_ms -> fresh session anchor
        let s3 = DiscoverySnapshot {
            taken_at_ms: 25_000,
            processes: vec![
                pty,
                windowed(process(
                    300,
                    1,
                    "OpenCode.exe",
                    r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\OpenCode.exe",
                    20_000,
                )),
            ],
            foreground_pid: Some(300),
            ..Default::default()
        };
        let (g3, _, _) = s3.group(&reg);
        tracker.update(&g3, 25_000);
        assert_eq!(tracker.get("opencode").unwrap().start_ms, 20_000);
    }

    #[test]
    fn legitimate_cli_only_agents_retain_their_own_session_anchor() {
        let reg = registry();
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 50_000,
            processes: vec![
                windowed(process(
                    10,
                    1,
                    "WindowsTerminal.exe",
                    r"C:\wt\WindowsTerminal.exe",
                    1_000,
                )),
                process(
                    20,
                    10,
                    "opencode.exe",
                    r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode.exe",
                    12_000,
                ),
                process(
                    21,
                    20,
                    "opencode-pty.exe",
                    r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode-pty.exe",
                    12_100,
                ),
                process(
                    30,
                    10,
                    "codex.exe",
                    r"C:\Users\user\AppData\Roaming\npm\node_modules\@openai\codex\bin\codex.exe",
                    15_000,
                ),
                process(
                    40,
                    10,
                    "claude.exe",
                    r"C:\Users\user\.local\bin\claude.exe",
                    18_000,
                ),
            ],
            foreground_pid: Some(10),
            ..Default::default()
        };

        let (groups, _, _) = snapshot.group(&reg);
        let mut tracker = crate::session::SessionTracker::default();
        tracker.update(&groups, 50_000);

        assert_eq!(tracker.get("opencode").unwrap().start_ms, 12_000);
        assert_eq!(tracker.get("codex-cli").unwrap().start_ms, 15_000);
        assert_eq!(tracker.get("claude-code").unwrap().start_ms, 18_000);
    }

    #[test]
    fn windowed_desktop_tree_anchors_over_older_unrelated_windowless_same_exe() {
        let reg = registry();
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 50_000,
            processes: vec![
                // Older unrelated background process with same exe name
                process(
                    10,
                    999,
                    "Orca.exe",
                    r"C:\Users\user\AppData\Local\Orca\daemon-host-profiles\profile\Orca.exe",
                    1_000,
                ),
                // Newer windowed desktop root + its child daemon
                windowed(process(
                    20,
                    1,
                    "Orca.exe",
                    r"C:\Users\user\AppData\Local\Programs\orca\Orca.exe",
                    20_000,
                )),
                process(
                    21,
                    20,
                    "Orca.exe",
                    r"C:\Users\user\AppData\Local\Orca\daemon-host-profiles\profile\Orca.exe",
                    20_500,
                ),
            ],
            foreground_pid: Some(20),
            ..Default::default()
        };

        let (groups, _, _) = snapshot.group(&reg);
        let mut tracker = crate::session::SessionTracker::default();
        tracker.update(&groups, 50_000);
        let running = crate::universal::running_apps(&snapshot, &reg, std::process::id(), 60);

        assert_eq!(tracker.get("orca").unwrap().start_ms, 20_000);
        assert_eq!(running[0].session_start_ms, Some(20_000));
    }

    #[test]
    fn foreground_switch_pinning_pause_resume_reconnect_and_generic_app_preserve_anchor() {
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "exe:notepad.exe#microsoft-corporation".into(),
            display_name: "Notepad".into(),
            exe_names: vec!["notepad.exe".into()],
            company: Some("Microsoft Corporation".into()),
            install_dir_hint: Some(r"C:\Windows\System32".into()),
            enabled: true,
            priority: 40,
            ..Default::default()
        });
        let reg = Registry::build(&config);
        let notepad_id =
            crate::identity::profile_id_for_key("exe:notepad.exe#microsoft-corporation");

        let base = 1_796_700_000_000_i64;
        let mut notepad = windowed(process(
            300,
            1,
            "notepad.exe",
            r"C:\Windows\System32\notepad.exe",
            base + 30_000,
        ));
        notepad.company = "Microsoft Corporation".into();

        let opencode = windowed(process(
            200,
            1,
            "OpenCode.exe",
            r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\OpenCode.exe",
            base + 10_000,
        ));
        let old_pty = process(
            100,
            999,
            "opencode-pty.exe",
            r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode-pty.exe",
            base + 1_000,
        );

        let mut tracker = crate::session::SessionTracker::default();
        let mut arbiter = crate::arbitration::Arbiter::new();
        let mut publisher = crate::discord::publisher::Publisher::new(
            crate::discord::mock::MockTransport::new(),
            std::process::id(),
            &config.reconnect,
            crate::publication::PublicationGate::new(),
        );

        let eval = |tracker: &mut crate::session::SessionTracker,
                    arbiter: &mut crate::arbitration::Arbiter,
                    fg_pid: u32,
                    mode: crate::model::SelectionMode,
                    pinned: Option<&str>,
                    now_ms: i64| {
            let snap = DiscoverySnapshot {
                taken_at_ms: now_ms,
                processes: vec![old_pty.clone(), opencode.clone(), notepad.clone()],
                foreground_pid: Some(fg_pid),
                ..Default::default()
            };
            let (groups, fg_profile, amwin) = snap.group(&reg);
            tracker.update(&groups, now_ms);
            let candidates = tracker
                .sessions()
                .filter_map(|s| {
                    let p = reg.get(&s.profile_id)?;
                    Some(crate::arbitration::Candidate {
                        profile_id: p.id.clone(),
                        category: p.category,
                        priority: p.priority,
                        session_start_ms: s.start_ms,
                        has_window: groups
                            .iter()
                            .find(|group| group.profile_id == s.profile_id)
                            .map(|group| group.has_window)
                            .unwrap_or(false),
                    })
                })
                .collect();
            let decision = arbiter.evaluate(&crate::arbitration::ArbitrationInput {
                now_ms,
                mode,
                pinned_profile_id: pinned.map(str::to_string),
                idle: false,
                amwin_running: amwin,
                auto_pause_with_amwin: false,
                fallback_to_priority: true,
                debounce_ms: 0,
                foreground_profile_id: fg_profile,
                candidates,
            });
            let running = crate::universal::running_apps(&snap, &reg, std::process::id(), 60);
            (decision, running)
        };

        // 1. Foreground OpenCode -> anchor base+10_000 (not base+1_000 from old_pty)
        let (d1, r1) = eval(
            &mut tracker,
            &mut arbiter,
            200,
            crate::model::SelectionMode::Foreground,
            None,
            base + 40_000,
        );
        assert_eq!(d1.profile_id.as_deref(), Some("opencode"));
        assert_eq!(tracker.get("opencode").unwrap().start_ms, base + 10_000);
        assert_eq!(
            r1.iter()
                .find(|a| a.profile_id.as_deref() == Some("opencode"))
                .unwrap()
                .session_start_ms,
            Some(base + 10_000)
        );

        // 2. Foreground switch to generic Notepad (settles after debounce tick) -> anchor base+30_000
        let _ = eval(
            &mut tracker,
            &mut arbiter,
            300,
            crate::model::SelectionMode::Foreground,
            None,
            base + 41_000,
        );
        let (d2, r2) = eval(
            &mut tracker,
            &mut arbiter,
            300,
            crate::model::SelectionMode::Foreground,
            None,
            base + 42_000,
        );
        assert_eq!(d2.profile_id.as_deref(), Some(notepad_id.as_str()));
        assert_eq!(tracker.get(&notepad_id).unwrap().start_ms, base + 30_000);
        assert_eq!(
            r2.iter()
                .find(|a| a.profile_id.as_deref() == Some(notepad_id.as_str()))
                .unwrap()
                .session_start_ms,
            Some(base + 30_000)
        );

        // 3. Pin OpenCode while Notepad is foreground -> OpenCode keeps base+10_000
        let (d3, _) = eval(
            &mut tracker,
            &mut arbiter,
            300,
            crate::model::SelectionMode::Pinned,
            Some("opencode"),
            base + 44_000,
        );
        assert_eq!(d3.profile_id.as_deref(), Some("opencode"));
        assert_eq!(tracker.get("opencode").unwrap().start_ms, base + 10_000);

        // 4. Pause -> selection none, tracker keeps base+10_000; Resume -> still base+10_000
        let (d4, _) = eval(
            &mut tracker,
            &mut arbiter,
            300,
            crate::model::SelectionMode::Paused,
            Some("opencode"),
            base + 46_000,
        );
        assert!(d4.profile_id.is_none());
        assert_eq!(tracker.get("opencode").unwrap().start_ms, base + 10_000);

        let (d5, _) = eval(
            &mut tracker,
            &mut arbiter,
            300,
            crate::model::SelectionMode::Pinned,
            Some("opencode"),
            base + 48_000,
        );
        assert_eq!(d5.profile_id.as_deref(), Some("opencode"));
        assert_eq!(tracker.get("opencode").unwrap().start_ms, base + 10_000);

        // 5. Reconnect (R-17 style outage + recovery) preserves published start timestamp
        let built = crate::presence::build_presence(crate::presence::BuildInput {
            profile: reg.get("opencode").unwrap(),
            session_start_ms: tracker.get("opencode").unwrap().start_ms,
            metadata: None,
            privacy: &config.privacy,
            discord_app_id: Some("123456789012345678".into()),
            neutral_artwork: &config.discord.neutral_artwork,
            allow_dynamic_name: true,
            source: crate::model::SelectionSource::Pinned,
            now_ms: base + 48_000,
            window_title: None,
        })
        .unwrap();
        publisher.set_activity(
            "123456789012345678",
            Some(built.snapshot.activity.clone()),
            base + 48_000,
        );
        publisher.transport_mut().connect_failures_remaining = 1;
        publisher.force_reconnect(base + 50_000);
        publisher.set_activity(
            "123456789012345678",
            Some(built.snapshot.activity.clone()),
            base + 50_000,
        );
        assert_eq!(
            publisher.status().state,
            crate::discord::publisher::PublisherState::Backoff
        );
        let retry_at = publisher.status().next_attempt_at.unwrap_or(base + 60_000);
        publisher.tick(retry_at + 10);
        assert_eq!(
            publisher.status().state,
            crate::discord::publisher::PublisherState::Ready
        );
        let last_sent = publisher
            .transport_mut()
            .sends
            .last()
            .and_then(|(_, act)| act.as_ref())
            .expect("republished activity after reconnect");
        assert_eq!(
            last_sent.timestamps.as_ref().unwrap().start,
            Some((base + 10_000) / 1_000)
        );
    }

    /// FX-P2 test-only adapter: mirrors the native enabled-candidate filter
    /// in `src-tauri/src/engine.rs`. The authoritative gate remains
    /// Codex-owned; disabled profiles stay groupable/tracked above.
    fn enabled_candidates(
        tracker: &crate::session::SessionTracker,
        registry: &Registry,
    ) -> Vec<crate::arbitration::Candidate> {
        tracker
            .sessions()
            .filter_map(|session| {
                let profile = registry.get(&session.profile_id)?;
                if !profile.enabled {
                    return None;
                }
                Some(crate::arbitration::Candidate {
                    profile_id: profile.id.clone(),
                    category: profile.category,
                    priority: profile.priority,
                    session_start_ms: session.start_ms,
                    has_window: false,
                })
            })
            .collect()
    }

    #[test]
    fn fx_p1_sibling_basenames_with_distinct_publishers_group_separately() {
        let mut config = Config::default();
        for (key, name, company) in [
            ("exe:studio.exe#acme", "Acme Studio", "Acme Ltd"),
            ("exe:studio.exe#beta", "Beta Studio", "Beta Corp"),
        ] {
            config.universal_apps.push(crate::config::UniversalApp {
                key: key.into(),
                display_name: name.into(),
                exe_names: vec!["studio.exe".into()],
                company: Some(company.into()),
                enabled: true,
                ..Default::default()
            });
        }
        let reg = Registry::build(&config);
        let acme_id = crate::identity::profile_id_for_key("exe:studio.exe#acme");
        let beta_id = crate::identity::profile_id_for_key("exe:studio.exe#beta");
        let with_company = |pid, path, start, company: &str| {
            let mut entry = process(pid, 0, "Studio.exe", path, start);
            entry.company = company.into();
            entry
        };
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 10_000,
            processes: vec![
                with_company(1, r"C:\Apps\Acme\Studio.exe", 1_000, "Acme Ltd"),
                with_company(2, r"C:\Apps\Beta\Studio.exe", 2_000, "Beta Corp"),
                // Same basename, insufficient identity for either
                // publisher-constrained rule: never grouped.
                with_company(3, r"C:\Apps\Other\Studio.exe", 3_000, ""),
                with_company(4, r"C:\Apps\Other\Studio.exe", 4_000, "Other Corp"),
            ],
            ..Default::default()
        };
        let (groups, _, _) = snapshot.group(&reg);
        let grouped: std::collections::BTreeSet<u32> = groups
            .iter()
            .flat_map(|group| group.processes.iter().map(|identity| identity.pid))
            .collect();
        assert_eq!(grouped, std::collections::BTreeSet::from([1, 2]));
        assert!(groups
            .iter()
            .any(|group| group.profile_id == acme_id && group.processes[0].pid == 1));
        assert!(groups
            .iter()
            .any(|group| group.profile_id == beta_id && group.processes[0].pid == 2));
    }

    #[test]
    fn fx_p1_orphan_pty_beside_cli_only_app_does_not_anchor_it() {
        let reg = registry();
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 50_000,
            processes: vec![
                process(
                    100,
                    999,
                    "opencode-pty.exe",
                    r"C:\cli\node_modules\opencode-pty.exe",
                    1_000,
                ),
                process(20, 10, "opencode.exe", r"C:\cli\opencode.exe", 12_000),
            ],
            ..Default::default()
        };
        let (groups, _, _) = snapshot.group(&reg);
        let mut tracker = crate::session::SessionTracker::default();
        tracker.update(&groups, 50_000);
        let session = tracker.get("opencode").expect("CLI-only session");
        assert_eq!(session.start_ms, 12_000);
        assert_eq!(session.process_count, 1);
        assert_eq!(enabled_candidates(&tracker, &reg).len(), 1);
    }

    #[test]
    fn fx_p1_desktop_relaunch_within_grace_resets_anchor_despite_surviving_pty() {
        let reg = registry();
        let mut tracker = crate::session::SessionTracker::new(4_000);
        let pty = process(
            100,
            999,
            "opencode-pty.exe",
            r"C:\cli\node_modules\opencode-pty.exe",
            1_000,
        );
        let first = DiscoverySnapshot {
            taken_at_ms: 10_000,
            processes: vec![
                pty.clone(),
                windowed(process(
                    200,
                    1,
                    "OpenCode.exe",
                    r"C:\oc\OpenCode.exe",
                    5_000,
                )),
            ],
            foreground_pid: Some(200),
            ..Default::default()
        };
        let (first_groups, _, _) = first.group(&reg);
        tracker.update(&first_groups, 10_000);
        assert_eq!(tracker.get("opencode").unwrap().start_ms, 5_000);

        // Relaunch 1s later (inside grace) with a new pid/start: no complete
        // (pid, start_ms) identity survives, so the anchor resets now.
        let second = DiscoverySnapshot {
            taken_at_ms: 11_000,
            processes: vec![
                pty,
                windowed(process(
                    300,
                    1,
                    "OpenCode.exe",
                    r"C:\oc\OpenCode.exe",
                    9_000,
                )),
            ],
            foreground_pid: Some(300),
            ..Default::default()
        };
        let (second_groups, _, _) = second.group(&reg);
        let expired = tracker.update(&second_groups, 11_000);
        assert!(expired.is_empty());
        assert_eq!(tracker.get("opencode").unwrap().start_ms, 9_000);
    }

    #[test]
    fn fx_p2_disabled_profile_is_grouped_but_adapter_excludes_it() {
        let mut config = Config::default();
        config
            .profile_overrides
            .entry("vscode".into())
            .or_default()
            .enabled = Some(false);
        let reg = Registry::build(&config);
        let snapshot = DiscoverySnapshot {
            processes: vec![process(1, 0, "Code.exe", r"C:\vscode\Code.exe", 1_000)],
            ..Default::default()
        };
        let (groups, _, _) = snapshot.group(&reg);
        assert!(
            groups.iter().any(|group| group.profile_id == "vscode"),
            "disabled profiles remain observable/groupable"
        );
        let mut tracker = crate::session::SessionTracker::default();
        tracker.update(&groups, 2_000);
        assert!(tracker.get("vscode").is_some());
        assert!(
            enabled_candidates(&tracker, &reg).is_empty(),
            "test-only adapter mirrors the native enabled gate"
        );
    }

    #[test]
    fn fx_p2_observed_only_app_is_listed_but_never_grouped_or_eligible() {
        let reg = registry();
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 10_000,
            processes: vec![windowed(process(
                1,
                0,
                "Mystery.exe",
                r"C:\Apps\Mystery\Mystery.exe",
                1_000,
            ))],
            ..Default::default()
        };
        let (groups, _, _) = snapshot.group(&reg);
        assert!(groups.is_empty());
        let running = crate::universal::running_apps(&snapshot, &reg, std::process::id(), 60);
        assert_eq!(running.len(), 1);
        assert!(!running[0].configured);
        assert_eq!(running[0].profile_id, None);
        let mut tracker = crate::session::SessionTracker::default();
        tracker.update(&groups, 10_000);
        assert!(enabled_candidates(&tracker, &reg).is_empty());
    }
}
