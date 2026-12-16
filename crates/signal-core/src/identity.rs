//! Canonical application identity.
//!
//! Identity is the foundation of universal support: the same rules must produce
//! the same key for a running process, an installed catalog entry, a saved rule
//! and a UI selection. The key is local-only and never published.
//!
//! Precedence, strongest first:
//! 1. Verified package family (`WindowsApps\<Family>_<version>_<arch>__<publisher>`).
//! 2. Executable name plus publisher/company from version metadata.
//! 3. Executable name alone.
//!
//! A key built from a bare executable name is deliberately weaker: two unrelated
//! products may share `app.exe`. The UI marks those as needing review rather than
//! silently merging them.

use serde::{Deserialize, Serialize};

/// Upper bound for any stored key. Long package families are truncated with a
/// stable hash suffix instead of being rejected, so an approval never becomes
/// ambiguous after an upgrade.
pub const MAX_APP_KEY_CHARS: usize = 160;
pub const MAX_DISPLAY_NAME_CHARS: usize = 64;
pub const MAX_COMPANY_CHARS: usize = 96;

/// How much independent evidence supports the identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IdentityConfidence {
    /// A package family was verified from the image path or the AUMID API.
    VerifiedPackage,
    /// Executable plus product/company version metadata.
    VerifiedMetadata,
    /// Executable name only. May be ambiguous.
    BasenameOnly,
    /// No usable identity was available (access denied, empty name).
    Unresolved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppSource {
    Builtin,
    Universal,
    Custom,
}

/// Processes that are part of the Windows shell, security stack or SIGNAL
/// itself. They are never offered as user-facing applications even when they own
/// a window (the desktop and taskbar own windows).
pub const SYSTEM_PROCESS_NAMES: &[&str] = &[
    "system",
    "idle",
    "registry",
    "memcompression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "svchost.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "spoolsv.exe",
    "explorer.exe",
    "sihost.exe",
    "taskhostw.exe",
    "ctfmon.exe",
    "conhost.exe",
    "runtimebroker.exe",
    "searchhost.exe",
    "searchapp.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "applicationframehost.exe",
    "lockapp.exe",
    "widgets.exe",
    "widgetservice.exe",
    "backgroundtaskhost.exe",
    "dllhost.exe",
    "msmpeng.exe",
    "securityhealthservice.exe",
    "securityhealthsystray.exe",
    "wudfhost.exe",
    "audiodg.exe",
    "openwith.exe",
    "splwow64.exe",
    "tabtip.exe",
    "useroauth2.exe",
    "phoneexperiencehost.exe",
    "gamebar.exe",
    "gamebarftserver.exe",
    "xboxgamebarwidgetbootstrap.exe",
    "signal.exe",
    "signal v2 preview.exe",
    // Chromium/Electron helper processes are grouped under their owner; they are
    // never their own user-facing app.
    "msedgewebview2.exe",
    "crashpad_handler.exe",
    "chrome_crashpad_handler.exe",
    "elevation_service.exe",
    "notification_helper.exe",
];

/// Short, unambiguous executable names that are always helpers. A window owned
/// by one of these is attributed to its ancestor application.
pub const HELPER_PROCESS_NAMES: &[&str] = &[
    "msedgewebview2.exe",
    "crashpad_handler.exe",
    "chrome_crashpad_handler.exe",
    "elevation_service.exe",
    "notification_helper.exe",
    "renderer.exe",
    "gpu-process.exe",
    "utility.exe",
    "opencode-pty.exe",
];

pub fn normalize_exe_name(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

pub fn is_system_process(exe_name: &str) -> bool {
    let name = normalize_exe_name(exe_name);
    SYSTEM_PROCESS_NAMES.contains(&name.as_str())
}

pub fn is_helper_process(exe_name: &str) -> bool {
    let name = normalize_exe_name(exe_name);
    HELPER_PROCESS_NAMES.contains(&name.as_str())
}

/// Extract a package family from a full-trust MSIX image path.
///
/// `C:\Program Files\WindowsApps\OpenAI.Codex_26.1.0.0_x64__2p2nqsd0c76g0\app\x.exe`
/// yields `openai.codex_2p2nqsd0c76g0`. A path without a version/architecture
/// segment is not trusted.
pub fn package_family_from_path(path: &str) -> Option<String> {
    let lower = path.to_ascii_lowercase();
    let marker = "\\windowsapps\\";
    let start = lower.find(marker)? + marker.len();
    let rest = &lower[start..];
    let folder = rest.split(['\\', '/']).next()?;
    let mut parts = folder.split('_');
    let name = parts.next()?.trim();
    let version = parts.next()?.trim();
    let _arch = parts.next()?.trim();
    let _resource = parts.next()?; // empty segment before publisher hash
    let publisher = parts.next()?.trim();
    if name.is_empty() || publisher.is_empty() {
        return None;
    }
    // A version segment contains at least one dot and only digits/dots.
    if !version.contains('.') || !version.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    if !publisher.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(format!("{name}_{publisher}"))
}

/// Reject generated package identities that do not name a real product.
pub fn is_generated_package_family(family: &str) -> bool {
    let lower = family.to_ascii_lowercase();
    lower.starts_with("microsoft.autogenerated")
        || lower.starts_with("microsoft.windows.")
        || lower.starts_with("windows.")
}

/// Normalize a publisher/company string for key construction. Returns an empty
/// string when nothing meaningful remains.
pub fn company_slug(company: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for ch in company.chars().flat_map(|c| c.to_lowercase()) {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash && out.len() < 32 {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 32 {
            break;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Build the canonical local key. Never include a full path: keys are stored in
/// configuration and may appear in local logs, so they must not disclose an
/// installation directory.
pub fn canonical_key(exe_name: &str, company: &str, package_family: Option<&str>) -> String {
    let exe = normalize_exe_name(exe_name);
    if exe.is_empty() {
        return String::new();
    }
    if let Some(family) = package_family.map(str::trim).filter(|f| !f.is_empty()) {
        if !is_generated_package_family(family) {
            let mut key = format!("pkg:{}", family.to_ascii_lowercase());
            truncate_key(&mut key);
            return key;
        }
    }
    let mut key = format!("exe:{exe}");
    let slug = company_slug(company);
    if !slug.is_empty() {
        key.push('#');
        key.push_str(&slug);
    }
    truncate_key(&mut key);
    key
}

fn truncate_key(key: &mut String) {
    if key.chars().count() <= MAX_APP_KEY_CHARS {
        return;
    }
    let hash = fnv1a64(key.as_bytes());
    let keep: String = key.chars().take(MAX_APP_KEY_CHARS - 17).collect();
    *key = format!("{keep}~{hash:016x}");
}

/// Stable profile id derived from a canonical key. Profile ids cross the
/// frontend boundary and are used for pinning, so they must satisfy the profile
/// id grammar and stay stable across versions.
pub fn profile_id_for_key(key: &str) -> String {
    format!("u-{:016x}", fnv1a64(key.as_bytes()))
}

pub fn is_valid_app_key(key: &str) -> bool {
    if key.is_empty() || key.chars().count() > MAX_APP_KEY_CHARS {
        return false;
    }
    if key.chars().any(|c| c.is_control()) {
        return false;
    }
    key.starts_with("pkg:") || key.starts_with("exe:")
}

/// The automatic filter accepts only an exact, normalized package identity.
/// Legacy executable keys and generated package families are observation data.
pub fn is_automatic_package_key(key: &str) -> bool {
    let Some(family) = key.strip_prefix("pkg:") else {
        return false;
    };
    let Some((name, publisher)) = family.split_once('_') else {
        return false;
    };
    let lower_alphanumeric = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    key.len() <= MAX_APP_KEY_CHARS
        && !is_generated_package_family(family)
        && !name.is_empty()
        && !publisher.is_empty()
        && name
            .bytes()
            .all(|c| lower_alphanumeric(c) || matches!(c, b'-' | b'.'))
        && publisher.bytes().all(lower_alphanumeric)
}

/// Deterministic FNV-1a 64-bit hash. Used only for local stable ids, never for
/// security decisions.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Human-readable fallback when no curated name exists. Product and file
/// description metadata are preferred; a basename is only title-cased when
/// nothing better is available.
/// Strong-identity cosmetic aliases for applications whose PE metadata exposes
/// an internal assembly name. This never changes the canonical key.
pub fn curated_display_name(
    exe_name: &str,
    product_name: &str,
    company: &str,
    package_family: Option<&str>,
) -> Option<&'static str> {
    let exe = normalize_exe_name(exe_name);
    let product = product_name.trim().to_ascii_lowercase();
    let company = company.trim().to_ascii_lowercase();
    let family = package_family.unwrap_or("").to_ascii_lowercase();

    let whatsapp = family.starts_with("5319275a.whatsappdesktop")
        || (exe.contains("whatsapp")
            && (product.contains("whatsapp")
                || company.contains("whatsapp")
                || company.contains("meta")
                || family.contains("whatsapp")));
    if whatsapp {
        return Some("WhatsApp");
    }

    let zen = exe == "zen.exe"
        && (company.contains("mozilla")
            || company.contains("zen")
            || family.contains("zenbrowser")
            || product.contains("zen browser"));
    if zen {
        return Some("Zen Browser");
    }

    None
}

pub fn friendly_name(exe_name: &str, product_name: &str, file_description: &str) -> String {
    for candidate in [product_name, file_description] {
        if let Some(clean) = clean_display_name(candidate) {
            return clean;
        }
    }
    let stem = exe_name
        .trim()
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE");
    let mut name = String::new();
    let mut capitalize = true;
    for ch in stem.chars().take(MAX_DISPLAY_NAME_CHARS) {
        if ch == '_' || ch == '-' || ch == '.' {
            if !name.ends_with(' ') {
                name.push(' ');
            }
            capitalize = true;
        } else if capitalize {
            name.extend(ch.to_uppercase());
            capitalize = false;
        } else {
            name.push(ch);
        }
    }
    let name = name.trim().to_string();
    if name.is_empty() {
        "Unknown application".to_string()
    } else {
        name
    }
}

pub fn clean_display_name(value: &str) -> Option<String> {
    let mut out = String::new();
    let mut last_space = false;
    for ch in value.chars() {
        if ch.is_control() {
            continue;
        }
        // Drop trademark decorations without touching letters.
        if matches!(ch, '®' | '™' | '©') {
            continue;
        }
        if ch.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        last_space = false;
        out.push(ch);
        if out.chars().count() >= MAX_DISPLAY_NAME_CHARS {
            break;
        }
    }
    let out = out.trim().to_string();
    if out.is_empty() || is_generic_product_name(&out) {
        return None;
    }
    Some(out)
}

fn is_generic_product_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.is_empty()
        || lower == "microsoft windows operating system"
        || lower == "windows operating system"
        || lower == "microsoft corporation"
        || lower == "application"
        || lower == "setup"
        || lower == "installer"
        || lower == "update"
        || lower == "uninstall"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_family_is_extracted_from_a_verified_path() {
        let path = r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1123.13983.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe";
        assert_eq!(
            package_family_from_path(path).as_deref(),
            Some("openai.codex_2p2nqsd0c76g0")
        );
    }

    #[test]
    fn lookalike_paths_are_rejected() {
        assert!(package_family_from_path(r"C:\WindowsApps\Fake\app.exe").is_none());
        assert!(
            package_family_from_path(r"C:\Program Files\WindowsApps\NotAPackage\app.exe").is_none()
        );
        assert!(package_family_from_path("").is_none());
    }

    #[test]
    fn package_key_wins_over_executable_name() {
        let key = canonical_key("ChatGPT.exe", "OpenAI", Some("OpenAI.Codex_2p2nqsd0c76g0"));
        assert_eq!(key, "pkg:openai.codex_2p2nqsd0c76g0");
    }

    #[test]
    fn generated_packages_are_not_trusted() {
        let key = canonical_key(
            "ApplicationFrameHost.exe",
            "",
            Some("Microsoft.AutoGenerated.abc123"),
        );
        assert_eq!(key, "exe:applicationframehost.exe");
    }

    #[test]
    fn company_disambiguates_shared_executable_names() {
        let a = canonical_key("app.exe", "Acme Ltd", None);
        let b = canonical_key("app.exe", "Beta Corp", None);
        let bare = canonical_key("app.exe", "", None);
        assert_ne!(a, b);
        assert_ne!(a, bare);
        assert_eq!(a, "exe:app.exe#acme-ltd");
    }

    #[test]
    fn key_has_no_paths_and_is_bounded() {
        let long_exe = format!("{}.exe", "a".repeat(300));
        let key = canonical_key(&long_exe, "Example Corp", None);
        assert!(key.chars().count() <= MAX_APP_KEY_CHARS);
        assert!(!key.contains('\\'));
        assert!(key.contains('~'));
        assert!(is_valid_app_key(&key));
        let short = canonical_key("a.exe", &"x".repeat(500), None);
        assert!(short.chars().count() <= MAX_APP_KEY_CHARS);
        assert!(!short.contains('\\'));
    }

    #[test]
    fn profile_ids_are_stable_and_valid() {
        let id = profile_id_for_key("exe:app.exe#acme-ltd");
        assert_eq!(id, profile_id_for_key("exe:app.exe#acme-ltd"));
        assert!(crate::config::is_valid_profile_id(&id));
        assert_ne!(id, profile_id_for_key("exe:other.exe#acme-ltd"));
    }

    #[test]
    fn friendly_name_prefers_metadata_then_basename() {
        assert_eq!(
            friendly_name("Code.exe", "Visual Studio Code", "Visual Studio Code"),
            "Visual Studio Code"
        );
        assert_eq!(friendly_name("my_cool-app.exe", "", ""), "My Cool App");
        assert_eq!(
            friendly_name("thing.exe", "Microsoft® Windows® Operating System", ""),
            "Thing"
        );
    }

    #[test]
    fn display_names_strip_controls_and_trademarks() {
        assert_eq!(
            clean_display_name("  Acme\u{0}  Studio™  "),
            Some("Acme Studio".to_string())
        );
        assert_eq!(clean_display_name("   "), None);
    }

    #[test]
    fn unicode_executable_names_are_preserved_and_bounded() {
        let key = canonical_key("Blender-ä.exe", "Blender Foundation", None);
        assert_eq!(
            key,
            canonical_key("Blender-ä.exe", "Blender Foundation", None)
        );
        assert!(is_valid_app_key(&key));
        assert!(key.chars().count() <= MAX_APP_KEY_CHARS);
        let id = profile_id_for_key(&key);
        assert!(crate::config::is_valid_profile_id(&id));
        assert_eq!(friendly_name("Blender-ä.exe", "", ""), "Blender Ä");
    }

    #[test]
    fn curated_aliases_require_strong_identity_and_preserve_keys() {
        let whatsapp_key = canonical_key(
            "WhatsApp.Root.exe",
            "WhatsApp LLC",
            Some("5319275a.whatsappdesktop_abc123"),
        );
        assert!(whatsapp_key.starts_with("pkg:5319275a.whatsappdesktop_"));
        assert_eq!(
            curated_display_name(
                "WhatsApp.Root.exe",
                "WhatsApp.Root",
                "WhatsApp LLC",
                Some("5319275a.whatsappdesktop_abc123"),
            ),
            Some("WhatsApp")
        );
        assert_eq!(
            curated_display_name("zen.exe", "Zen", "Mozilla Corporation", None),
            Some("Zen Browser")
        );
        assert_eq!(
            curated_display_name("zen.exe", "Zen", "Unrelated Corp", None),
            None
        );
    }

    #[test]
    fn system_and_helper_lists_are_lowercase() {
        for name in SYSTEM_PROCESS_NAMES.iter().chain(HELPER_PROCESS_NAMES) {
            assert_eq!(name.to_ascii_lowercase(), *name);
        }
        assert!(is_system_process("EXPLORER.EXE"));
        assert!(is_helper_process("msedgewebview2.exe"));
        assert!(!is_system_process("code.exe"));
    }
}
