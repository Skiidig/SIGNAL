//! Platform-neutral discovery snapshot and grouping rules. Windows APIs produce
//! this data in the app crate; everything here is deterministic and testable.

use std::collections::BTreeMap;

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
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscoverySnapshot {
    pub taken_at_ms: i64,
    pub processes: Vec<ProcessEntry>,
    pub foreground_pid: Option<u32>,
    /// Milliseconds since the last keyboard or mouse input.
    pub idle_ms: u64,
    pub resumed_from_sleep: bool,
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
    pub fn group(&self, registry: &Registry) -> (Vec<ProfileProcesses>, Option<String>, bool) {
        let mut grouped: BTreeMap<String, Vec<ProcessIdentity>> = BTreeMap::new();
        for process in &self.processes {
            if let Some(profile) = registry.classify(&process.exe_name, &process.exe_path) {
                grouped
                    .entry(profile.id.clone())
                    .or_default()
                    .push(ProcessIdentity {
                        pid: process.pid,
                        start_ms: process.start_ms,
                    });
            }
        }
        let groups = grouped
            .into_iter()
            .map(|(profile_id, mut processes)| {
                processes.sort();
                processes.dedup();
                ProfileProcesses {
                    profile_id,
                    processes,
                }
            })
            .collect();

        let foreground_profile = self
            .foreground_pid
            .and_then(|pid| self.resolve_profile_for_pid(registry, pid));

        (groups, foreground_profile, self.amwin_running())
    }

    fn resolve_profile_for_pid(&self, registry: &Registry, pid: u32) -> Option<String> {
        let by_pid: BTreeMap<u32, &ProcessEntry> = self
            .processes
            .iter()
            .map(|process| (process.pid, process))
            .collect();
        let mut current = pid;
        let mut visited = std::collections::BTreeSet::new();
        for _ in 0..8 {
            if !visited.insert(current) {
                return None;
            }
            let process = by_pid.get(&current)?;
            if let Some(profile) = registry.classify(&process.exe_name, &process.exe_path) {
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
        let snapshot = DiscoverySnapshot {
            processes: vec![
                process(
                    1,
                    0,
                    "WindowsTerminal.exe",
                    r"C:\wt\WindowsTerminal.exe",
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
}
