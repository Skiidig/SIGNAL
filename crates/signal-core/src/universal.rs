//! Universal application observations.
//!
//! `RunningApp` is what the local UI may show. It is deliberately separate from
//! [`crate::model::DetectedApp`], which only contains configured profiles and can
//! drive publication. An observed but unapproved application can never become an
//! activity through this module.

use serde::{Deserialize, Serialize};

use crate::discovery::{DiscoverySnapshot, ProcessEntry};
use crate::identity::{
    canonical_key, clean_display_name, curated_display_name, friendly_name, is_helper_process,
    is_system_process, normalize_exe_name, AppSource, IdentityConfidence,
};
use crate::model::Category;
use crate::registry::Registry;

pub const MAX_RUNNING_APPS: usize = 60;
const MAX_PARENT_WALK: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningApp {
    pub key: String,
    pub display_name: String,
    pub exe_name: String,
    pub category: Category,
    /// True only when the owner saved a universal rule for this key.
    pub configured: bool,
    /// A configured rule exists but is disabled.
    pub enabled: bool,
    pub profile_id: Option<String>,
    pub source: AppSource,
    /// Number of observed window-owning processes attributed to this app.
    pub window_count: u32,
    /// Number of distinct processes in the attributed group.
    pub process_count: u32,
    pub foreground: bool,
    pub session_start_ms: Option<i64>,
    pub package_family: Option<String>,
    pub identity: IdentityConfidence,
    /// Local image path used only to resolve a local icon and matching hints.
    /// Never serialized to the dashboard or published.
    #[serde(skip)]
    pub exe_path: String,
    /// Publisher metadata observed with the process. Local only.
    #[serde(skip)]
    pub company: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CatalogSource {
    StartMenu,
    Registry,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogEntry {
    pub key: String,
    pub display_name: String,
    pub exe_name: String,
    pub company: String,
    pub product_name: String,
    pub package_family: Option<String>,
    pub source: CatalogSource,
    /// Local-only target path. Never serialized to the dashboard.
    #[serde(skip)]
    pub exe_path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledCatalog {
    pub entries: Vec<CatalogEntry>,
    pub scanned_at_ms: i64,
    /// True when a bound or an unreadable source stopped a complete scan.
    pub partial: bool,
    pub skipped: u32,
    pub errors: u32,
}

/// Resolve the logical application that owns a window. Walks only through
/// same-named processes or known helpers, and refuses to attribute a window to
/// the Windows shell. PID reuse is guarded by creation time.
pub fn resolve_root<'a>(
    pid: u32,
    by_pid: &std::collections::BTreeMap<u32, &'a ProcessEntry>,
) -> Option<&'a ProcessEntry> {
    let mut current = *by_pid.get(&pid)?;
    if is_system_process(&current.exe_name) && !is_helper_process(&current.exe_name) {
        return None;
    }
    let mut visited = std::collections::BTreeSet::new();
    visited.insert(current.pid);

    for _ in 0..MAX_PARENT_WALK {
        let Some(parent) = by_pid.get(&current.parent_pid).copied() else {
            break;
        };
        if parent.pid == current.pid || parent.pid == 0 || !visited.insert(parent.pid) {
            break;
        }
        if is_system_process(&parent.exe_name) {
            break;
        }
        let same_exe =
            normalize_exe_name(&parent.exe_name) == normalize_exe_name(&current.exe_name);
        let helper = is_helper_process(&current.exe_name);
        if !same_exe && !helper {
            break;
        }
        // A parent created after its child is inconsistent (PID reuse or a
        // synthetic fixture); do not merge across it.
        if parent.start_ms > 0 && current.start_ms > 0 && parent.start_ms > current.start_ms + 2_000
        {
            break;
        }
        current = parent;
    }
    if is_helper_process(&current.exe_name) {
        // The helper could not be attributed to a real application; do not offer
        // the helper as its own user-facing app.
        return None;
    }
    Some(current)
}

fn entry_key(entry: &ProcessEntry) -> String {
    canonical_key(
        &entry.exe_name,
        &entry.company,
        entry.package_family.as_deref(),
    )
}

fn display_for(entry: &ProcessEntry) -> String {
    curated_display_name(
        &entry.exe_name,
        &entry.product_name,
        &entry.company,
        entry.package_family.as_deref(),
    )
    .map(str::to_string)
    .unwrap_or_else(|| friendly_name(&entry.exe_name, &entry.product_name, ""))
}

fn confidence_for(entry: &ProcessEntry) -> IdentityConfidence {
    if entry.verified_package_process
        && entry
            .package_family
            .as_deref()
            .is_some_and(|family| !family.is_empty())
    {
        IdentityConfidence::VerifiedPackage
    } else if !entry.company.trim().is_empty() || !entry.product_name.trim().is_empty() {
        IdentityConfidence::VerifiedMetadata
    } else if !entry.exe_name.trim().is_empty() {
        IdentityConfidence::BasenameOnly
    } else {
        IdentityConfidence::Unresolved
    }
}

#[derive(Default)]
struct Accumulated {
    display_name: String,
    exe_name: String,
    exe_path: String,
    company: String,
    window_count: u32,
    pids: std::collections::BTreeSet<u32>,
    foreground: bool,
    session_start_ms: Option<i64>,
    package_family: Option<String>,
    confidence: Option<IdentityConfidence>,
    configured_profile: Option<String>,
    profile_source: Option<AppSource>,
}

/// Build the bounded, deterministic list of observed user-facing applications.
///
/// A process is an anchor when it owns a visible top-level window or is the
/// current foreground process. Helpers are folded into their ancestor. The
/// method is pure so Windows acquisition can be tested with synthetic fixtures.
pub fn running_apps(
    snapshot: &DiscoverySnapshot,
    registry: &Registry,
    own_pid: u32,
    limit: usize,
) -> Vec<RunningApp> {
    let by_pid = snapshot.process_index();
    running_apps_with_index(snapshot, registry, own_pid, limit, &by_pid)
}

pub fn running_apps_with_index<'a>(
    snapshot: &'a DiscoverySnapshot,
    registry: &Registry,
    own_pid: u32,
    limit: usize,
    by_pid: &std::collections::BTreeMap<u32, &'a ProcessEntry>,
) -> Vec<RunningApp> {
    let mut grouped: std::collections::BTreeMap<String, Accumulated> =
        std::collections::BTreeMap::new();
    let mut charts: std::collections::BTreeMap<u32, u32> = std::collections::BTreeMap::new();
    let mut root_keys: std::collections::BTreeMap<u32, String> = std::collections::BTreeMap::new();

    let foreground_key = snapshot
        .foreground_pid
        .filter(|pid| *pid != own_pid)
        .and_then(|pid| resolve_root(pid, by_pid))
        .map(entry_key)
        .filter(|key| !key.is_empty());

    for process in &snapshot.processes {
        if process.pid == own_pid {
            continue;
        }
        let is_anchor = process.has_window || snapshot.foreground_pid == Some(process.pid);
        if !is_anchor {
            continue;
        }
        if is_system_process(&process.exe_name) && !is_helper_process(&process.exe_name) {
            continue;
        }
        let Some(root) = resolve_root(process.pid, by_pid) else {
            continue;
        };
        charts.insert(process.pid, root.pid);
        let key = entry_key(root);
        if key.is_empty() {
            continue;
        }
        root_keys.insert(root.pid, key.clone());
        let profile = registry.classify_observed(
            &root.exe_name,
            &root.exe_path,
            &root.company,
            root.package_family.as_deref(),
        );
        let accumulated = grouped.entry(key.clone()).or_default();
        if accumulated.display_name.is_empty() {
            accumulated.display_name = profile
                .map(|profile| profile.display_name.clone())
                .unwrap_or_else(|| display_for(root));
            accumulated.exe_name = root.exe_name.clone();
            accumulated.exe_path = root.exe_path.clone();
            accumulated.company = root.company.clone();
            accumulated.package_family = root.package_family.clone();
            accumulated.confidence = Some(confidence_for(root));
            accumulated.configured_profile = profile.map(|profile| profile.id.clone());
            accumulated.profile_source = profile.map(|profile| profile.source);
        }
        accumulated.window_count += 1;
        accumulated.pids.insert(root.pid);
        accumulated.pids.insert(process.pid);
        if foreground_key.as_deref() == Some(key.as_str()) {
            accumulated.foreground = true;
        }
        if root.start_ms > 0 {
            accumulated.session_start_ms = Some(
                accumulated
                    .session_start_ms
                    .map(|current| current.min(root.start_ms))
                    .unwrap_or(root.start_ms),
            );
        }
    }

    // Fold helper processes into the applications they serve so the process
    // count reflects the real footprint without creating separate rows.
    for process in &snapshot.processes {
        if process.pid == own_pid {
            continue;
        }
        // Helpers are folded into the app they serve; other system processes are
        // not part of any user-facing application.
        if is_system_process(&process.exe_name) && !is_helper_process(&process.exe_name) {
            continue;
        }
        let mut current = process.pid;
        let mut owner = None;
        for _ in 0..MAX_PARENT_WALK {
            if let Some(found) = charts.get(&current).copied() {
                owner = Some(found);
                break;
            }
            let Some(entry) = by_pid.get(&current) else {
                break;
            };
            if entry.parent_pid == 0 || entry.parent_pid == entry.pid {
                break;
            }
            current = entry.parent_pid;
        }
        if let Some(owner) = owner {
            if let Some(key) = root_keys.get(&owner) {
                if let Some(app) = grouped.get_mut(key) {
                    app.pids.insert(process.pid);
                }
            }
        }
    }

    let mut apps: Vec<RunningApp> = grouped
        .into_iter()
        .map(|(key, accumulated)| {
            let profile = accumulated
                .configured_profile
                .as_deref()
                .and_then(|id| registry.get(id));
            let configured = profile.is_some();
            // Configured apps report their (policy-resolved) enabled state.
            // Unconfigured apps are enabled only when Smart Auto makes them
            // eligible to show; in Manual mode this is always false.
            let enabled = match profile {
                Some(profile) => profile.enabled,
                None => registry.smart_running_enabled(
                    &key,
                    &accumulated.exe_name,
                    &accumulated.display_name,
                    Category::Other,
                    accumulated.package_family.as_deref(),
                    accumulated.window_count,
                ),
            };
            RunningApp {
                key,
                display_name: accumulated.display_name,
                exe_name: accumulated.exe_name,
                category: profile
                    .map(|profile| profile.category)
                    .unwrap_or(Category::Other),
                configured,
                enabled,
                profile_id: profile.map(|profile| profile.id.clone()),
                source: accumulated.profile_source.unwrap_or(AppSource::Universal),
                window_count: accumulated.window_count,
                process_count: accumulated.pids.len().max(1) as u32,
                foreground: accumulated.foreground,
                session_start_ms: accumulated.session_start_ms,
                package_family: accumulated.package_family,
                identity: accumulated
                    .confidence
                    .unwrap_or(IdentityConfidence::BasenameOnly),
                exe_path: accumulated.exe_path,
                company: accumulated.company,
            }
        })
        .collect();

    apps.sort_by(|a, b| {
        b.foreground
            .cmp(&a.foreground)
            .then_with(|| b.configured.cmp(&a.configured))
            .then_with(|| {
                a.display_name
                    .to_ascii_lowercase()
                    .cmp(&b.display_name.to_ascii_lowercase())
            })
            .then_with(|| a.key.cmp(&b.key))
    });
    apps.truncate(limit.clamp(1, MAX_RUNNING_APPS));
    apps
}

/// Merge catalog entries from independent sources. A package identity is
/// stronger than a shortcut, which is stronger than an uninstall registration.
/// The executable target is kept local and never serialized.
pub fn dedupe_catalog(
    entries: Vec<CatalogEntry>,
    partial: bool,
    skipped: u32,
    errors: u32,
    scanned_at_ms: i64,
    limit: usize,
) -> InstalledCatalog {
    let mut by_key: std::collections::BTreeMap<String, (u8, CatalogEntry)> =
        std::collections::BTreeMap::new();
    for entry in entries {
        if entry.key.is_empty() || entry.display_name.trim().is_empty() {
            continue;
        }
        let rank = match entry.source {
            CatalogSource::Registry => 1,
            CatalogSource::StartMenu => 2,
        } + if entry.package_family.is_some() { 2 } else { 0 };
        match by_key.get(&entry.key) {
            Some((current_rank, _)) if *current_rank >= rank => {}
            _ => {
                by_key.insert(entry.key.clone(), (rank, entry));
            }
        }
    }
    let mut entries: Vec<CatalogEntry> = by_key
        .into_values()
        .map(|(_, entry)| CatalogEntry {
            display_name: curated_display_name(
                &entry.exe_name,
                &entry.product_name,
                &entry.company,
                entry.package_family.as_deref(),
            )
            .map(str::to_string)
            .or_else(|| clean_display_name(&entry.display_name))
            .unwrap_or_else(|| friendly_name(&entry.exe_name, "", "")),
            ..entry
        })
        .collect();
    entries.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
            .then_with(|| a.key.cmp(&b.key))
    });
    let mut truncated = partial;
    if entries.len() > limit {
        entries.truncate(limit);
        truncated = true;
    }
    InstalledCatalog {
        entries,
        scanned_at_ms,
        partial: truncated,
        skipped,
        errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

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

    fn windowed(mut process: ProcessEntry) -> ProcessEntry {
        process.has_window = true;
        process
    }

    #[test]
    fn window_owner_becomes_one_running_app() {
        let snapshot = DiscoverySnapshot {
            processes: vec![windowed(process(
                10,
                1,
                "Studio.exe",
                r"C:\Apps\Studio\Studio.exe",
                1_000,
            ))],
            ..Default::default()
        };
        let apps = running_apps(
            &snapshot,
            &Registry::build(&Config::default()),
            std::process::id(),
            60,
        );
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].display_name, "Studio");
        assert_eq!(apps[0].window_count, 1);
        assert!(!apps[0].configured);
    }

    #[test]
    fn electron_renderer_folds_into_the_root_application() {
        let mut snapshot = DiscoverySnapshot {
            processes: vec![
                windowed(process(10, 1, "App.exe", r"C:\Apps\App.exe", 1_000)),
                windowed(process(11, 10, "App.exe", r"C:\Apps\App.exe", 1_100)),
                process(12, 11, "msedgewebview2.exe", r"C:\Apps\webview.exe", 1_200),
            ],
            ..Default::default()
        };
        snapshot.processes[2].has_window = false;
        let apps = running_apps(
            &snapshot,
            &Registry::build(&Config::default()),
            std::process::id(),
            60,
        );
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].process_count, 3);
        assert_eq!(apps[0].window_count, 2);
    }

    #[test]
    fn an_unrelated_parent_with_a_window_is_not_merged() {
        let snapshot = DiscoverySnapshot {
            processes: vec![
                windowed(process(1, 0, "Terminal.exe", r"C:\Term\Terminal.exe", 500)),
                windowed(process(2, 1, "Helper.exe", r"C:\Term\Helper.exe", 1_000)),
            ],
            ..Default::default()
        };
        let apps = running_apps(
            &snapshot,
            &Registry::build(&Config::default()),
            std::process::id(),
            60,
        );
        assert_eq!(apps.len(), 2);
    }

    #[test]
    fn shell_windows_are_never_offered() {
        let snapshot = DiscoverySnapshot {
            processes: vec![
                windowed(process(1, 0, "explorer.exe", r"C:\Windows\explorer.exe", 1)),
                windowed(process(
                    2,
                    0,
                    "ApplicationFrameHost.exe",
                    r"C:\Windows\System32\ApplicationFrameHost.exe",
                    2,
                )),
                windowed(process(3, 0, "signal.exe", r"D:\v1\signal.exe", 3)),
            ],
            ..Default::default()
        };
        let apps = running_apps(&snapshot, &Registry::build(&Config::default()), 3, 60);
        assert!(apps.is_empty());
    }

    #[test]
    fn foreground_marker_and_session_start_are_stable() {
        let snapshot = DiscoverySnapshot {
            processes: vec![
                windowed(process(10, 1, "App.exe", r"C:\Apps\App.exe", 5_000)),
                windowed(process(11, 10, "App.exe", r"C:\Apps\App.exe", 1_000)),
            ],
            foreground_pid: Some(10),
            ..Default::default()
        };
        let apps = running_apps(
            &snapshot,
            &Registry::build(&Config::default()),
            std::process::id(),
            60,
        );
        assert!(apps[0].foreground);
        assert_eq!(apps[0].session_start_ms, Some(1_000));
    }

    #[test]
    fn bound_is_enforced_and_order_is_deterministic() {
        let mut processes = Vec::new();
        for index in 0..80u32 {
            processes.push(windowed(process(
                index + 10,
                0,
                &format!("App{index:02}.exe"),
                &format!(r"C:\Apps\App{index}.exe"),
                1_000,
            )));
        }
        let snapshot = DiscoverySnapshot {
            processes,
            ..Default::default()
        };
        let registry = Registry::build(&Config::default());
        let first = running_apps(&snapshot, &registry, std::process::id(), 25);
        let second = running_apps(&snapshot, &registry, std::process::id(), 25);
        assert_eq!(first.len(), 25);
        assert_eq!(first, second);
    }

    #[test]
    fn package_identity_is_preferred_and_reported() {
        let mut app = windowed(process(
            10,
            1,
            "ChatGPT.exe",
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1.0.0_x64__abc123\app\ChatGPT.exe",
            1_000,
        ));
        app.company = "OpenAI".into();
        app.product_name = "Codex".into();
        app.package_family = Some("openai.codex_abc123".into());
        app.verified_package_process = true;
        let snapshot = DiscoverySnapshot {
            processes: vec![app],
            ..Default::default()
        };
        let apps = running_apps(
            &snapshot,
            &Registry::build(&Config::default()),
            std::process::id(),
            60,
        );
        assert_eq!(apps[0].key, "pkg:openai.codex_abc123");
        assert_eq!(apps[0].identity, IdentityConfidence::VerifiedPackage);
        assert_eq!(apps[0].display_name, "Codex");
    }

    #[test]
    fn packaged_whatsapp_uses_a_friendly_name_without_changing_the_pkg_key() {
        let mut entry = windowed(process(
            10,
            1,
            "WhatsApp.Root.exe",
            r"C:\Program Files\WindowsApps\5319275a.whatsappdesktop_1.0.0.0_x64__abc\WhatsApp.Root.exe",
            1_000,
        ));
        entry.product_name = "WhatsApp.Root".into();
        entry.company = "WhatsApp LLC".into();
        entry.package_family = Some("5319275a.whatsappdesktop_abc".into());
        let snapshot = DiscoverySnapshot {
            processes: vec![entry],
            ..Default::default()
        };
        let apps = running_apps(
            &snapshot,
            &Registry::build(&Config::default()),
            std::process::id(),
            60,
        );
        assert_eq!(apps[0].display_name, "WhatsApp");
        assert_eq!(apps[0].key, "pkg:5319275a.whatsappdesktop_abc");
    }

    #[test]
    fn zen_running_name_uses_the_confident_alias() {
        let mut entry = windowed(process(
            10,
            1,
            "zen.exe",
            r"C:\Users\user\AppData\Local\Zen\zen.exe",
            1_000,
        ));
        entry.product_name = "Zen".into();
        entry.company = "Mozilla Corporation".into();
        let snapshot = DiscoverySnapshot {
            processes: vec![entry],
            ..Default::default()
        };
        let apps = running_apps(
            &snapshot,
            &Registry::build(&Config::default()),
            std::process::id(),
            60,
        );
        assert_eq!(apps[0].display_name, "Zen Browser");
        assert_eq!(apps[0].key, "exe:zen.exe#mozilla-corporation");
    }

    #[test]
    fn configured_universal_app_is_marked_configured() {
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "exe:studio.exe".into(),
            display_name: "Acme Studio".into(),
            exe_names: vec!["Studio.exe".into()],
            install_dir_hint: Some(r"C:\Apps".into()),
            enabled: true,
            ..Default::default()
        });
        let snapshot = DiscoverySnapshot {
            processes: vec![windowed(process(
                10,
                1,
                "Studio.exe",
                r"C:\Apps\Studio.exe",
                1_000,
            ))],
            ..Default::default()
        };
        let apps = running_apps(&snapshot, &Registry::build(&config), std::process::id(), 60);
        assert!(apps[0].configured);
        assert_eq!(apps[0].display_name, "Acme Studio");
        assert_eq!(apps[0].category, Category::Other);
    }

    #[test]
    fn builtin_running_app_is_configured_not_offered_for_approval() {
        let snapshot = DiscoverySnapshot {
            processes: vec![windowed(process(
                10,
                1,
                "Code.exe",
                r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code\Code.exe",
                1_000,
            ))],
            ..Default::default()
        };
        let apps = running_apps(
            &snapshot,
            &Registry::build(&Config::default()),
            std::process::id(),
            60,
        );
        assert_eq!(apps.len(), 1);
        assert!(apps[0].configured);
        assert!(apps[0].enabled);
        assert_eq!(apps[0].profile_id.as_deref(), Some("vscode"));
        assert_eq!(apps[0].source, AppSource::Builtin);
        assert_eq!(apps[0].display_name, "Visual Studio Code");
    }

    #[test]
    fn catalog_merge_prefers_package_then_shortcut() {
        let base = CatalogEntry {
            key: "exe:studio.exe".into(),
            display_name: "Studio".into(),
            exe_name: "Studio.exe".into(),
            company: String::new(),
            product_name: String::new(),
            package_family: None,
            source: CatalogSource::Registry,
            exe_path: r"C:\Registry\Studio.exe".into(),
        };
        let shortcut = CatalogEntry {
            display_name: "Acme Studio".into(),
            source: CatalogSource::StartMenu,
            exe_path: r"C:\Apps\Studio.exe".into(),
            ..base.clone()
        };
        let catalog = dedupe_catalog(vec![base, shortcut], false, 0, 0, 1, 100);
        assert_eq!(catalog.entries.len(), 1);
        assert_eq!(catalog.entries[0].display_name, "Acme Studio");
        assert_eq!(catalog.entries[0].source, CatalogSource::StartMenu);
    }

    #[test]
    fn smart_mode_marks_eligible_running_apps_enabled_and_blocked_ones_not() {
        let snapshot = DiscoverySnapshot {
            processes: vec![
                windowed(process(10, 1, "notepad.exe", r"C:\Windows\notepad.exe", 1_000)),
                windowed(process(11, 1, "chrome.exe", r"C:\Chrome\chrome.exe", 1_100)),
                windowed(process(12, 1, "Bitwarden.exe", r"C:\Bitwarden\Bitwarden.exe", 1_200)),
            ],
            ..Default::default()
        };
        let enabled_of = |config: &Config, exe: &str| {
            let apps = running_apps(&snapshot, &Registry::build(config), std::process::id(), 60);
            apps.iter()
                .find(|app| app.exe_name.eq_ignore_ascii_case(exe))
                .unwrap_or_else(|| panic!("missing {exe} in {apps:?}"))
                .enabled
        };

        // Manual (default): observed apps never auto-show.
        let manual = Config::default();
        assert!(!enabled_of(&manual, "notepad.exe"));

        let mut smart = Config::default();
        smart.auto_show_mode = crate::config::AutoShowMode::Smart;
        assert!(
            enabled_of(&smart, "notepad.exe"),
            "regular open app auto-shows in Smart mode"
        );
        assert!(
            !enabled_of(&smart, "chrome.exe"),
            "browser stays hidden by default"
        );
        assert!(
            !enabled_of(&smart, "Bitwarden.exe"),
            "password manager stays hidden"
        );

        smart.smart_auto_include_browsers = true;
        assert!(enabled_of(&smart, "chrome.exe"));

        // Explicit mute by canonical key survives alongside an explicit
        // allow for a normally blocked app. Chrome is now a built-in
        // profile, so its explicit allow is keyed by profile id.
        smart.smart_auto_include_browsers = false;
        smart
            .set_auto_show_override(
                "exe:notepad.exe",
                Some(crate::config::AutoShowVisibility::Mute),
            )
            .unwrap();
        smart
            .set_auto_show_override(
                "chrome",
                Some(crate::config::AutoShowVisibility::Allow),
            )
            .unwrap();
        assert!(!enabled_of(&smart, "notepad.exe"));
        assert!(enabled_of(&smart, "chrome.exe"));
    }
}
