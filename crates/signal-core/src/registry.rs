//! Built-in application registry plus user-defined profiles.
//!
//! A profile is detection configuration, not an adapter. Only one process may
//! map to one profile. Path constraints and exclusions are used where two
//! products share an executable name (Codex helpers, Claude Desktop vs Claude
//! Code), and a missing path never causes a broad match for those profiles.

use crate::config::{ArtworkConfig, Config, ProfileOverride};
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
        process_names: &["opencode.exe", "opencode-pty.exe", "OpenCode.exe"],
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
    pub recommended_artwork_key: Option<String>,
    pub bridge_enabled: bool,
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
                recommended_artwork_key: Some(def.recommended_artwork_key.to_string()),
                bridge_enabled: over.bridge_enabled,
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
                recommended_artwork_key: None,
                bridge_enabled: false,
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
        let exe_name = exe_name.to_ascii_lowercase();
        let exe_path = exe_path.to_ascii_lowercase();
        let mut best: Option<(&ResolvedProfile, i32)> = None;

        for profile in &self.profiles {
            if !profile
                .process_names
                .iter()
                .any(|candidate| candidate == &exe_name)
            {
                continue;
            }

            let constrained =
                !profile.path_contains.is_empty() || !profile.exclude_path_contains.is_empty();
            if constrained && exe_path.is_empty() {
                continue;
            }

            if profile
                .exclude_path_contains
                .iter()
                .any(|fragment| exe_path.contains(fragment))
            {
                continue;
            }

            let score = if profile.path_contains.is_empty() {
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
                "opencode-pty.exe",
                r"C:\Users\user\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode-pty.exe",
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
                r"C:\Users\user\AppData\Local\Orca\daemon-host-profiles\0123456789abcdef\1.2.3\build-0123456789ab\Orca.exe",
                "orca",
            ),
            (
                "Code.exe",
                r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code\Code.exe",
                "vscode",
            ),
            (
                "blender.exe",
                r"Q:\ExampleLibrary\steamapps\common\Blender\blender.exe",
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
    fn builtin_default_artwork_matches_the_key_fixture() {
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
}
