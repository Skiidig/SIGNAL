//! Built-in application registry plus user-defined profiles.
//!
//! A profile is detection configuration, not an adapter. Only one process may
//! map to one profile. Path constraints and exclusions are used where two
//! products share an executable name (Codex helpers, Claude Desktop vs Claude
//! Code), and a missing path never causes a broad match for those profiles.

use crate::config::{ArtworkConfig, Config, PresenceButton, ProfileOverride};
use crate::identity::AppSource;
use crate::model::{AdapterKind, CapabilityLevel, Category};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileDefinition {
    pub id: &'static str,
    pub display_name: &'static str,
    pub category: Category,
    pub process_names: &'static [&'static str],
    pub path_contains: &'static [&'static str],
    pub exclude_path_contains: &'static [&'static str],
    pub capability: CapabilityLevel,
    pub adapter: AdapterKind,
    pub default_priority: i32,
    pub activity_label: &'static str,
    /// Owner-uploaded Rich Presence asset key suggested for this application.
    /// It is never sent automatically; the owner must upload it and configure
    /// the profile artwork first.
    pub recommended_artwork_key: &'static str,
}

/// Conservative defaults. No app is advertised above L1 unless a documented,
/// user-installed hook or plugin is actively supplying metadata. Process names
/// were verified read-only on the owner machine (2026-12-03).
pub const BUILTIN_PROFILES: &[ProfileDefinition] = &[
    ProfileDefinition {
        id: "opencode",
        display_name: "OpenCode",
        category: Category::Agent,
        // opencode-pty.exe is a PTY helper process (not a primary session
        // anchor) and may outlive or precede OpenCode.exe. It is classified as
        // a helper in `identity::HELPER_PROCESS_NAMES` so child helpers fold
        // into OpenCode's process count without dragging or holding the session.
        // The desktop app ships opencode-desktop.exe (window owner) plus an
        // opencode-cli.exe service child; both are OpenCode, not separate apps.
        process_names: &[
            "opencode.exe",
            "OpenCode.exe",
            "opencode-desktop.exe",
            "opencode-cli.exe",
        ],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::OpenCode,
        default_priority: 100,
        activity_label: "AI coding agent",
        recommended_artwork_key: "app_opencode",
    },
    ProfileDefinition {
        id: "codex-desktop",
        display_name: "Codex",
        category: Category::Agent,
        process_names: &["ChatGPT.exe"],
        // The Codex desktop app is the MSIX-packaged ChatGPT executable.
        path_contains: &["\\openai.codex_"],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::Codex,
        default_priority: 98,
        activity_label: "AI coding agent",
        recommended_artwork_key: "app_codex",
    },
    ProfileDefinition {
        id: "codex-cli",
        display_name: "Codex CLI",
        category: Category::Agent,
        process_names: &["codex.exe"],
        path_contains: &[],
        // The bundled codex.exe under the desktop app is a helper, not a CLI.
        exclude_path_contains: &["\\openai.codex_"],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::Codex,
        default_priority: 96,
        activity_label: "AI coding agent",
        recommended_artwork_key: "app_codex",
    },
    ProfileDefinition {
        id: "antigravity",
        display_name: "Antigravity",
        category: Category::Agent,
        process_names: &["Antigravity.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::GenericBridge,
        default_priority: 94,
        activity_label: "AI coding agent",
        recommended_artwork_key: "app_antigravity",
    },
    ProfileDefinition {
        id: "commandcode",
        display_name: "Command Code",
        category: Category::Agent,
        process_names: &["Command Code.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::GenericBridge,
        default_priority: 92,
        activity_label: "AI coding agent",
        recommended_artwork_key: "app_command_code",
    },
    ProfileDefinition {
        id: "hermes",
        display_name: "Hermes Agent",
        category: Category::Agent,
        process_names: &["Hermes Agent.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::GenericBridge,
        default_priority: 90,
        activity_label: "AI coding agent",
        recommended_artwork_key: "app_hermes",
    },
    ProfileDefinition {
        id: "deepseek-harness",
        display_name: "DeepSeek Harness",
        category: Category::Agent,
        process_names: &["DeepSeek Harness.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::ProcessOnly,
        default_priority: 88,
        activity_label: "AI coding agent",
        recommended_artwork_key: "app_deepseek",
    },
    ProfileDefinition {
        id: "claude-code",
        display_name: "Claude Code",
        category: Category::Agent,
        process_names: &["claude.exe"],
        path_contains: &[],
        // claude.exe is also the Claude Desktop MSIX executable. Never map the
        // desktop chat client to Claude Code.
        exclude_path_contains: &["\\windowsapps\\anthropicpbc.claude_"],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::ClaudeCode,
        default_priority: 86,
        activity_label: "AI coding agent",
        recommended_artwork_key: "app_claude",
    },
    ProfileDefinition {
        id: "orca",
        display_name: "Orca",
        category: Category::Agent,
        // The desktop app and its daemon-host profile processes share Orca.exe.
        // They are grouped into one profile; hosted CLI agents keep their own
        // profiles and never create a second Orca entry.
        process_names: &["Orca.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::ProcessOnly,
        default_priority: 84,
        activity_label: "AI coding agent",
        recommended_artwork_key: "app_orca",
    },
    ProfileDefinition {
        id: "vscode",
        display_name: "Visual Studio Code",
        category: Category::Development,
        process_names: &["Code.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::ProcessOnly,
        default_priority: 60,
        activity_label: "Code editor",
        recommended_artwork_key: "app_vscode",
    },
    ProfileDefinition {
        id: "blender",
        display_name: "Blender",
        category: Category::Creative,
        process_names: &["blender.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::ProcessOnly,
        default_priority: 55,
        activity_label: "3D modeling",
        recommended_artwork_key: "app_blender",
    },
    ProfileDefinition {
        id: "figma",
        display_name: "Figma",
        category: Category::Creative,
        process_names: &["Figma.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::ProcessOnly,
        default_priority: 50,
        activity_label: "Product design",
        recommended_artwork_key: "app_figma",
    },
    ProfileDefinition {
        id: "github-desktop",
        display_name: "GitHub Desktop",
        category: Category::Development,
        process_names: &["GitHubDesktop.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::ProcessOnly,
        default_priority: 45,
        activity_label: "Git client",
        recommended_artwork_key: "app_github_desktop",
    },
    ProfileDefinition {
        id: "comet",
        display_name: "Comet",
        category: Category::Browser,
        process_names: &["comet.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::ProcessOnly,
        default_priority: 40,
        activity_label: "Web browsing",
        recommended_artwork_key: "app_comet",
    },
];

/// Apply the SIG-04 artwork key for a built-in profile only when the owner has
/// not made an artwork decision. An explicit override (including a saved clear)
/// is never replaced; the neutral fallback stays in effect for everything else.
fn artwork_for_builtin(def: &ProfileDefinition, over: &ProfileOverride) -> ArtworkConfig {
    let has_image = over.artwork.large_image.is_some() || over.artwork.small_image.is_some();
    if has_image || over.artwork_configured {
        return over.artwork.clone();
    }
    let mut artwork = over.artwork.clone();
    artwork.large_image = Some(def.recommended_artwork_key.to_string());
    if artwork.large_text.is_none() {
        artwork.large_text = Some(def.display_name.to_string());
    }
    artwork
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedProfile {
    pub id: String,
    pub display_name: String,
    pub category: Category,
    pub process_names: Vec<String>,
    pub path_contains: Vec<String>,
    pub exclude_path_contains: Vec<String>,
    pub capability: CapabilityLevel,
    pub adapter: AdapterKind,
    pub bridge_supported: bool,
    pub builtin: bool,
    pub enabled: bool,
    pub priority: i32,
    pub activity_label: String,
    pub discord_app_id: Option<String>,
    pub details_template: Option<String>,
    pub state_template: Option<String>,
    pub show_session_timer: bool,
    pub artwork: ArtworkConfig,
    /// Optional custom HTTPS icon URL configured for this profile.
    pub icon_url: Option<String>,
    /// Optional clickable link buttons (max 2) configured for this profile.
    pub buttons: Vec<PresenceButton>,
    pub recommended_artwork_key: Option<String>,
    pub bridge_enabled: bool,
    /// Canonical identity for user-approved applications.
    pub app_key: Option<String>,
    pub source: AppSource,
    /// Package family matcher for a verified packaged application.
    pub package_family: Option<String>,
    /// Publisher matcher for a user-approved executable.
    pub company: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Registry {
    profiles: Vec<ResolvedProfile>,
}

impl Registry {
    pub fn build(config: &Config) -> Self {
        let mut profiles = Vec::new();
        for def in BUILTIN_PROFILES {
            let over = config.effective_override(def.id);
            profiles.push(ResolvedProfile {
                id: def.id.to_string(),
                display_name: def.display_name.to_string(),
                category: def.category,
                process_names: def
                    .process_names
                    .iter()
                    .map(|name| name.to_ascii_lowercase())
                    .collect(),
                path_contains: def
                    .path_contains
                    .iter()
                    .map(|fragment| fragment.to_ascii_lowercase())
                    .collect(),
                exclude_path_contains: def
                    .exclude_path_contains
                    .iter()
                    .map(|fragment| fragment.to_ascii_lowercase())
                    .collect(),
                capability: def.capability,
                adapter: def.adapter,
                bridge_supported: def.adapter.supports_bridge(),
                builtin: true,
                enabled: over.enabled.unwrap_or(true),
                priority: over.priority.unwrap_or(def.default_priority),
                activity_label: def.activity_label.to_string(),
                discord_app_id: over.discord_app_id.clone(),
                details_template: over.details.clone(),
                state_template: over.state.clone(),
                show_session_timer: over.show_session_timer.unwrap_or(true),
                artwork: artwork_for_builtin(def, &over),
                icon_url: over.icon_url.clone(),
                buttons: over.buttons.clone(),
                recommended_artwork_key: Some(def.recommended_artwork_key.to_string()),
                bridge_enabled: over.bridge_enabled,
                app_key: None,
                source: AppSource::Builtin,
                package_family: None,
                company: None,
            });
        }

        for custom in &config.custom_profiles {
            profiles.push(ResolvedProfile {
                id: custom.id.clone(),
                display_name: custom.display_name.clone(),
                category: custom.category,
                process_names: custom
                    .process_names
                    .iter()
                    .map(|name| name.to_ascii_lowercase())
                    .collect(),
                path_contains: custom
                    .path_contains
                    .iter()
                    .map(|fragment| fragment.to_ascii_lowercase())
                    .collect(),
                exclude_path_contains: custom
                    .exclude_path_contains
                    .iter()
                    .map(|fragment| fragment.to_ascii_lowercase())
                    .collect(),
                capability: CapabilityLevel::L1,
                adapter: AdapterKind::ProcessOnly,
                bridge_supported: false,
                builtin: false,
                enabled: custom.enabled,
                priority: custom.priority,
                activity_label: custom.activity_label.clone(),
                discord_app_id: custom.discord_app_id.clone(),
                details_template: custom.details.clone(),
                state_template: custom.state.clone(),
                show_session_timer: custom.show_session_timer,
                artwork: custom.artwork.clone(),
                icon_url: custom.icon_url.clone(),
                buttons: custom.buttons.clone(),
                recommended_artwork_key: None,
                bridge_enabled: false,
                app_key: None,
                source: AppSource::Custom,
                package_family: None,
                company: None,
            });
        }

        // Executables owned by an unconstrained built-in (no path fragments to
        // distinguish lookalikes) already classify into that built-in. A
        // universal rule for the same executable would only duplicate it, so
        // it stays out of the registry; the saved rule itself is untouched.
        // Package-family universals remain distinct: the family is stronger
        // identity than a shared basename.
        let unconstrained_builtin_exes: std::collections::BTreeSet<String> = BUILTIN_PROFILES
            .iter()
            .filter(|def| def.path_contains.is_empty() && def.exclude_path_contains.is_empty())
            .flat_map(|def| def.process_names.iter().map(|name| name.to_ascii_lowercase()))
            .collect();

        for app in &config.universal_apps {
            let duplicates_builtin = app
                .package_family
                .as_deref()
                .is_none_or(|family| family.trim().is_empty())
                && app
                    .exe_names
                    .iter()
                    .any(|name| unconstrained_builtin_exes.contains(&name.to_ascii_lowercase()));
            if duplicates_builtin {
                continue;
            }
            profiles.push(ResolvedProfile {
                id: app.profile_id(),
                display_name: app.display_name.clone(),
                category: app.category,
                process_names: app
                    .exe_names
                    .iter()
                    .map(|name| name.to_ascii_lowercase())
                    .collect(),
                path_contains: app
                    .install_dir_hint
                    .iter()
                    .filter_map(|hint| normalized_install_dir_hint(hint))
                    .collect(),
                exclude_path_contains: Vec::new(),
                capability: CapabilityLevel::L1,
                adapter: AdapterKind::ProcessOnly,
                bridge_supported: false,
                builtin: false,
                enabled: app.enabled,
                priority: app.priority,
                activity_label: app.activity_label.clone(),
                discord_app_id: app.discord_app_id.clone(),
                details_template: app.details.clone(),
                state_template: app.state.clone(),
                show_session_timer: app.show_session_timer,
                artwork: app.artwork.clone(),
                icon_url: app.icon_url.clone(),
                buttons: app.buttons.clone(),
                recommended_artwork_key: None,
                bridge_enabled: false,
                app_key: Some(app.key.clone()),
                source: AppSource::Universal,
                package_family: app
                    .package_family
                    .as_ref()
                    .map(|family| family.to_ascii_lowercase()),
                company: app.company.clone(),
            });
        }

        Self { profiles }
    }

    pub fn all(&self) -> &[ResolvedProfile] {
        &self.profiles
    }

    pub fn get(&self, id: &str) -> Option<&ResolvedProfile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    /// Map one process to at most one profile. Exclusions are evaluated before
    /// inclusions. A profile with constraints cannot match without a path.
    pub fn classify(&self, exe_name: &str, exe_path: &str) -> Option<&ResolvedProfile> {
        self.classify_observed(exe_name, exe_path, "", None)
    }

    /// Classify with all identity evidence. Package and publisher evidence are
    /// only consulted for user-approved universal rules so built-in behavior is
    /// unchanged when metadata is unavailable.
    pub fn classify_observed(
        &self,
        exe_name: &str,
        exe_path: &str,
        company: &str,
        package_family: Option<&str>,
    ) -> Option<&ResolvedProfile> {
        let exe_name = exe_name.to_ascii_lowercase();
        let exe_path = exe_path.to_ascii_lowercase();
        let company = company.trim().to_ascii_lowercase();
        let package_family = package_family.map(|family| family.to_ascii_lowercase());
        let mut best: Option<(&ResolvedProfile, i32)> = None;

        for profile in &self.profiles {
            let universal = profile.source == AppSource::Universal;
            if universal {
                // A universal rule without a package family, publisher or
                // directory boundary is only a basename claim. Do not let it
                // inherit eligibility for an unrelated same-named executable.
                let constrained = profile.package_family.is_some()
                    || profile
                        .company
                        .as_deref()
                        .map(|company| !company.trim().is_empty())
                        .unwrap_or(false)
                    || !profile.path_contains.is_empty();
                if !constrained {
                    continue;
                }
            }
            if universal && profile.package_family.is_some() {
                // A verified package family is authoritative. The executable
                // name may legitimately differ from the shortcut target.
                let family_matches = package_family
                    .as_deref()
                    .map(|observed| {
                        profile
                            .package_family
                            .as_deref()
                            .map(|expected| observed == expected)
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if !family_matches {
                    continue;
                }
            } else if !profile
                .process_names
                .iter()
                .any(|candidate| candidate == &exe_name)
            {
                continue;
            }

            if universal {
                if let Some(expected) = profile.company.as_deref() {
                    let expected = expected.trim().to_ascii_lowercase();
                    if !expected.is_empty() && company != expected {
                        continue;
                    }
                }
            }

            let constrained = profile.package_family.is_some()
                || !profile.path_contains.is_empty()
                || !profile.exclude_path_contains.is_empty();
            if constrained && exe_path.is_empty() && profile.package_family.is_none() {
                continue;
            }

            if profile
                .exclude_path_contains
                .iter()
                .any(|fragment| exe_path.contains(fragment))
            {
                continue;
            }

            let score = if profile.package_family.is_some() {
                300
            } else if profile.path_contains.is_empty() {
                10
            } else {
                let mut best_fragment = 0usize;
                for fragment in &profile.path_contains {
                    if exe_path.contains(fragment) {
                        best_fragment = best_fragment.max(fragment.len());
                    }
                }
                if best_fragment == 0 {
                    continue;
                }
                100 + best_fragment as i32
            };

            let score = if universal && !company.is_empty() {
                score + 40
            } else {
                score
            };

            let replace = match best {
                None => true,
                Some((current, current_score)) => {
                    score > current_score
                        || (score == current_score && profile.priority > current.priority)
                }
            };
            if replace {
                best = Some((profile, score));
            }
        }

        best.map(|(profile, _)| profile)
    }
}

/// Turn a saved install-directory hint into a literal directory prefix.
///
/// The hint is local-only and never published. A boundary separator prevents a
/// prefix-sharing sibling (`C:\Apps\Tool2`) from inheriting `C:\Apps\Tool`.
/// Relative, device, wildcard and dot-component hints fail closed.
fn normalized_install_dir_hint(hint: &str) -> Option<String> {
    let trimmed = hint.trim();
    if trimmed.is_empty() || trimmed.len() > 260 {
        return None;
    }
    let normalized = trimmed.replace('/', "\\").to_ascii_lowercase();
    let trimmed = normalized.trim_end_matches('\\');
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    if trimmed.starts_with("\\\\?\\") || trimmed.starts_with("\\\\.\\") {
        return None;
    }
    if trimmed
        .chars()
        .any(|ch| matches!(ch, '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let drive_root = bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let absolute = (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || trimmed.starts_with("\\\\");
    if !absolute || drive_root {
        return None;
    }
    if trimmed.split('\\').any(|part| part == "." || part == "..") {
        return None;
    }
    Some(format!("{trimmed}\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_are_unique_and_valid() {
        let mut ids = std::collections::BTreeSet::new();
        for def in BUILTIN_PROFILES {
            assert!(ids.insert(def.id), "duplicate id {}", def.id);
            assert!(crate::config::is_valid_profile_id(def.id));
            for name in def.process_names {
                assert!(
                    crate::config::is_valid_process_name(name),
                    "invalid process name {name}"
                );
            }
            assert!(
                crate::activity::valid_asset_key(def.recommended_artwork_key),
                "invalid recommended artwork key {}",
                def.recommended_artwork_key
            );
        }
    }

    #[test]
    fn default_registry_contains_all_builtins() {
        let registry = Registry::build(&Config::default());
        assert_eq!(registry.all().len(), BUILTIN_PROFILES.len());
        assert!(registry.get("opencode").is_some());
    }

    #[test]
    fn classification_is_case_insensitive() {
        let registry = Registry::build(&Config::default());
        let profile = registry
            .classify(
                "OPENCODE.EXE",
                r"C:\Users\<user>\AppData\Local\Programs\opencode\opencode.exe",
            )
            .unwrap();
        assert_eq!(profile.id, "opencode");
    }

    #[test]
    fn unknown_process_is_not_classified() {
        let registry = Registry::build(&Config::default());
        assert!(registry.classify("notepad.exe", "").is_none());
    }

    #[test]
    fn codex_desktop_requires_msix_path() {
        let registry = Registry::build(&Config::default());
        assert!(registry
            .classify("ChatGPT.exe", r"C:\Other\ChatGPT.exe")
            .is_none());
        assert!(registry
            .classify(
                "ChatGPT.exe",
                r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1123.12889.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe"
            )
            .is_some());
    }

    #[test]
    fn opencode_pty_helper_is_not_classified_as_a_primary_profile() {
        let registry = Registry::build(&Config::default());
        assert!(
            registry
                .classify(
                    "opencode-pty.exe",
                    r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode-pty.exe",
                )
                .is_none(),
            "opencode-pty.exe is a helper process and must not anchor OpenCode sessions"
        );
        assert!(crate::identity::is_helper_process("opencode-pty.exe"));
    }

    #[test]
    fn codex_helper_is_not_a_standalone_cli() {
        let registry = Registry::build(&Config::default());
        assert!(registry
            .classify(
                "codex.exe",
                r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1123.12889.0_x64__2p2nqsd0c76g0\app\resources\codex.exe"
            )
            .is_none());
    }

    #[test]
    fn claude_desktop_is_not_claude_code() {
        let registry = Registry::build(&Config::default());
        assert!(registry
            .classify(
                "claude.exe",
                r"C:\Program Files\WindowsApps\AnthropicPBC.Claude_6.28899.6.0_x64__fnn82j28hfe8t\app\claude.exe"
            )
            .is_none());
        assert!(registry
            .classify("claude.exe", r"C:\Users\<user>\.local\bin\claude.exe")
            .is_some());
    }

    #[test]
    fn path_constrained_profile_requires_fragment() {
        let mut config = Config::default();
        config.custom_profiles.push(crate::config::CustomProfile {
            id: "my-tool".into(),
            display_name: "My Tool".into(),
            process_names: vec!["tool.exe".into()],
            path_contains: vec![r"\custom\tool\".into()],
            ..Default::default()
        });
        let registry = Registry::build(&config);
        assert!(registry
            .classify("tool.exe", r"C:\other\tool.exe")
            .is_none());
        assert!(registry
            .classify("tool.exe", r"C:\custom\tool\tool.exe")
            .is_some());
    }

    #[test]
    fn builtin_profiles_classify_their_known_executables() {
        let registry = Registry::build(&Config::default());
        let cases: &[(&str, &str, &str)] = &[
            (
                "OpenCode.exe",
                r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\OpenCode.exe",
                "opencode",
            ),
            (
                "opencode.exe",
                r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode.exe",
                "opencode",
            ),
            (
                "opencode-desktop.exe",
                r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\opencode-desktop.exe",
                "opencode",
            ),
            (
                "opencode-cli.exe",
                r"C:\Users\user\AppData\Roaming\rune-opencode.stable\cli\2.6.0-x64\opencode-cli.exe",
                "opencode",
            ),
            (
                "ChatGPT.exe",
                r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1123.13983.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe",
                "codex-desktop",
            ),
            (
                "codex.exe",
                r"C:\Users\user\AppData\Roaming\npm\node_modules\@openai\codex\bin\codex.exe",
                "codex-cli",
            ),
            (
                "Antigravity.exe",
                r"C:\Users\user\AppData\Local\Programs\Antigravity\Antigravity.exe",
                "antigravity",
            ),
            (
                "Command Code.exe",
                r"C:\Users\user\AppData\Local\Programs\Command Code\Command Code.exe",
                "commandcode",
            ),
            (
                "Hermes Agent.exe",
                r"C:\Program Files\WindowsApps\NousResearchInc.HermesAgent_2026.7946.591.0_x64__sznbd6dv1j3v4\app\Hermes Agent.exe",
                "hermes",
            ),
            (
                "DeepSeek Harness.exe",
                r"C:\Users\user\AppData\Local\Programs\DeepSeek Harness\DeepSeek Harness.exe",
                "deepseek-harness",
            ),
            (
                "claude.exe",
                r"C:\Users\user\.local\bin\claude.exe",
                "claude-code",
            ),
            (
                "Orca.exe",
                r"C:\Users\user\AppData\Local\Programs\orca\Orca.exe",
                "orca",
            ),
            (
                "Orca.exe",
                r"C:\Users\user\AppData\Local\Orca\daemon-host-profiles\89bfcd3143c49096\1.4.290\build-d534a430c983\Orca.exe",
                "orca",
            ),
            (
                "Code.exe",
                r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code\Code.exe",
                "vscode",
            ),
            (
                "blender.exe",
                r"D:\SteamLibrary\steamapps\common\Blender\blender.exe",
                "blender",
            ),
            (
                "Figma.exe",
                r"C:\Users\user\AppData\Local\Figma\app-126.11.11\Figma.exe",
                "figma",
            ),
            (
                "GitHubDesktop.exe",
                r"C:\Users\user\AppData\Local\GitHubDesktop\app-3.7.1\GitHubDesktop.exe",
                "github-desktop",
            ),
            (
                "comet.exe",
                r"C:\Program Files\Perplexity\Comet\Application\comet.exe",
                "comet",
            ),
        ];

        for (exe, path, expected) in cases {
            assert_eq!(
                registry
                    .classify(exe, path)
                    .map(|profile| profile.id.as_str()),
                Some(*expected),
                "{exe} at {path}"
            );
        }
    }

    #[test]
    fn builtin_identities_and_artwork_keys_match_the_supported_matrix() {
        let registry = Registry::build(&Config::default());
        let expected: &[(&str, &str, &str)] = &[
            ("opencode", "OpenCode", "app_opencode"),
            ("codex-desktop", "Codex", "app_codex"),
            ("codex-cli", "Codex CLI", "app_codex"),
            ("antigravity", "Antigravity", "app_antigravity"),
            ("commandcode", "Command Code", "app_command_code"),
            ("hermes", "Hermes Agent", "app_hermes"),
            ("deepseek-harness", "DeepSeek Harness", "app_deepseek"),
            ("claude-code", "Claude Code", "app_claude"),
            ("orca", "Orca", "app_orca"),
            ("vscode", "Visual Studio Code", "app_vscode"),
            ("blender", "Blender", "app_blender"),
            ("figma", "Figma", "app_figma"),
            ("github-desktop", "GitHub Desktop", "app_github_desktop"),
            ("comet", "Comet", "app_comet"),
        ];

        assert_eq!(registry.all().len(), expected.len());
        for (id, display_name, artwork_key) in expected {
            let profile = registry.get(id).unwrap_or_else(|| panic!("missing {id}"));
            assert_eq!(profile.display_name, *display_name, "display name for {id}");
            assert_eq!(
                profile.recommended_artwork_key.as_deref(),
                Some(*artwork_key),
                "artwork key for {id}"
            );
        }
    }

    #[test]
    fn builtin_default_artwork_matches_the_sig04_manifest() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/default-artwork-keys.json"))
                .expect("default artwork key fixture");
        let mut from_manifest = std::collections::BTreeMap::new();
        for asset in manifest["assets"].as_array().expect("manifest assets") {
            let key = asset["assetKey"].as_str().expect("asset key");
            for id in asset["profileIds"].as_array().expect("profile ids") {
                from_manifest.insert(id.as_str().expect("profile id"), key);
            }
        }

        let registry = Registry::build(&Config::default());
        for profile in registry.all() {
            // Orca extends the same transparent-key convention with a new asset.
            let expected = if profile.id == "orca" {
                "app_orca"
            } else {
                from_manifest[profile.id.as_str()]
            };
            assert_eq!(
                profile.artwork.large_image.as_deref(),
                Some(expected),
                "default artwork for {}",
                profile.id
            );
            assert_eq!(
                profile.artwork.large_text.as_deref(),
                Some(profile.display_name.as_str()),
                "artwork tooltip for {}",
                profile.id
            );
        }
    }

    #[test]
    fn explicit_artwork_keys_and_saved_clears_are_preserved() {
        let mut config = Config::default();
        config
            .profile_overrides
            .entry("comet".into())
            .or_default()
            .artwork
            .large_image = Some("owner_comet_key".into());
        config
            .profile_overrides
            .entry("blender".into())
            .or_default()
            .artwork_configured = true;
        let registry = Registry::build(&config);

        assert_eq!(
            registry
                .get("comet")
                .unwrap()
                .artwork
                .large_image
                .as_deref(),
            Some("owner_comet_key")
        );
        assert!(registry
            .get("blender")
            .unwrap()
            .artwork
            .large_image
            .is_none());
        assert_eq!(
            registry
                .get("opencode")
                .unwrap()
                .artwork
                .large_image
                .as_deref(),
            Some("app_opencode")
        );
    }

    #[test]
    fn orca_hosted_cli_agent_keeps_its_own_identity() {
        let registry = Registry::build(&Config::default());
        let daemon =
            r"C:\Users\user\AppData\Local\Orca\daemon-host-profiles\profile\1.4.290\build\Orca.exe";
        let hosted =
            r"C:\Users\user\AppData\Local\Orca\daemon-host-profiles\profile\worktree\claude.exe";
        assert_eq!(registry.classify("Orca.exe", daemon).unwrap().id, "orca");
        assert_eq!(
            registry.classify("claude.exe", hosted).unwrap().id,
            "claude-code"
        );
    }

    #[test]
    fn bridge_capability_matches_the_documented_metadata_surfaces() {
        let registry = Registry::build(&Config::default());
        let bridge_supported = [
            "opencode",
            "codex-desktop",
            "codex-cli",
            "antigravity",
            "commandcode",
            "hermes",
            "claude-code",
        ];
        for profile in registry.all() {
            assert_eq!(
                profile.bridge_supported,
                bridge_supported.contains(&profile.id.as_str()),
                "bridge support for {}",
                profile.id
            );
        }
    }

    #[test]
    fn disabled_profile_still_resolves() {
        let mut config = Config::default();
        config
            .profile_overrides
            .entry("opencode".into())
            .or_default()
            .enabled = Some(false);
        config
            .profile_overrides
            .entry("opencode".into())
            .or_default()
            .priority = Some(3);
        let registry = Registry::build(&config);
        let profile = registry.get("opencode").unwrap();
        assert!(!profile.enabled);
        assert_eq!(profile.priority, 3);
    }

    #[test]
    fn universal_duplicate_of_unconstrained_builtin_is_shadowed_by_the_builtin() {
        // Regression: the desktop app ships opencode-desktop.exe, which the
        // built-in originally missed, so a universal "OpenCode · Added app"
        // rule was saved for it and shadowed the built-in profile (duplicate
        // Configured/Recap rows, wrong artwork fallback).
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "exe:opencode-desktop.exe#opencode".into(),
            display_name: "OpenCode".into(),
            exe_names: vec!["opencode-desktop.exe".into()],
            company: Some("OpenCode".into()),
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        assert!(
            registry
                .all()
                .iter()
                .all(|profile| profile.source != crate::identity::AppSource::Universal),
            "the duplicate universal must not create a second OpenCode profile"
        );
        let matched = registry
            .classify_observed(
                "opencode-desktop.exe",
                r"C:\Users\user\AppData\Local\Programs\ai.opencode.desktop\opencode-desktop.exe",
                "OpenCode",
                None,
            )
            .expect("desktop exe classifies into the built-in");
        assert_eq!(matched.id, "opencode");
        assert!(matched.builtin);

        // A package-family universal sharing the exe name stays distinct:
        // the verified family is stronger identity than the basename.
        let mut packaged = Config::default();
        packaged.universal_apps.push(crate::config::UniversalApp {
            key: "pkg:acme.opencode_abc123".into(),
            display_name: "Packaged OpenCode".into(),
            exe_names: vec!["opencode-desktop.exe".into()],
            package_family: Some("acme.opencode_abc123".into()),
            enabled: true,
            ..Default::default()
        });
        let packaged_registry = Registry::build(&packaged);
        assert!(
            packaged_registry
                .all()
                .iter()
                .any(|profile| profile.source == crate::identity::AppSource::Universal),
            "package-family universals are not shadowed by a basename match"
        );
    }

    #[test]
    fn universal_exe_rule_matches_publisher_metadata_and_rejects_another_company() {
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "exe:studio.exe#acme".into(),
            display_name: "Acme Studio".into(),
            exe_names: vec!["studio.exe".into()],
            company: Some("Acme Ltd".into()),
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        let matched = registry
            .classify_observed("Studio.exe", r"C:\Apps\Studio\Studio.exe", "Acme Ltd", None)
            .expect("approved publisher should match");
        assert_eq!(matched.display_name, "Acme Studio");
        assert_eq!(matched.source, crate::identity::AppSource::Universal);
        assert!(registry
            .classify_observed("Studio.exe", r"C:\Other\Studio.exe", "Other Corp", None)
            .is_none());
        assert!(registry
            .classify_observed("Studio.exe", r"C:\Apps\Studio\Studio.exe", "", None)
            .is_none());
    }

    #[test]
    fn universal_package_rule_matches_the_family_even_with_a_different_exe() {
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "pkg:acme.studio_abc123".into(),
            display_name: "Acme Studio".into(),
            exe_names: vec!["launcher.exe".into()],
            package_family: Some("acme.studio_abc123".into()),
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        assert!(registry
            .classify_observed(
                "Studio.exe",
                r"C:\Program Files\WindowsApps\Acme.Studio_1.0.0.0_x64__abc123\app\Studio.exe",
                "Acme",
                Some("acme.studio_abc123"),
            )
            .is_some());
        assert!(registry
            .classify_observed("Studio.exe", r"C:\Apps\Studio.exe", "Acme", None)
            .is_none());
    }

    #[test]
    fn install_dir_hint_requires_a_real_directory_boundary() {
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "exe:tool.exe".into(),
            display_name: "Tool".into(),
            exe_names: vec!["tool.exe".into()],
            install_dir_hint: Some(r"C:\Apps\Tool".into()),
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        let matched = registry
            .classify_observed("tool.exe", r"C:\Apps\Tool\bin\tool.exe", "", None)
            .expect("a descendant of the approved directory should match");
        assert_eq!(matched.display_name, "Tool");
        assert!(registry
            .classify_observed("tool.exe", r"C:\Apps\Tool2\tool.exe", "", None)
            .is_none());
        assert!(registry
            .classify_observed("tool.exe", r"C:\Apps\Tool-old\tool.exe", "", None)
            .is_none());
        assert!(registry
            .classify_observed("tool.exe", r"C:\Apps\Toolbox\tool.exe", "", None)
            .is_none());
        assert!(registry
            .classify_observed("other.exe", r"C:\Apps\Tool\other.exe", "", None)
            .is_none());
    }

    #[test]
    fn install_dir_hint_is_case_and_separator_insensitive() {
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "exe:tool.exe".into(),
            display_name: "Tool".into(),
            exe_names: vec!["tool.exe".into()],
            install_dir_hint: Some("C:/Apps/Tool/".into()),
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        assert!(registry
            .classify_observed("TOOL.EXE", r"c:\apps\tool\Tool.exe", "", None)
            .is_some());
    }

    #[test]
    fn invalid_install_dir_hints_fail_closed() {
        for hint in [
            Some(r"C:\"),
            Some(r"C:"),
            Some(r"relative\Tool"),
            Some(r"C:\Apps\.\Tool"),
            Some(r"C:\Apps\..\Tool"),
            Some(r"\\?\C:\Apps\Tool"),
            Some(r"C:\Apps\To*l"),
            None,
        ] {
            let mut config = Config::default();
            config.universal_apps.push(crate::config::UniversalApp {
                key: "exe:tool.exe".into(),
                display_name: "Tool".into(),
                exe_names: vec!["tool.exe".into()],
                install_dir_hint: hint.map(str::to_string),
                enabled: true,
                ..Default::default()
            });
            let registry = Registry::build(&config);
            assert!(registry
                .classify_observed("tool.exe", r"C:\Apps\Tool\tool.exe", "", None)
                .is_none());
        }
    }

    #[test]
    fn install_dir_hint_does_not_merge_distinct_publishers_or_locations() {
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "exe:tool.exe#publisher-a".into(),
            display_name: "Publisher A Tool".into(),
            exe_names: vec!["tool.exe".into()],
            company: Some("Publisher A".into()),
            install_dir_hint: Some(r"C:\Apps\Tool".into()),
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        assert!(registry
            .classify_observed("tool.exe", r"C:\Apps\Tool\tool.exe", "Publisher A", None)
            .is_some());
        assert!(registry
            .classify_observed("tool.exe", r"C:\Apps\Tool2\tool.exe", "Publisher A", None)
            .is_none());
        assert!(registry
            .classify_observed("tool.exe", r"C:\Apps\Tool\tool.exe", "Publisher B", None)
            .is_none());
    }

    #[test]
    fn fx_p1_custom_path_matching_is_lexical_substring_not_boundary_aware() {
        // Contrast `install_dir_hint` (boundary-aware, tested above): a raw
        // custom-profile `path_contains` fragment is a plain lexical
        // substring, so a sibling sharing the prefix matches. This is
        // classification only; payload redaction is separate (see the
        // `privacy` tests exercised via `presence`).
        let mut config = Config::default();
        config.custom_profiles.push(crate::config::CustomProfile {
            id: "my-tool".into(),
            display_name: "My Tool".into(),
            process_names: vec!["tool.exe".into()],
            path_contains: vec![r"\custom\tool".into()],
            ..Default::default()
        });
        let registry = Registry::build(&config);
        assert!(registry
            .classify("tool.exe", r"C:\custom\toolbox\tool.exe")
            .is_some());
        assert!(registry
            .classify("tool.exe", r"C:\other\tool.exe")
            .is_none());
    }
}
