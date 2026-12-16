//! Eligibility for the opt-in approved-app mock selection policy.

use std::collections::{BTreeMap, BTreeSet};

use crate::config::{Config, UniversalApp};
use crate::discovery::DiscoverySnapshot;
use crate::identity::{is_automatic_package_key, is_helper_process};
use crate::session::ProfileProcesses;

pub fn fresh_process_observation(snapshot: &DiscoverySnapshot, now_ms: i64) -> bool {
    // A normal scan runs every two seconds. Foreground-only samples and
    // repeated configuration rebuilds cannot extend that process evidence.
    const MAX_PROCESS_AGE_MS: i64 = 5_000;
    snapshot.processes_taken_at_ms > 0
        && snapshot.processes_taken_at_ms <= now_ms
        && now_ms.saturating_sub(snapshot.processes_taken_at_ms) <= MAX_PROCESS_AGE_MS
}

/// The saved rule must be coherent, enabled and the sole claim to this
/// package, regardless of priority or whether a competing rule is enabled.
pub fn approved_rule<'a>(config: &'a Config, profile_id: &str) -> Option<&'a UniversalApp> {
    let rule = config.universal_app_by_profile(profile_id)?;
    let family = rule.package_family.as_deref()?;
    let expected = rule.key.strip_prefix("pkg:")?;
    (rule.enabled
        && is_automatic_package_key(&rule.key)
        && family == expected
        && !config
            .custom_profiles
            .iter()
            .any(|custom| custom.id == profile_id)
        && !config.automation.excluded_package_keys.contains(&rule.key)
        && !config.universal_apps.iter().any(|other| {
            !std::ptr::eq(rule, other)
                && other
                    .package_family
                    .as_deref()
                    .is_some_and(|claim| claim.eq_ignore_ascii_case(family))
        }))
    .then_some(rule)
}

/// Use the already grouped current observations, independent of the local
/// Running list cutoff. No provisional name/path match can anchor activity.
pub fn eligible_group_ids<'a>(
    config: &Config,
    snapshot: &DiscoverySnapshot,
    groups: &'a [ProfileProcesses],
    own_pid: u32,
    now_ms: i64,
) -> BTreeSet<&'a str> {
    if !fresh_process_observation(snapshot, now_ms) {
        return BTreeSet::new();
    }
    let verified: BTreeMap<_, _> = snapshot
        .processes
        .iter()
        .filter(|process| process.verified_package_process && process.pid != own_pid)
        .map(|process| (process.pid, process))
        .collect();
    groups
        .iter()
        .filter(|group| {
            let Some(rule) = approved_rule(config, &group.profile_id) else {
                return false;
            };
            !group.processes.is_empty()
                && group.processes.iter().all(|identity| {
                    verified.get(&identity.pid).is_some_and(|process| {
                        process.pid != 0
                            && process.start_ms > 0
                            && process.start_ms == identity.start_ms
                            && process.package_family == rule.package_family
                            && !is_helper_process(&process.exe_name)
                            && rule
                                .exe_names
                                .iter()
                                .any(|name| name.eq_ignore_ascii_case(&process.exe_name))
                    })
                })
        })
        .map(|group| group.profile_id.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProcessEntry, Registry};

    const KEY: &str = "pkg:fixture.editor_fixture123";

    fn fixture() -> (Config, DiscoverySnapshot) {
        let mut config = Config::default();
        config.automation.enabled = true;
        config.universal_apps.push(UniversalApp {
            key: KEY.into(),
            display_name: "Fixture editor".into(),
            exe_names: vec!["fixture.exe".into()],
            package_family: Some("fixture.editor_fixture123".into()),
            enabled: true,
            ..UniversalApp::default()
        });
        let snapshot = DiscoverySnapshot {
            taken_at_ms: 2000,
            processes_taken_at_ms: 2000,
            processes: vec![ProcessEntry {
                pid: 10,
                parent_pid: 0,
                exe_name: "fixture.exe".into(),
                exe_path: String::new(),
                start_ms: 1000,
                company: String::new(),
                product_name: String::new(),
                has_window: false,
                package_family: Some("fixture.editor_fixture123".into()),
                verified_package_process: true,
            }],
            ..DiscoverySnapshot::default()
        };
        (config, snapshot)
    }

    fn eligible(config: &Config, snapshot: &DiscoverySnapshot, now: i64) -> Vec<String> {
        let (groups, _, _) = snapshot.group(&Registry::build(config));
        eligible_group_ids(config, snapshot, &groups, 99, now)
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn approved_package_cli_is_eligible_independently_of_window_or_list() {
        let (mut config, snapshot) = fixture();
        config.discovery.show_running_apps = false;
        assert_eq!(
            eligible(&config, &snapshot, 2_000),
            [config.universal_apps[0].profile_id()]
        );
        let mut unapproved = config.clone();
        unapproved.universal_apps.clear();
        assert!(eligible(&unapproved, &snapshot, 2_000).is_empty());
        config.universal_apps[0].enabled = false;
        assert!(eligible(&config, &snapshot, 2_000).is_empty());
    }

    #[test]
    fn exclusion_and_ambiguous_package_claims_override_enabled_rules() {
        let (mut config, snapshot) = fixture();
        config.automation.excluded_package_keys.insert(KEY.into());
        assert!(eligible(&config, &snapshot, 2_000).is_empty());
        config.automation.excluded_package_keys.clear();
        let mut competing = config.universal_apps[0].clone();
        competing.key = "pkg:fixture.other_fixture123".into();
        competing.enabled = false;
        config.universal_apps.push(competing);
        assert!(eligible(&config, &snapshot, 2_000).is_empty());
    }

    #[test]
    fn stale_inferred_and_cached_process_facts_cannot_admit() {
        let (config, mut snapshot) = fixture();
        snapshot.taken_at_ms = 7_001;
        assert!(eligible(&config, &snapshot, 7_001).is_empty());
        assert_eq!(eligible(&config, &snapshot, 7_000).len(), 1);
        assert!(eligible(&config, &snapshot, 1_999).is_empty());
        snapshot.processes[0].verified_package_process = false;
        assert!(eligible(&config, &snapshot, 2_000).is_empty());
        snapshot.processes[0].verified_package_process = true;
        snapshot.processes[0].start_ms = 0;
        assert!(eligible(&config, &snapshot, 2_000).is_empty());
    }

    #[test]
    fn a_sibling_executable_cannot_inherit_approval_for_the_package() {
        let (config, mut snapshot) = fixture();
        snapshot.processes[0].exe_name = "sibling.exe".into();
        let (groups, _, _) = snapshot.group(&Registry::build(&config));
        assert_eq!(groups.len(), 1, "the legacy matcher recognizes the package");
        assert!(eligible_group_ids(&config, &snapshot, &groups, 99, 2_000).is_empty());
    }

    #[test]
    fn packaged_window_approval_distinguishes_os_identity_from_install_paths_and_aliases() {
        use crate::identity::IdentityConfidence;
        use crate::universal::running_apps;

        let (mut config, mut snapshot) = fixture();
        let process = &mut snapshot.processes[0];
        process.has_window = true;
        process.exe_path =
            r"C:\Program Files\WindowsApps\Fixture.Editor_2.4.0.0_x64__fixture123\fixture.exe"
                .into();
        snapshot.foreground_pid = Some(process.pid);
        let original = process.clone();
        let profile = config.universal_apps.remove(0);
        let registry = Registry::build(&config);
        let rows = running_apps(&snapshot, &registry, 99, 10);
        assert_eq!(rows[0].key, KEY);
        assert_eq!(rows[0].identity, IdentityConfidence::VerifiedPackage);
        assert!(eligible(&config, &snapshot, 2_000).is_empty());

        config.universal_apps.push(profile);
        assert_eq!(
            eligible(&config, &snapshot, 2_000),
            [config.universal_apps[0].profile_id()]
        );
        config.automation.excluded_package_keys.insert(KEY.into());
        assert!(eligible(&config, &snapshot, 2_000).is_empty());
        config.automation.excluded_package_keys.clear();

        // A path-derived family or metadata-denied process can still be
        // displayed locally, but it supplies no verified package evidence.
        snapshot.processes[0].verified_package_process = false;
        let registry = Registry::build(&config);
        assert_ne!(
            running_apps(&snapshot, &registry, 99, 10)[0].identity,
            IdentityConfidence::VerifiedPackage
        );
        assert!(eligible(&config, &snapshot, 2_000).is_empty());
        snapshot.processes[0].exe_path.clear();
        snapshot.processes[0].package_family = None;
        snapshot.processes[0].start_ms = 0;
        assert!(eligible(&config, &snapshot, 2_000).is_empty());

        snapshot.processes[0] = original.clone();
        snapshot.processes[0].package_family = Some("fixture.viewer_fixture123".into());
        assert!(eligible(&config, &snapshot, 2_000).is_empty());
        snapshot.processes[0] = original;
        for alias in ["fixture-alias.exe", "msedgewebview2.exe"] {
            snapshot.processes[0].exe_name = alias.into();
            assert!(
                eligible(&config, &snapshot, 2_000).is_empty(),
                "accepted {alias}"
            );
        }
    }
}
