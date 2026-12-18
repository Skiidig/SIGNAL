//! Smart Auto eligibility: the built-in blocklist and effective-visibility
//! resolution shared by the registry, running-app derivation, and (mirrored
//! in TypeScript for display labels) the frontend.
//!
//! This module is the canonical source of truth for what Smart Auto hides by
//! default. The frontend mirror lives in `src/v2/autoShow.ts`; publication
//! always re-checks these rules on the Rust side, so mirror drift can only
//! affect labels, never what is published.
//!
//! Manual mode never consults this module: visibility is exactly the stored
//! `enabled` state. In Smart mode an explicit per-app override
//! ([`AutoShowVisibility`](crate::config::AutoShowVisibility)) always wins,
//! then an explicitly stored enabled state, then this gate.

use crate::config::{AutoShowMode, AutoShowVisibility};
use crate::identity::SYSTEM_PROCESS_NAMES;
use crate::model::Category;

/// Executables treated as web browsers by Smart Auto. Browsers are excluded
/// by default (`smartAutoIncludeBrowsers: false`) but an explicit per-app
/// allow always wins. `comet.exe` is the built-in Comet browser profile.
pub const BROWSER_EXECUTABLES: &[&str] = &[
    "zen.exe",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "arc.exe",
    "vivaldi.exe",
    "opera.exe",
    "comet.exe",
];

/// Operating-system shell helpers and applications that are never useful as
/// Discord activity. Mirrors the frontend `systemApps` list plus the core
/// system-process list, Discord itself, AMWin-RichPresence, and SIGNAL.
const SYSTEM_EXECUTABLES: &[&str] = &[
    "taskmgr.exe",
    "amwin-richpresence.exe",
    "discord.exe",
    "discordptb.exe",
    "discordcanary.exe",
    "explorer.exe",
    "systemsettings.exe",
    "searchhost.exe",
    "searchapp.exe",
    "searchui.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "applicationframehost.exe",
    "textinputhost.exe",
    "runtimebroker.exe",
    "dwm.exe",
    "winlogon.exe",
    "csrss.exe",
    "smss.exe",
    "services.exe",
    "lsass.exe",
    "wininit.exe",
    "svchost.exe",
    "fontdrvhost.exe",
    "ctfmon.exe",
    "taskhostw.exe",
    "sihost.exe",
    "dllhost.exe",
    "spoolsv.exe",
    "lockapp.exe",
    "consent.exe",
    "userinit.exe",
    "smartscreen.exe",
    "securityhealthsystray.exe",
    "securityhealthservice.exe",
    "searchindexer.exe",
    "audiodg.exe",
    "widgets.exe",
    "widgetservice.exe",
    "gamebar.exe",
    "gamebarftserver.exe",
    "yourphone.exe",
    "phoneexperiencehost.exe",
    "system.exe",
    "registry",
    "backgroundtaskhost.exe",
    "wudfhost.exe",
    "sppsvc.exe",
    "msmpeng.exe",
    "openwith.exe",
    "shellhost.exe",
    "pickerhost.exe",
    "signal.exe",
    "signal v2 preview.exe",
];

const SYSTEM_DISPLAY_NAMES: &[&str] = &[
    "task manager",
    "amwin-richpresence",
    "amwin richpresence",
    "discord",
    "discord ptb",
    "discord canary",
    "program manager",
    "windows explorer",
    "file explorer",
    "explorer",
    "search",
    "search host",
    "search app",
    "shell experience host",
    "start menu experience host",
    "start",
    "application frame host",
    "text input host",
    "runtime broker",
    "windows input experience",
    "windows widgets",
    "widgets",
    "lock app",
    "windows security notification icon",
    "windows security health service",
    "security health systray",
    "microsoft text input application",
    "system",
    "system idle process",
    "registry",
    "service host",
    "client server runtime process",
];

const SYSTEM_PACKAGE_PREFIXES: &[&str] = &[
    "microsoft.windows.shellexperiencehost_",
    "microsoft.windows.startmenuexperiencehost_",
    "microsoft.windows.search_",
    "microsoft.windows.lockapp_",
    "microsoft.windows.systemsettings_",
    "windows.immersivecontrolpanel_",
    "microsoftwindows.client.cbs_",
    "microsoftwindows.client.webexperience_",
];

/// Password managers and VPN/authentication helpers. Shown on Discord only
/// when the user explicitly allows that specific app.
const SENSITIVE_EXECUTABLES: &[&str] = &[
    "bitwarden.exe",
    "1password.exe",
    "keepassxc.exe",
    "keepass.exe",
    "keepass2.exe",
    "protonpass.exe",
    "wireguard.exe",
    "openvpn.exe",
    "openvpn-gui.exe",
    "openvpnconnect.exe",
    "nordvpn.exe",
    "expressvpn.exe",
    "surfshark.exe",
    "protonvpn.exe",
    "mullvadvpn.exe",
    "ivpn.exe",
    "authy.exe",
];

const SENSITIVE_KEYWORDS: &[&str] = &[
    "bitwarden",
    "1password",
    "keepass",
    "protonpass",
    "proton pass",
    "nordvpn",
    "expressvpn",
    "surfshark",
    "protonvpn",
    "proton vpn",
    "wireguard",
    "openvpn",
    "mullvad",
    "tunnelbear",
    "authy",
];

/// Why Smart Auto hides an application by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmartBlock {
    System,
    Sensitive,
    Browser,
}

fn base_exe_name(value: &str) -> String {
    let normalized = value.trim().to_ascii_lowercase();
    normalized
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(normalized.as_str())
        .to_string()
}

fn exe_stem(value: &str) -> String {
    let base = base_exe_name(value);
    base.strip_suffix(".exe")
        .unwrap_or(base.as_str())
        .to_string()
}

fn contains_keyword(haystack: &str, keyword: &str) -> bool {
    if haystack.contains(keyword) {
        return true;
    }
    let squashed_haystack: String = haystack.chars().filter(|c| *c != ' ').collect();
    let squashed_keyword: String = keyword.chars().filter(|c| *c != ' ').collect();
    !squashed_keyword.is_empty() && squashed_haystack.contains(&squashed_keyword)
}

fn is_system_exe(exe_name: &str) -> bool {
    let base = base_exe_name(exe_name);
    if base.is_empty() {
        return false;
    }
    if SYSTEM_PROCESS_NAMES.contains(&base.as_str())
        || SYSTEM_EXECUTABLES.contains(&base.as_str())
    {
        return true;
    }
    // Installers and auto-updaters are transient helpers, never activities.
    let stem = exe_stem(&base);
    stem.contains("setup")
        || stem.contains("install")
        || stem.contains("updater")
        || stem.ends_with("update")
        || stem == "uninstall"
        || stem == "unins000"
}

fn is_system_display(display_name: &str) -> bool {
    let name = display_name
        .trim()
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    !name.is_empty() && SYSTEM_DISPLAY_NAMES.contains(&name.as_str())
}

fn is_system_package(package_family: Option<&str>) -> bool {
    let family = package_family.unwrap_or("").trim().to_ascii_lowercase();
    !family.is_empty()
        && SYSTEM_PACKAGE_PREFIXES
            .iter()
            .any(|prefix| family.starts_with(prefix))
}

fn is_sensitive_exe(exe_name: &str) -> bool {
    let base = base_exe_name(exe_name);
    if base.is_empty() {
        return false;
    }
    if SENSITIVE_EXECUTABLES.contains(&base.as_str()) {
        return true;
    }
    let stem = exe_stem(&base);
    SENSITIVE_KEYWORDS
        .iter()
        .any(|keyword| contains_keyword(&stem, keyword))
}

fn is_sensitive_display(display_name: &str) -> bool {
    let name = display_name.trim().to_ascii_lowercase();
    !name.is_empty()
        && SENSITIVE_KEYWORDS
            .iter()
            .any(|keyword| contains_keyword(&name, keyword))
}

/// Whether an executable name is one of the known web browsers.
pub fn is_browser_exe(exe_name: &str) -> bool {
    let base = base_exe_name(exe_name);
    BROWSER_EXECUTABLES.contains(&base.as_str())
}

/// The default Smart Auto block reason for an application identity, if any.
/// Browsers are reported regardless of `smartAutoIncludeBrowsers`; callers
/// decide whether that reason hides the app (see [`smart_gate_allows`]).
pub fn smart_block_reason(
    exe_names: &[String],
    display_name: &str,
    category: Category,
    package_family: Option<&str>,
) -> Option<SmartBlock> {
    if is_system_package(package_family) || is_system_display(display_name) {
        return Some(SmartBlock::System);
    }
    if exe_names.iter().any(|exe| is_system_exe(exe)) {
        return Some(SmartBlock::System);
    }
    if is_sensitive_display(display_name)
        || exe_names.iter().any(|exe| is_sensitive_exe(exe))
    {
        return Some(SmartBlock::Sensitive);
    }
    if category == Category::Browser || exe_names.iter().any(|exe| is_browser_exe(exe)) {
        return Some(SmartBlock::Browser);
    }
    None
}

/// Whether the Smart Auto default gate lets this application show.
/// System and sensitive applications never pass the gate; browsers pass
/// only when `include_browsers` is on. Explicit per-app allows are applied
/// by the `resolve_*` functions, not here.
pub fn smart_gate_allows(
    include_browsers: bool,
    exe_names: &[String],
    display_name: &str,
    category: Category,
    package_family: Option<&str>,
) -> bool {
    match smart_block_reason(exe_names, display_name, category, package_family) {
        None => true,
        Some(SmartBlock::Browser) => include_browsers,
        Some(SmartBlock::System | SmartBlock::Sensitive) => false,
    }
}

/// Effective enabled state for a built-in profile. Manual mode is the
/// stored state (`None` means enabled, matching v2.3.0). In Smart mode an
/// explicit override wins, then the stored state when set, then the gate.
pub fn resolve_builtin_enabled(
    mode: AutoShowMode,
    visibility_override: Option<AutoShowVisibility>,
    stored_enabled: Option<bool>,
    gate_allows: bool,
) -> bool {
    match mode {
        AutoShowMode::Manual => stored_enabled.unwrap_or(true),
        AutoShowMode::Smart => match visibility_override {
            Some(AutoShowVisibility::Allow) => true,
            Some(AutoShowVisibility::Mute) => false,
            None => stored_enabled.unwrap_or(gate_allows),
        },
    }
}

/// Effective enabled state for a custom or user-added (universal) rule,
/// whose stored state is a plain boolean. Manual mode is the stored state.
/// In Smart mode an explicit override wins, then a stored enabled state,
/// then the gate (an untouched `enabled: false` rule therefore follows the
/// gate instead of staying hidden forever).
pub fn resolve_rule_enabled(
    mode: AutoShowMode,
    visibility_override: Option<AutoShowVisibility>,
    stored_enabled: bool,
    gate_allows: bool,
) -> bool {
    match mode {
        AutoShowMode::Manual => stored_enabled,
        AutoShowMode::Smart => match visibility_override {
            Some(AutoShowVisibility::Allow) => true,
            Some(AutoShowVisibility::Mute) => false,
            None => stored_enabled || gate_allows,
        },
    }
}

/// Effective shown state for an observed running application with no rule.
/// Manual mode never auto-shows. In Smart mode an explicit override keyed
/// by the canonical app key wins; otherwise the app shows while it has an
/// open window and passes the gate.
#[allow(clippy::too_many_arguments)]
pub fn resolve_running_enabled(
    mode: AutoShowMode,
    include_browsers: bool,
    visibility_override: Option<AutoShowVisibility>,
    exe_name: &str,
    display_name: &str,
    category: Category,
    package_family: Option<&str>,
    window_count: u32,
) -> bool {
    match mode {
        AutoShowMode::Manual => false,
        AutoShowMode::Smart => match visibility_override {
            Some(AutoShowVisibility::Allow) => window_count > 0,
            Some(AutoShowVisibility::Mute) => false,
            None => {
                window_count > 0
                    && smart_gate_allows(
                        include_browsers,
                        &[exe_name.to_string()],
                        display_name,
                        category,
                        package_family,
                    )
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exes(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn system_noise_is_blocked_by_exe_display_and_package() {
        for exe in [
            "explorer.exe",
            "Discord.exe",
            "AMWin-RichPresence.exe",
            "signal.exe",
            "Taskmgr.exe",
            "setup.exe",
            "GoogleUpdate.exe",
            "acme-installer.exe",
        ] {
            assert_eq!(
                smart_block_reason(&exes(&[exe]), "Something", Category::Other, None),
                Some(SmartBlock::System),
                "{exe}"
            );
        }
        assert_eq!(
            smart_block_reason(&exes(&["other.exe"]), "Task Manager", Category::Other, None),
            Some(SmartBlock::System)
        );
        assert_eq!(
            smart_block_reason(
                &exes(&["other.exe"]),
                "Windows Shell",
                Category::Other,
                Some("microsoft.windows.shellexperiencehost_abc123")
            ),
            Some(SmartBlock::System)
        );
        assert!(!smart_gate_allows(
            true,
            &exes(&["explorer.exe"]),
            "Explorer",
            Category::Other,
            None
        ));
    }

    #[test]
    fn sensitive_apps_are_blocked_by_default() {
        for (exe, name) in [
            ("Bitwarden.exe", "Bitwarden"),
            ("1Password.exe", "1Password"),
            ("KeePassXC.exe", "KeePassXC"),
            ("KeePass.exe", "KeePass"),
            ("ProtonPass.exe", "Proton Pass"),
            ("NordVPN.exe", "NordVPN"),
            ("wireguard.exe", "WireGuard"),
        ] {
            assert_eq!(
                smart_block_reason(&exes(&[exe]), name, Category::Other, None),
                Some(SmartBlock::Sensitive),
                "{exe}"
            );
            assert!(
                !smart_gate_allows(false, &exes(&[exe]), name, Category::Other, None),
                "{exe} must stay hidden in Smart Auto"
            );
            assert!(
                !smart_gate_allows(true, &exes(&[exe]), name, Category::Other, None),
                "including browsers must not unhide sensitive apps ({exe})"
            );
        }
    }

    #[test]
    fn browsers_are_blocked_unless_included() {
        for exe in [
            "zen.exe",
            "chrome.exe",
            "msedge.exe",
            "firefox.exe",
            "brave.exe",
            "arc.exe",
            "vivaldi.exe",
            "opera.exe",
            "comet.exe",
        ] {
            assert_eq!(
                smart_block_reason(&exes(&[exe]), "Browser", Category::Other, None),
                Some(SmartBlock::Browser),
                "{exe}"
            );
            assert!(
                !smart_gate_allows(false, &exes(&[exe]), "Browser", Category::Other, None),
                "{exe} hidden by default"
            );
            assert!(
                smart_gate_allows(true, &exes(&[exe]), "Browser", Category::Other, None),
                "{exe} shown when browsers are included"
            );
        }
        // The built-in Comet profile is a browser by category too.
        assert_eq!(
            smart_block_reason(&exes(&["comet.exe"]), "Comet", Category::Browser, None),
            Some(SmartBlock::Browser)
        );
    }

    #[test]
    fn regular_apps_pass_the_gate() {
        for (exe, name, category) in [
            ("notepad.exe", "Notepad", Category::Other),
            ("Code.exe", "Visual Studio Code", Category::Development),
            ("blender.exe", "Blender", Category::Creative),
            ("OpenCode.exe", "OpenCode", Category::Agent),
        ] {
            assert_eq!(
                smart_block_reason(&exes(&[exe]), name, category, None),
                None,
                "{exe}"
            );
            assert!(smart_gate_allows(false, &exes(&[exe]), name, category, None));
        }
    }

    #[test]
    fn manual_resolution_ignores_gate_and_overrides() {
        // Built-ins: untouched (None) means enabled in v2.3.0 semantics.
        assert!(resolve_builtin_enabled(
            AutoShowMode::Manual,
            None,
            None,
            false
        ));
        assert!(!resolve_builtin_enabled(
            AutoShowMode::Manual,
            Some(AutoShowVisibility::Allow),
            Some(false),
            true
        ));
        // Rules: stored state only.
        assert!(!resolve_rule_enabled(
            AutoShowMode::Manual,
            None,
            false,
            true
        ));
        assert!(resolve_rule_enabled(
            AutoShowMode::Manual,
            Some(AutoShowVisibility::Mute),
            true,
            false
        ));
        // Running apps never auto-show in manual mode.
        assert!(!resolve_running_enabled(
            AutoShowMode::Manual,
            true,
            Some(AutoShowVisibility::Allow),
            "notepad.exe",
            "Notepad",
            Category::Other,
            None,
            1
        ));
    }

    #[test]
    fn smart_resolution_prefers_override_then_stored_then_gate() {
        // Built-in untouched follows the gate (Comet blocked, agent shown).
        assert!(!resolve_builtin_enabled(
            AutoShowMode::Smart,
            None,
            None,
            false
        ));
        assert!(resolve_builtin_enabled(
            AutoShowMode::Smart,
            None,
            None,
            true
        ));
        // Explicit stored state and overrides both beat the gate.
        assert!(resolve_builtin_enabled(
            AutoShowMode::Smart,
            None,
            Some(true),
            false
        ));
        assert!(resolve_builtin_enabled(
            AutoShowMode::Smart,
            Some(AutoShowVisibility::Allow),
            Some(false),
            false
        ));
        assert!(!resolve_builtin_enabled(
            AutoShowMode::Smart,
            Some(AutoShowVisibility::Mute),
            Some(true),
            true
        ));
        // Rules: untouched disabled follows the gate; stored enabled and
        // overrides beat it.
        assert!(resolve_rule_enabled(AutoShowMode::Smart, None, false, true));
        assert!(!resolve_rule_enabled(AutoShowMode::Smart, None, false, false));
        assert!(resolve_rule_enabled(AutoShowMode::Smart, None, true, false));
        assert!(!resolve_rule_enabled(
            AutoShowMode::Smart,
            Some(AutoShowVisibility::Mute),
            true,
            true
        ));
    }

    #[test]
    fn smart_running_resolution_requires_a_window_and_respects_the_gate() {
        let shown = |mode, include, over, exe: &str, name: &str, windows| {
            resolve_running_enabled(
                mode,
                include,
                over,
                exe,
                name,
                Category::Other,
                None,
                windows,
            )
        };
        assert!(shown(
            AutoShowMode::Smart,
            false,
            None,
            "notepad.exe",
            "Notepad",
            1
        ));
        assert!(!shown(
            AutoShowMode::Smart,
            false,
            None,
            "notepad.exe",
            "Notepad",
            0
        ));
        assert!(!shown(
            AutoShowMode::Smart,
            false,
            None,
            "Bitwarden.exe",
            "Bitwarden",
            1
        ));
        assert!(!shown(
            AutoShowMode::Smart,
            false,
            None,
            "chrome.exe",
            "Chrome",
            1
        ));
        assert!(shown(
            AutoShowMode::Smart,
            true,
            None,
            "chrome.exe",
            "Chrome",
            1
        ));
        // Explicit overrides beat the gate in both directions.
        assert!(!shown(
            AutoShowMode::Smart,
            false,
            Some(AutoShowVisibility::Mute),
            "notepad.exe",
            "Notepad",
            1
        ));
        assert!(shown(
            AutoShowMode::Smart,
            false,
            Some(AutoShowVisibility::Allow),
            "Bitwarden.exe",
            "Bitwarden",
            1
        ));
    }
}
