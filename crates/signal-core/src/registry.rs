//! Built-in application registry plus user-defined profiles.
//!
//! A profile is detection configuration, not an adapter. Only one process may
//! map to one profile. Path constraints and exclusions are used where two
//! products share an executable name (Codex helpers, Claude Desktop vs Claude
//! Code), and a missing path never causes a broad match for those profiles.

use std::collections::{BTreeMap, BTreeSet};

use crate::config::{
    ArtworkConfig, AutoShowMode, AutoShowVisibility, Config, PresenceButton, ProfileOverride,
};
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
    /// the profile artwork first. Tier-2 profiles use `"signal_neutral"`
    /// (the Tier-3 fallback) because their artwork is the CDN icon below.
    pub recommended_artwork_key: &'static str,
    /// Tier-2 artwork: `Some(id)` (always equal to `id`) for profiles whose
    /// icon is served from the Tier-2 CDN (`icon::tier2_icon_url`), `None`
    /// for Tier-1 profiles with an owner-uploaded Portal asset key and for
    /// neutral-fallback profiles (no verified PNG yet; distinguished by
    /// `recommended_artwork_key == "signal_neutral"`).
    pub tier2_icon_id: Option<&'static str>,
}

/// Tier-2 built-in profile: L1 process detection only, served from the
/// Tier-2 CDN, with `signal_neutral` as the fallback artwork key.
const fn tier2_profile(
    id: &'static str,
    display_name: &'static str,
    category: Category,
    process_names: &'static [&'static str],
    activity_label: &'static str,
    default_priority: i32,
) -> ProfileDefinition {
    ProfileDefinition {
        id,
        display_name,
        category,
        process_names,
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::ProcessOnly,
        default_priority,
        activity_label,
        recommended_artwork_key: "signal_neutral",
        tier2_icon_id: Some(id),
    }
}

/// Built-in profile with no verified Tier-2 PNG yet (see
/// `assets/discord-icons/manifest.json` `missing` list). Detection is
/// identical to a Tier-2 profile, but artwork falls back cleanly to
/// `signal_neutral` instead of pointing at a 404 CDN URL. Flip the helper
/// call to `tier2_profile` once `scripts/build-discord-icons.py` supplies a
/// verified 512x512 PNG for the id.
const fn neutral_profile(
    id: &'static str,
    display_name: &'static str,
    category: Category,
    process_names: &'static [&'static str],
    activity_label: &'static str,
    default_priority: i32,
) -> ProfileDefinition {
    ProfileDefinition {
        id,
        display_name,
        category,
        process_names,
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::ProcessOnly,
        default_priority,
        activity_label,
        recommended_artwork_key: "signal_neutral",
        tier2_icon_id: None,
    }
}

/// Tier-2 profile disambiguated by install path (a shared executable name).
const fn tier2_path_profile(
    id: &'static str,
    display_name: &'static str,
    category: Category,
    process_names: &'static [&'static str],
    path_contains: &'static [&'static str],
    activity_label: &'static str,
    default_priority: i32,
) -> ProfileDefinition {
    ProfileDefinition {
        path_contains,
        ..tier2_profile(id, display_name, category, process_names, activity_label, default_priority)
    }
}

/// Conservative defaults. No app is advertised above L1 unless a documented,
/// user-installed hook or plugin is actively supplying metadata. Process names
/// were verified read-only on the owner machine (2026-12-03).
pub const BUILTIN_PROFILES: &[ProfileDefinition] = &[
    ProfileDefinition {
        id: "opencode",
        display_name: "OpenCode",
        category: Category::Agent,
        // opencode-pty.exe and opencode-cli.exe are desktop service helpers
        // (not primary session anchors) and may outlive or precede
        // OpenCode.exe. Both are classified as helpers in
        // `identity::HELPER_PROCESS_NAMES` so child helpers fold into a
        // running OpenCode desktop tree's process count without dragging or
        // holding the session, and an orphaned helper never anchors an
        // OpenCode session on its own. The desktop app ships
        // opencode-desktop.exe (window owner) plus those service children.
        process_names: &["opencode.exe", "opencode-desktop.exe"],
        path_contains: &[],
        exclude_path_contains: &[],
        capability: CapabilityLevel::L1,
        adapter: AdapterKind::OpenCode,
        default_priority: 100,
        activity_label: "AI coding agent",
        recommended_artwork_key: "app_opencode",
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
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
        tier2_icon_id: None,
    },
    // Tier-2 profiles (51): process-only L1 detection, artwork served from
    // the Tier-2 CDN (see `icon::tier2_icon_url`), `signal_neutral` fallback.
    // T3 Code ships as `T3 Code.exe` in stable builds and
    // `T3 Code (Beta).exe` in beta builds (publisher T3 Tools).
    tier2_profile(
        "t3-code",
        "T3 Code",
        Category::Agent,
        &["T3 Code.exe", "T3 Code (Beta).exe"],
        "AI coding agent",
        82,
    ),
    tier2_path_profile(
        "claude-desktop",
        "Claude Desktop",
        Category::Agent,
        &["claude.exe"],
        &[r"\windowsapps\anthropicpbc.claude_"],
        "AI chat",
        35,
    ),
    tier2_profile("cursor", "Cursor", Category::Development, &["Cursor.exe"], "Code editor", 58),
    tier2_profile("windsurf", "Windsurf", Category::Development, &["Windsurf.exe"], "Code editor", 57),
    tier2_profile(
        "vscode-insiders",
        "Visual Studio Code Insiders",
        Category::Development,
        &["Code - Insiders.exe"],
        "Code editor",
        56,
    ),
    tier2_profile("zed", "Zed", Category::Development, &["zed.exe"], "Code editor", 54),
    tier2_profile("intellij-idea", "IntelliJ IDEA", Category::Development, &["idea64.exe"], "Code editor", 52),
    tier2_profile("webstorm", "WebStorm", Category::Development, &["webstorm64.exe"], "Code editor", 51),
    tier2_profile("pycharm", "PyCharm", Category::Development, &["pycharm64.exe"], "Code editor", 50),
    neutral_profile("rustrover", "RustRover", Category::Development, &["rustrover64.exe"], "Code editor", 49),
    tier2_profile("android-studio", "Android Studio", Category::Development, &["studio64.exe"], "Android development", 48),
    tier2_profile("visual-studio", "Visual Studio", Category::Development, &["devenv.exe"], "Code editor", 47),
    tier2_profile("windows-terminal", "Windows Terminal", Category::Development, &["WindowsTerminal.exe"], "Terminal", 44),
    tier2_profile("warp", "Warp", Category::Development, &["warp.exe"], "Terminal", 43),
    tier2_profile("postman", "Postman", Category::Development, &["Postman.exe"], "API client", 42),
    tier2_profile("docker-desktop", "Docker Desktop", Category::Development, &["Docker Desktop.exe"], "Containers", 41),
    tier2_profile("dbeaver", "DBeaver", Category::Development, &["dbeaver.exe"], "Database client", 39),
    tier2_profile("bruno", "Bruno", Category::Development, &["Bruno.exe"], "API client", 38),
    tier2_profile("sublime-text", "Sublime Text", Category::Development, &["sublime_text.exe"], "Code editor", 46),
    tier2_profile("neovim", "Neovim", Category::Development, &["nvim.exe", "neovide.exe"], "Code editor", 37),
    tier2_profile("photoshop", "Adobe Photoshop", Category::Creative, &["Photoshop.exe"], "Editing images", 44),
    tier2_profile("illustrator", "Adobe Illustrator", Category::Creative, &["Illustrator.exe"], "Designing", 43),
    tier2_profile("premiere-pro", "Adobe Premiere Pro", Category::Creative, &["Adobe Premiere Pro.exe"], "Video editing", 42),
    tier2_profile("after-effects", "Adobe After Effects", Category::Creative, &["AfterFX.exe"], "Motion graphics", 41),
    tier2_profile("davinci-resolve", "DaVinci Resolve", Category::Creative, &["Resolve.exe"], "Video editing", 40),
    tier2_profile("autocad", "AutoCAD", Category::Creative, &["acad.exe"], "CAD drafting", 39),
    tier2_profile("sketchup", "SketchUp", Category::Creative, &["SketchUp.exe"], "3D modeling", 38),
    tier2_profile("revit", "Revit", Category::Creative, &["Revit.exe"], "BIM design", 37),
    tier2_profile("unreal-engine", "Unreal Engine", Category::Creative, &["UnrealEditor.exe"], "Game development", 36),
    tier2_profile("unity", "Unity", Category::Creative, &["Unity.exe"], "Game development", 35),
    tier2_profile("aseprite", "Aseprite", Category::Creative, &["Aseprite.exe"], "Pixel art", 34),
    tier2_profile("krita", "Krita", Category::Creative, &["krita.exe"], "Digital painting", 33),
    tier2_profile(
        "gimp",
        "GIMP",
        Category::Creative,
        &["gimp.exe", "gimp-2.10.exe", "gimp-3.0.exe"],
        "Editing images",
        32,
    ),
    tier2_profile("obs-studio", "OBS Studio", Category::Creative, &["obs64.exe"], "Streaming", 31),
    tier2_profile("fl-studio", "FL Studio", Category::Creative, &["FL64.exe", "FL.exe"], "Music production", 30),
    tier2_profile(
        "ableton-live",
        "Ableton Live",
        Category::Creative,
        &["Ableton Live 12 Suite.exe", "Ableton Live 11 Suite.exe"],
        "Music production",
        29,
    ),
    tier2_profile("audacity", "Audacity", Category::Creative, &["audacity.exe"], "Audio editing", 28),
    tier2_profile("obsidian", "Obsidian", Category::Other, &["Obsidian.exe"], "Writing", 25),
    tier2_profile("notion", "Notion", Category::Other, &["Notion.exe"], "Writing", 24),
    tier2_profile("microsoft-word", "Microsoft Word", Category::Other, &["WINWORD.EXE"], "Working on documents", 23),
    tier2_profile("microsoft-excel", "Microsoft Excel", Category::Other, &["EXCEL.EXE"], "Working on spreadsheets", 22),
    tier2_profile("microsoft-powerpoint", "Microsoft PowerPoint", Category::Other, &["POWERPNT.EXE"], "Working on slides", 21),
    tier2_profile("libreoffice", "LibreOffice", Category::Other, &["soffice.exe"], "Office suite", 20),
    tier2_profile("zen-browser", "Zen Browser", Category::Browser, &["zen.exe"], "Web browsing", 25),
    tier2_profile("arc", "Arc", Category::Browser, &["arc.exe"], "Web browsing", 24),
    tier2_profile("chrome", "Google Chrome", Category::Browser, &["chrome.exe"], "Web browsing", 23),
    tier2_profile("brave", "Brave", Category::Browser, &["brave.exe"], "Web browsing", 22),
    tier2_profile("firefox", "Firefox", Category::Browser, &["firefox.exe"], "Web browsing", 21),
    tier2_profile("microsoft-edge", "Microsoft Edge", Category::Browser, &["msedge.exe"], "Web browsing", 20),
    tier2_profile("vivaldi", "Vivaldi", Category::Browser, &["vivaldi.exe"], "Web browsing", 19),
    tier2_profile("opera", "Opera", Category::Browser, &["opera.exe"], "Web browsing", 18),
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

struct RegistryIndexes {
    exe_index: BTreeMap<String, Vec<usize>>,
    stem_index: BTreeMap<String, Vec<usize>>,
    package_family_indices: Vec<usize>,
    id_index: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Registry {
    profiles: Vec<ResolvedProfile>,
    auto_show_mode: AutoShowMode,
    smart_auto_include_browsers: bool,
    auto_show_overrides: BTreeMap<String, AutoShowVisibility>,
    /// Precomputed in `Registry::build`: lowercased exe name -> profile
    /// indices (ascending), so per-process classification never linear-scans
    /// every profile.
    exe_index: BTreeMap<String, Vec<usize>>,
    /// Stage-2 lookup: normalized stem key (full stem `stem_key` and the
    /// stripped `normalized_fallback_key` of each built-in process name) ->
    /// built-in profile indices.
    stem_index: BTreeMap<String, Vec<usize>>,
    /// Universal profiles with a package-family matcher, which may classify
    /// a process whose exe name differs from the rule's names.
    package_family_indices: Vec<usize>,
    /// Profile id -> index into `profiles` (first occurrence wins, matching
    /// the former linear `get` scan).
    id_index: BTreeMap<String, usize>,
}

impl Registry {
    pub fn build(config: &Config) -> Self {
        let auto_show_mode = config.auto_show_mode;
        let include_browsers = config.smart_auto_include_browsers;
        let mut profiles = Vec::new();
        for def in BUILTIN_PROFILES {
            let over = config.effective_override(def.id);
            let process_names: Vec<String> = def
                .process_names
                .iter()
                .map(|name| name.to_ascii_lowercase())
                .collect();
            let gate_allows = crate::auto_show::smart_gate_allows(
                include_browsers,
                &process_names,
                def.display_name,
                def.category,
                None,
            );
            // Artwork contract Tier1 (Portal key) -> Tier2 (CDN URL) ->
            // signal_neutral. Tier-2 is applied only when the owner has
            // made no artwork decision at all: any override image, a saved
            // clear (`artwork_configured`), or a custom icon URL wins, so
            // it is carried in `icon_url` (emitted first by `presence`)
            // rather than replacing the profile artwork.
            //
            // Tier-1 Portal keys belong to the built-in SIGNAL application
            // ID. With a custom application ID (global or per-profile), the
            // same mirrored PNGs in `assets/discord-icons/` are used via
            // jsDelivr so custom-ID users never get blank icons.
            let effective_app_id = config.discord_app_id_for(def.id);
            let custom_app_id =
                crate::icon::uses_custom_discord_app_id(effective_app_id.as_deref());
            let tier2_url = def.tier2_icon_id.map(crate::icon::tier2_icon_url);
            let tier1_fallback_url = if tier2_url.is_none() && custom_app_id {
                crate::icon::tier1_cdn_icon_url(def.recommended_artwork_key)
            } else {
                None
            };
            let builtin_cdn_url = tier2_url.clone().or(tier1_fallback_url);
            let user_artwork_decision = over.artwork_configured
                || over.artwork.large_image.is_some()
                || over.artwork.small_image.is_some();
            let icon_url = over.icon_url.clone().or_else(|| {
                if user_artwork_decision {
                    None
                } else {
                    builtin_cdn_url.clone()
                }
            });
            let recommended_artwork_key = Some(match &builtin_cdn_url {
                Some(url) => url.clone(),
                None => def.recommended_artwork_key.to_string(),
            });
            profiles.push(ResolvedProfile {
                id: def.id.to_string(),
                display_name: def.display_name.to_string(),
                category: def.category,
                process_names,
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
                enabled: crate::auto_show::resolve_builtin_enabled(
                    auto_show_mode,
                    config.auto_show_overrides.get(def.id).copied(),
                    over.enabled,
                    gate_allows,
                ),
                priority: over.priority.unwrap_or(def.default_priority),
                activity_label: def.activity_label.to_string(),
                discord_app_id: over.discord_app_id.clone(),
                details_template: over.details.clone(),
                state_template: over.state.clone(),
                show_session_timer: over.show_session_timer.unwrap_or(true),
                artwork: artwork_for_builtin(def, &over),
                icon_url,
                buttons: over.buttons.clone(),
                recommended_artwork_key,
                bridge_enabled: over.bridge_enabled,
                app_key: None,
                source: AppSource::Builtin,
                package_family: None,
                company: None,
            });
        }

        for custom in &config.custom_profiles {
            let gate_allows = crate::auto_show::smart_gate_allows(
                include_browsers,
                &custom
                    .process_names
                    .iter()
                    .map(|name| name.to_ascii_lowercase())
                    .collect::<Vec<_>>(),
                &custom.display_name,
                custom.category,
                None,
            );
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
                enabled: crate::auto_show::resolve_rule_enabled(
                    auto_show_mode,
                    config.auto_show_overrides.get(custom.id.as_str()).copied(),
                    custom.enabled,
                    gate_allows,
                ),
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
        // identity than a shared basename — unless the family/key/hint names
        // one of the known MSIX package families a built-in already owns
        // (`BUILTIN_MSIX_PACKAGE_FRAGMENTS`), in which case the universal
        // duplicates that built-in and is suppressed. Stage-2 channel/version
        // variants of an unconstrained built-in (e.g. `gimp-3.2.exe`,
        // `opencode-nightly.exe`) duplicate it the same way.
        let unconstrained_builtin_exes: BTreeSet<String> = BUILTIN_PROFILES
            .iter()
            .filter(|def| def.path_contains.is_empty() && def.exclude_path_contains.is_empty())
            .flat_map(|def| def.process_names.iter().map(|name| name.to_ascii_lowercase()))
            .collect();
        let unconstrained_builtin_stems: BTreeSet<String> = BUILTIN_PROFILES
            .iter()
            .filter(|def| def.path_contains.is_empty() && def.exclude_path_contains.is_empty())
            .flat_map(|def| {
                def.process_names.iter().flat_map(|name| {
                    let mut keys = vec![stem_key(name)];
                    if let Some(key) = normalized_fallback_key(name) {
                        keys.push(key);
                    }
                    keys
                })
            })
            .collect();

        for app in &config.universal_apps {
            let has_package_family = app
                .package_family
                .as_deref()
                .is_some_and(|family| !family.trim().is_empty());
            let names_builtin_msix_family = universal_names_builtin_msix_family(app);
            let duplicates_builtin = names_builtin_msix_family
                || (!has_package_family
                    && app.exe_names.iter().any(|name| {
                        let lower = name.to_ascii_lowercase();
                        unconstrained_builtin_exes.contains(&lower)
                            || normalized_fallback_key(&lower)
                                .is_some_and(|key| unconstrained_builtin_stems.contains(&key))
                    }));
            if duplicates_builtin {
                continue;
            }
            let gate_allows = crate::auto_show::smart_gate_allows(
                include_browsers,
                &app.exe_names,
                &app.display_name,
                app.category,
                app.package_family.as_deref(),
            );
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
                enabled: crate::auto_show::resolve_rule_enabled(
                    auto_show_mode,
                    config
                        .auto_show_overrides
                        .get(&app.profile_id())
                        .copied(),
                    app.enabled,
                    gate_allows,
                ),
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

        let indexes = Self::build_indexes(&profiles);
        let RegistryIndexes {
            exe_index,
            stem_index,
            package_family_indices,
            id_index,
        } = indexes;
        Self {
            profiles,
            auto_show_mode,
            smart_auto_include_browsers: include_browsers,
            auto_show_overrides: config.auto_show_overrides.clone(),
            exe_index,
            stem_index,
            package_family_indices,
            id_index,
        }
    }

    /// Precomputes the per-tick lookup maps from the resolved profiles so
    /// classification is a map lookup plus a handful of candidates instead of
    /// a linear scan over every profile for every observed process. Index
    /// lists stay in profile order, preserving Stage-1 tie-breaking.
    fn build_indexes(profiles: &[ResolvedProfile]) -> RegistryIndexes {
        let mut exe_index: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut stem_index: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut package_family_indices = Vec::new();
        let mut id_index: BTreeMap<String, usize> = BTreeMap::new();
        for (index, profile) in profiles.iter().enumerate() {
            id_index.entry(profile.id.clone()).or_insert(index);
            let mut seen_exes = BTreeSet::new();
            for name in &profile.process_names {
                let lower = name.to_ascii_lowercase();
                if seen_exes.insert(lower.clone()) {
                    exe_index.entry(lower).or_default().push(index);
                }
            }
            if profile.package_family.is_some() {
                package_family_indices.push(index);
            }
            if profile.source == AppSource::Builtin {
                let mut seen_stems = BTreeSet::new();
                for name in &profile.process_names {
                    let mut keys = vec![stem_key(name)];
                    if let Some(key) = normalized_fallback_key(name) {
                        keys.push(key);
                    }
                    for key in keys {
                        if seen_stems.insert(key.clone()) {
                            stem_index.entry(key).or_default().push(index);
                        }
                    }
                }
            }
        }
        RegistryIndexes {
            exe_index,
            stem_index,
            package_family_indices,
            id_index,
        }
    }

    /// Normalized Stage-2 stem keys owned by built-in profiles. Discovery
    /// uses these to open windowless/cloaked channel/version variants
    /// (`T3 Code Beta.exe`, `opencode-nightly.exe`, `gimp-3.2.exe`) whose
    /// exact names no profile lists.
    pub fn stage2_stems(&self) -> BTreeSet<String> {
        self.stem_index.keys().cloned().collect()
    }

    pub fn auto_show_mode(&self) -> AutoShowMode {
        self.auto_show_mode
    }

    pub fn smart_auto_include_browsers(&self) -> bool {
        self.smart_auto_include_browsers
    }

    /// The explicit Smart Auto decision recorded for a profile id or
    /// canonical app key, when one exists.
    pub fn auto_show_override(&self, key: &str) -> Option<AutoShowVisibility> {
        self.auto_show_overrides.get(key).copied()
    }

    /// Whether an observed running application with no configured rule may
    /// auto-show under the current policy. Always false in Manual mode.
    #[allow(clippy::too_many_arguments)]
    pub fn smart_running_enabled(
        &self,
        key: &str,
        exe_name: &str,
        display_name: &str,
        category: Category,
        package_family: Option<&str>,
        window_count: u32,
    ) -> bool {
        crate::auto_show::resolve_running_enabled(
            self.auto_show_mode,
            self.smart_auto_include_browsers,
            self.auto_show_overrides.get(key).copied(),
            exe_name,
            display_name,
            category,
            package_family,
            window_count,
        )
    }

    pub fn all(&self) -> &[ResolvedProfile] {
        &self.profiles
    }

    pub fn get(&self, id: &str) -> Option<&ResolvedProfile> {
        self.id_index
            .get(id)
            .and_then(|index| self.profiles.get(*index))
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

        // Stage-1 candidates come from the precomputed exe index plus the
        // package-family universals (which may match a different exe name).
        // Both lists are in profile order; the merge preserves the original
        // full-scan tie-breaking exactly.
        let mut candidate_set: BTreeSet<usize> = BTreeSet::new();
        if let Some(hits) = self.exe_index.get(&exe_name) {
            candidate_set.extend(hits.iter().copied());
        }
        candidate_set.extend(self.package_family_indices.iter().copied());
        for profile in candidate_set
            .iter()
            .filter_map(|index| self.profiles.get(*index))
        {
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

        if let Some((profile, _)) = best {
            return Some(profile);
        }
        self.classify_normalized_fallback(&exe_name, &exe_path)
    }

    /// Stage-2 normalized fallback (built-ins only), consulted only when
    /// Stage-1 exact matching found nothing. Real-world Windows builds
    /// drift by channel/version suffix (`T3 Code (Beta).exe`,
    /// `Ableton Live 13 Suite.exe`, `gimp-3.2.exe`); this strips trailing
    /// channel/version tokens and accepts a match only when exactly one
    /// built-in profile matches — ambiguity resolves to no match, never a
    /// guess. Exact matches always win because Stage 1 ran first.
    fn classify_normalized_fallback(
        &self,
        exe_name: &str,
        exe_path: &str,
    ) -> Option<&ResolvedProfile> {
        let candidate_key = normalized_fallback_key(exe_name)?;
        let mut matched: Vec<&ResolvedProfile> = Vec::new();
        // The stem index holds, per built-in, the same two keys the former
        // linear scan recomputed for every candidate name.
        let hits = self.stem_index.get(&candidate_key)?;
        for profile in hits.iter().filter_map(|index| self.profiles.get(*index)) {
            if profile.source != AppSource::Builtin {
                continue;
            }
            // Same path discipline as Stage 1: constraints and exclusions
            // still apply to the normalized candidate.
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
            if !profile.path_contains.is_empty()
                && !profile
                    .path_contains
                    .iter()
                    .any(|fragment| exe_path.contains(fragment))
            {
                continue;
            }
            matched.push(profile);
        }
        match matched.len() {
            1 => Some(matched[0]),
            _ => None,
        }
    }
}

/// Channel tokens dropped from the *end* of an exe stem by the Stage-2
/// normalized fallback. `insider`/`insiders` are deliberately absent: a
/// dedicated `vscode-insiders` built-in owns that channel, and stripping
/// them would collapse it into `vscode`. `gx` is likewise absent so
/// `opera_gx.exe` never collapses into `opera.exe`.
const CHANNEL_SUFFIX_TOKENS: &[&str] = &[
    "beta", "nightly", "canary", "preview", "dev", "alpha", "rc", "stable",
];

/// Edition tokens dropped only directly after a version token
/// (`Ableton Live 13 Suite` → `ableton-live`).
const EDITION_SUFFIX_TOKENS: &[&str] = &["suite", "edition", "plus"];

fn is_version_token(token: &str) -> bool {
    !token.is_empty()
        && token.chars().all(|c| c.is_ascii_digit() || c == '.')
        && token.chars().any(|c| c.is_ascii_digit())
}

/// Stem tokens of an exe name: lowercase, `.exe` stripped, split on runs of
/// non-ASCII-alphanumeric characters (`T3 Code (Beta).exe` → `[t3, code, beta]`).
fn stem_tokens(exe_name: &str) -> Vec<String> {
    let lower = exe_name.trim().to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(lower.as_str());
    stem.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .collect()
}

/// Full normalized stem key (no stripping), e.g. `Code - Insiders.exe` → `code-insiders`.
pub fn stem_key(exe_name: &str) -> String {
    stem_tokens(exe_name).join("-")
}

/// Normalized stem key after repeatedly dropping trailing channel/version
/// tokens. Returns `None` when nothing was stripped (Stage 2 must be a
/// strict fallback, never a second exact match) or nothing remains.
pub fn normalized_fallback_key(exe_name: &str) -> Option<String> {
    let mut tokens = stem_tokens(exe_name);
    let mut stripped_any = false;
    while tokens.len() > 1 {
        let last = tokens.last().expect("len checked above").as_str();
        let follows_version = tokens.len() >= 2 && is_version_token(&tokens[tokens.len() - 2]);
        if CHANNEL_SUFFIX_TOKENS.contains(&last)
            || is_version_token(last)
            || (EDITION_SUFFIX_TOKENS.contains(&last) && follows_version)
        {
            tokens.pop();
            stripped_any = true;
        } else {
            break;
        }
    }
    if stripped_any && !tokens.is_empty() {
        Some(tokens.join("-"))
    } else {
        None
    }
}

/// MSIX package-family fragments owned by built-in profiles: Codex Desktop
/// (`OpenAI.Codex_…`), Claude Desktop (`AnthropicPBC.Claude_…`), Hermes Agent
/// (`NousResearchInc.HermesAgent_…`) and Windows Terminal
/// (`Microsoft.WindowsTerminal_…`). A universal rule naming one of these
/// families duplicates the corresponding built-in even when it also carries
/// a package-family matcher.
const BUILTIN_MSIX_PACKAGE_FRAGMENTS: &[&str] = &[
    "openai.codex_",
    "anthropicpbc.claude_",
    "nousresearchinc.hermesagent_",
    "microsoft.windowsterminal_",
];

fn universal_names_builtin_msix_family(app: &crate::config::UniversalApp) -> bool {
    let surfaces = [
        app.key.as_str(),
        app.package_family.as_deref().unwrap_or(""),
        app.install_dir_hint.as_deref().unwrap_or(""),
    ];
    surfaces.iter().any(|surface| {
        let lower = surface.to_ascii_lowercase();
        BUILTIN_MSIX_PACKAGE_FRAGMENTS
            .iter()
            .any(|fragment| lower.contains(fragment))
    })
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
        assert_eq!(BUILTIN_PROFILES.len(), 65, "14 Tier-1 + 51 Tier-2 built-ins");
        assert_eq!(
            crate::model::BUILTIN_PROFILE_IDS.len(),
            BUILTIN_PROFILES.len(),
            "BUILTIN_PROFILE_IDS must list every built-in"
        );
        let mut ids = std::collections::BTreeSet::new();
        for def in BUILTIN_PROFILES {
            assert!(ids.insert(def.id), "duplicate id {}", def.id);
            assert!(crate::config::is_valid_profile_id(def.id));
            assert!(
                crate::model::BUILTIN_PROFILE_IDS.contains(&def.id),
                "BUILTIN_PROFILE_IDS is missing {}",
                def.id
            );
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
            // Tier contract: Tier-2 carries its own id and the neutral
            // fallback key; Tier-1 carries no Tier-2 id and a Portal key.
            match def.tier2_icon_id {
                Some(tier2_id) => {
                    assert_eq!(tier2_id, def.id, "Tier-2 id for {}", def.id);
                    assert_eq!(
                        def.recommended_artwork_key, "signal_neutral",
                        "Tier-2 fallback key for {}",
                        def.id
                    );
                    assert_eq!(
                        def.adapter,
                        AdapterKind::ProcessOnly,
                        "Tier-2 profiles are process-only: {}",
                        def.id
                    );
                    assert_eq!(def.capability, CapabilityLevel::L1, "Tier-2 level for {}", def.id);
                }
                None => {
                    // Tier-1 Portal key, or the neutral fallback for a
                    // profile with no verified Tier-2 PNG yet (both are
                    // valid asset keys, asserted above).
                    assert!(
                        def.recommended_artwork_key == "signal_neutral"
                            || crate::activity::valid_asset_key(def.recommended_artwork_key),
                        "non-Tier-2 artwork key for {}",
                        def.id
                    );
                }
            }
        }
        let listed: std::collections::BTreeSet<&str> =
            crate::model::BUILTIN_PROFILE_IDS.iter().copied().collect();
        assert_eq!(listed.len(), crate::model::BUILTIN_PROFILE_IDS.len(), "duplicate BUILTIN_PROFILE_IDS");
        assert_eq!(listed, ids, "BUILTIN_PROFILE_IDS and BUILTIN_PROFILES disagree");
    }

    #[test]
    fn builtin_exes_map_to_at_most_one_profile() {
        // Each executable name belongs to at most one built-in, except
        // `claude.exe`, whose two owners are disjoint by install path:
        // Claude Desktop requires the WindowsApps fragment that Claude
        // Code explicitly excludes.
        let mut by_exe: std::collections::BTreeMap<String, Vec<&ProfileDefinition>> =
            std::collections::BTreeMap::new();
        for def in BUILTIN_PROFILES {
            // One profile may list the same exe twice in different case
            // (OpenCode.exe / opencode.exe); count it once per profile.
            let unique_names: std::collections::BTreeSet<String> = def
                .process_names
                .iter()
                .map(|name| name.to_ascii_lowercase())
                .collect();
            for name in unique_names {
                by_exe.entry(name).or_default().push(def);
            }
        }
        for (exe, defs) in &by_exe {
            if exe == "claude.exe" {
                assert_eq!(defs.len(), 2, "claude.exe has exactly two owners");
                let ids: std::collections::BTreeSet<&str> =
                    defs.iter().map(|def| def.id).collect();
                assert_eq!(ids, ["claude-code", "claude-desktop"].into_iter().collect());
                let desktop = defs.iter().find(|def| def.id == "claude-desktop").unwrap();
                let code = defs.iter().find(|def| def.id == "claude-code").unwrap();
                assert!(
                    desktop
                        .path_contains
                        .iter()
                        .all(|fragment| code.exclude_path_contains.contains(fragment)),
                    "claude-desktop paths must be exactly what claude-code excludes"
                );
            } else {
                assert_eq!(
                    defs.len(),
                    1,
                    "{exe} maps to multiple profiles: {:?}",
                    defs.iter().map(|def| def.id).collect::<Vec<_>>()
                );
            }
        }

        // Disambiguation is observable through the classifier, including
        // the similarly named VS Code executables.
        let registry = Registry::build(&Config::default());
        let classify_id = |exe: &str, path: &str| {
            registry.classify(exe, path).map(|profile| profile.id.as_str())
        };
        assert_eq!(
            classify_id(
                "claude.exe",
                r"C:\Program Files\WindowsApps\AnthropicPBC.Claude_1.0.0.0_x64__abc\app\claude.exe"
            ),
            Some("claude-desktop")
        );
        assert_eq!(
            classify_id("claude.exe", r"C:\Users\user\.local\bin\claude.exe"),
            Some("claude-code")
        );
        assert_eq!(
            classify_id("Code.exe", r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code\Code.exe"),
            Some("vscode")
        );
        assert_eq!(
            classify_id(
                "Code - Insiders.exe",
                r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code Insiders\Code - Insiders.exe"
            ),
            Some("vscode-insiders")
        );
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
    fn opencode_cli_helper_is_not_classified_as_a_primary_profile() {
        let registry = Registry::build(&Config::default());
        assert!(
            registry
                .classify(
                    "opencode-cli.exe",
                    r"C:\Users\user\AppData\Roaming\rune-opencode.stable\cli\2.6.0-x64\opencode-cli.exe",
                )
                .is_none(),
            "opencode-cli.exe is a desktop service helper and must not anchor OpenCode sessions"
        );
        assert!(crate::identity::is_helper_process("opencode-cli.exe"));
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
    fn claude_desktop_and_claude_code_are_disambiguated_by_path() {
        let registry = Registry::build(&Config::default());
        // The WindowsApps MSIX executable is Claude Desktop, never Claude Code.
        assert_eq!(
            registry
                .classify(
                    "claude.exe",
                    r"C:\Program Files\WindowsApps\AnthropicPBC.Claude_6.28899.6.0_x64__fnn82j28hfe8t\app\claude.exe"
                )
                .map(|profile| profile.id.as_str()),
            Some("claude-desktop")
        );
        assert_eq!(
            registry
                .classify("claude.exe", r"C:\Users\<user>\.local\bin\claude.exe")
                .map(|profile| profile.id.as_str()),
            Some("claude-code")
        );
        // Both owners are path-constrained, so a pathless process matches neither.
        assert!(registry.classify("claude.exe", "").is_none());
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

        assert_eq!(registry.all().len(), 65);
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
    fn tier2_profiles_classify_their_executables() {
        let registry = Registry::build(&Config::default());
        for def in BUILTIN_PROFILES
            .iter()
            .filter(|def| def.tier2_icon_id.is_some())
        {
            for exe in def.process_names {
                let path = if def.id == "claude-desktop" {
                    r"C:\Program Files\WindowsApps\AnthropicPBC.Claude_1.0.0.0_x64__abc\app\claude.exe"
                        .to_string()
                } else {
                    format!(r"C:\Apps\{exe}")
                };
                assert_eq!(
                    registry.classify(exe, &path).map(|profile| profile.id.as_str()),
                    Some(def.id),
                    "{exe} for {}",
                    def.id
                );
            }
        }
    }

    #[test]
    fn tier1_resolution_returns_portal_key_unchanged() {
        let registry = Registry::build(&Config::default());
        for def in BUILTIN_PROFILES.iter().filter(|def| {
            def.tier2_icon_id.is_none() && def.recommended_artwork_key != "signal_neutral"
        }) {
            let profile = registry.get(def.id).unwrap();
            assert_eq!(
                profile.recommended_artwork_key.as_deref(),
                Some(def.recommended_artwork_key),
                "Tier-1 recommended key for {}",
                def.id
            );
            assert_eq!(profile.icon_url, None, "Tier-1 icon URL for {}", def.id);
            assert_eq!(
                profile.artwork.large_image.as_deref(),
                Some(def.recommended_artwork_key),
                "Tier-1 default artwork for {}",
                def.id
            );
            assert!(
                crate::icon::TIER1_CDN_ICON_KEYS.contains(&def.recommended_artwork_key),
                "Tier-1 key {} must have a mirrored CDN PNG for custom app IDs",
                def.recommended_artwork_key
            );
        }
    }

    #[test]
    fn tier1_custom_app_id_falls_back_to_cdn_urls() {
        let mut config = Config::default();
        config.discord.app_id = Some("123456789012345678".into());
        let registry = Registry::build(&config);
        for def in BUILTIN_PROFILES.iter().filter(|def| {
            def.tier2_icon_id.is_none() && def.recommended_artwork_key != "signal_neutral"
        }) {
            let expected_url = format!(
                "{}/{}.png",
                crate::icon::TIER2_ICON_BASE_URL,
                def.recommended_artwork_key
            );
            let profile = registry.get(def.id).unwrap();
            assert_eq!(
                profile.icon_url.as_deref(),
                Some(expected_url.as_str()),
                "custom-ID CDN icon_url for {}",
                def.id
            );
            assert_eq!(
                profile.recommended_artwork_key.as_deref(),
                Some(expected_url.as_str()),
                "custom-ID recommended key for {}",
                def.id
            );
            // The portal key remains the profile-artwork fallback.
            assert_eq!(
                profile.artwork.large_image.as_deref(),
                Some(def.recommended_artwork_key),
                "fallback artwork key for {}",
                def.id
            );
        }

        // An explicitly stored built-in ID is still the built-in identity.
        let mut explicit_builtin = Config::default();
        explicit_builtin.discord.app_id =
            Some(crate::config::DEFAULT_DISCORD_APPLICATION_ID.into());
        let builtin_registry = Registry::build(&explicit_builtin);
        let builtin_opencode = builtin_registry.get("opencode").unwrap();
        assert_eq!(builtin_opencode.icon_url, None);
        assert_eq!(
            builtin_opencode.recommended_artwork_key.as_deref(),
            Some("app_opencode")
        );

        // Neutral-only profiles use the mirrored signal_neutral PNG.
        let neutral_url = crate::icon::tier1_cdn_icon_url("signal_neutral").unwrap();
        let rustrover = registry.get("rustrover").unwrap();
        assert_eq!(rustrover.icon_url.as_deref(), Some(neutral_url.as_str()));
        assert_eq!(
            rustrover.recommended_artwork_key.as_deref(),
            Some(neutral_url.as_str())
        );
    }

    #[test]
    fn tier1_custom_app_id_respects_user_artwork_and_per_profile_overrides() {
        let mut config = Config::default();
        config.discord.app_id = Some("123456789012345678".into());
        config
            .profile_overrides
            .entry("opencode".into())
            .or_default()
            .artwork_configured = true;
        config
            .profile_overrides
            .entry("vscode".into())
            .or_default()
            .icon_url = Some("https://cdn.example.com/icons/vscode.png".into());
        let registry = Registry::build(&config);

        let cleared = registry.get("opencode").unwrap();
        assert_eq!(cleared.icon_url, None);
        assert_eq!(cleared.artwork.large_image, None);
        let explicit_url = registry.get("vscode").unwrap();
        assert_eq!(
            explicit_url.icon_url.as_deref(),
            Some("https://cdn.example.com/icons/vscode.png")
        );

        let mut per_profile = Config::default();
        per_profile
            .profile_overrides
            .entry("opencode".into())
            .or_default()
            .discord_app_id = Some("222222222222222222".into());
        let registry = Registry::build(&per_profile);
        let opencode = registry.get("opencode").unwrap();
        assert_eq!(
            opencode.icon_url.as_deref(),
            Some(crate::icon::tier1_cdn_icon_url("app_opencode").unwrap().as_str())
        );
        let vscode = registry.get("vscode").unwrap();
        assert_eq!(vscode.icon_url, None, "other profiles keep the built-in ID");
        assert_eq!(vscode.artwork.large_image.as_deref(), Some("app_vscode"));
    }

    #[test]
    fn builtin_smart_auto_classification_is_browser_only_for_browsers() {
        for def in BUILTIN_PROFILES {
            let exe_names: Vec<String> = def
                .process_names
                .iter()
                .map(|name| name.to_ascii_lowercase())
                .collect();
            let expected = if def.category == Category::Browser {
                Some(crate::auto_show::SmartBlock::Browser)
            } else {
                None
            };
            assert_eq!(
                crate::auto_show::smart_block_reason(
                    &exe_names,
                    def.display_name,
                    def.category,
                    None
                ),
                expected,
                "Smart Auto classification for {}",
                def.id
            );
        }
    }

    #[test]
    fn tier2_untouched_builtin_resolves_tier2_url_and_neutral_fallback() {
        let registry = Registry::build(&Config::default());
        for def in BUILTIN_PROFILES
            .iter()
            .filter(|def| def.tier2_icon_id.is_some())
        {
            let expected_url = format!(
                "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/{}.png",
                def.id
            );
            assert_eq!(
                crate::icon::tier2_icon_url(def.id),
                expected_url,
                "Tier-2 URL helper for {}",
                def.id
            );
            let profile = registry.get(def.id).unwrap();
            assert_eq!(
                profile.icon_url.as_deref(),
                Some(expected_url.as_str()),
                "untouched Tier-2 icon_url for {}",
                def.id
            );
            assert_eq!(
                profile.recommended_artwork_key.as_deref(),
                Some(expected_url.as_str()),
                "Tier-2 recommended key for {}",
                def.id
            );
            // Tier-3 fallback stays in the resolved artwork config.
            assert_eq!(
                profile.artwork.large_image.as_deref(),
                Some("signal_neutral"),
                "Tier-2 fallback artwork for {}",
                def.id
            );
            assert_eq!(
                profile.artwork.large_text.as_deref(),
                Some(profile.display_name.as_str()),
                "Tier-2 artwork tooltip for {}",
                def.id
            );
        }
    }

    #[test]
    fn tier2_png_coverage_is_exact_and_missing_ids_fall_back_to_neutral() {
        // `assets/discord-icons/manifest.json` (icon pipeline): 50 ids
        // have a verified 512x512 PNG (PNG packs first, then simple-icons
        // SVGs rasterized via resvg-py); only rustrover is absent from
        // every verified pack and must resolve to the clean
        // `signal_neutral` fallback, never a CDN URL that would 404.
        // Keep this list in sync with the manifest.
        const NEUTRAL_FALLBACK_IDS: &[&str] = &["rustrover"];
        let tier2_count = BUILTIN_PROFILES
            .iter()
            .filter(|def| def.tier2_icon_id.is_some())
            .count();
        assert_eq!(tier2_count, 50, "verified Tier-2 PNG coverage");
        let registry = Registry::build(&Config::default());
        for id in NEUTRAL_FALLBACK_IDS {
            let def = BUILTIN_PROFILES.iter().find(|def| def.id == *id).unwrap();
            assert_eq!(def.tier2_icon_id, None, "{id} must not claim a Tier-2 icon");
            assert_eq!(def.recommended_artwork_key, "signal_neutral", "{id}");
            let profile = registry.get(id).unwrap();
            assert_eq!(profile.icon_url, None, "{id} must not resolve a CDN URL");
            assert_eq!(
                profile.recommended_artwork_key.as_deref(),
                Some("signal_neutral"),
                "{id}"
            );
        }
        // Every other non-Tier-1 profile really is Tier-2 (no silent gaps).
        for def in BUILTIN_PROFILES.iter().filter(|def| {
            def.tier2_icon_id.is_none() && def.recommended_artwork_key == "signal_neutral"
        }) {
            assert!(
                NEUTRAL_FALLBACK_IDS.contains(&def.id),
                "unexpected neutral-fallback profile {}",
                def.id
            );
        }
    }

    #[test]
    fn tier2_user_artwork_decisions_win_over_the_cdn_url() {
        // A saved clear (`artwork_configured` with no image) must not leak
        // the Tier-2 URL into the resolved profile.
        let mut cleared = Config::default();
        cleared
            .profile_overrides
            .entry("zed".into())
            .or_default()
            .artwork_configured = true;
        let profile = Registry::build(&cleared).get("zed").unwrap().clone();
        assert_eq!(profile.icon_url, None, "cleared Tier-2 must not resolve a CDN icon");
        assert_eq!(profile.artwork.large_image, None);
        // The recommendation still describes the Tier-2 suggestion; the
        // published artwork (icon_url/artwork) is what the user cleared.
        assert_eq!(
            profile.recommended_artwork_key.as_deref(),
            Some(crate::icon::tier2_icon_url("zed").as_str())
        );

        // An explicit artwork key wins and suppresses the Tier-2 URL.
        let mut keyed = Config::default();
        keyed
            .profile_overrides
            .entry("zed".into())
            .or_default()
            .artwork
            .large_image = Some("owner_zed_key".into());
        let profile = Registry::build(&keyed).get("zed").unwrap().clone();
        assert_eq!(profile.icon_url, None);
        assert_eq!(profile.artwork.large_image.as_deref(), Some("owner_zed_key"));

        // A custom HTTPS icon URL wins over the Tier-2 URL.
        let mut custom = Config::default();
        custom
            .profile_overrides
            .entry("zed".into())
            .or_default()
            .icon_url = Some("https://cdn.example.com/icons/zed.png".into());
        let profile = Registry::build(&custom).get("zed").unwrap().clone();
        assert_eq!(
            profile.icon_url.as_deref(),
            Some("https://cdn.example.com/icons/zed.png")
        );
    }

    #[test]
    fn smart_mode_gates_every_builtin_browser_by_default() {
        let mut config = Config::default();
        config.auto_show_mode = crate::config::AutoShowMode::Smart;
        let browsers: Vec<&str> = BUILTIN_PROFILES
            .iter()
            .filter(|def| def.category == Category::Browser)
            .map(|def| def.id)
            .collect();
        assert_eq!(
            browsers,
            [
                "comet", "zen-browser", "arc", "chrome", "brave", "firefox", "microsoft-edge",
                "vivaldi", "opera"
            ],
            "every Browser-category built-in is gated, including Comet"
        );
        let registry = Registry::build(&config);
        for id in &browsers {
            assert!(
                !registry.get(id).unwrap().enabled,
                "{id} must resolve disabled in Smart mode by default"
            );
        }
        assert!(registry.get("opencode").unwrap().enabled);

        config.smart_auto_include_browsers = true;
        let registry = Registry::build(&config);
        for id in &browsers {
            assert!(
                registry.get(id).unwrap().enabled,
                "{id} must resolve enabled when browsers are included"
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

    #[test]
    fn manual_mode_keeps_v23_builtin_and_rule_defaults() {
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "exe:notepad.exe#microsoft-corporation".into(),
            display_name: "Notepad".into(),
            exe_names: vec!["notepad.exe".into()],
            company: Some("Microsoft Corporation".into()),
            enabled: false,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        // Untouched built-ins (including the Comet browser) stay enabled,
        // and untouched rules stay disabled: identical to v2.3.0.
        assert!(registry.get("comet").unwrap().enabled);
        assert!(registry.get("opencode").unwrap().enabled);
        let notepad = crate::identity::profile_id_for_key("exe:notepad.exe#microsoft-corporation");
        assert!(!registry.get(&notepad).unwrap().enabled);
        assert_eq!(registry.auto_show_mode(), crate::config::AutoShowMode::Manual);
    }

    #[test]
    fn smart_mode_gates_builtin_browsers_until_included_or_allowed() {
        let mut config = Config::default();
        config.auto_show_mode = crate::config::AutoShowMode::Smart;
        let registry = Registry::build(&config);
        assert!(
            !registry.get("comet").unwrap().enabled,
            "Comet is a browser and stays hidden in Smart Auto by default"
        );
        assert!(
            registry.get("opencode").unwrap().enabled,
            "regular built-ins auto-show in Smart mode"
        );

        config.smart_auto_include_browsers = true;
        let registry = Registry::build(&config);
        assert!(registry.get("comet").unwrap().enabled);

        // An explicit per-browser allow wins even with browsers excluded,
        // and an explicit mute wins even when they are included.
        config.smart_auto_include_browsers = false;
        config
            .set_auto_show_override("comet", Some(crate::config::AutoShowVisibility::Allow))
            .unwrap();
        let registry = Registry::build(&config);
        assert!(registry.get("comet").unwrap().enabled);

        config
            .set_auto_show_override("comet", Some(crate::config::AutoShowVisibility::Mute))
            .unwrap();
        config.smart_auto_include_browsers = true;
        let registry = Registry::build(&config);
        assert!(!registry.get("comet").unwrap().enabled);
    }

    #[test]
    fn smart_mode_untouched_rules_follow_the_gate_explicit_state_wins() {
        let mut config = Config::default();
        config.auto_show_mode = crate::config::AutoShowMode::Smart;
        let notepad = crate::config::UniversalApp {
            key: "exe:notepad.exe#microsoft-corporation".into(),
            display_name: "Notepad".into(),
            exe_names: vec!["notepad.exe".into()],
            company: Some("Microsoft Corporation".into()),
            enabled: false,
            ..Default::default()
        };
        // A non-built-in browser: chrome.exe is now a Tier-2 built-in, so a
        // universal rule for it would be shadowed by the built-in (as
        // intended) and could not exercise the rule gate.
        let browser = crate::config::UniversalApp {
            key: "exe:librewolf.exe#mozilla-corporation".into(),
            display_name: "LibreWolf".into(),
            exe_names: vec!["librewolf.exe".into()],
            company: Some("Mozilla Corporation".into()),
            category: Category::Browser,
            enabled: false,
            ..Default::default()
        };
        let bitwarden = crate::config::UniversalApp {
            key: "exe:bitwarden.exe#bitwarden-inc".into(),
            display_name: "Bitwarden".into(),
            exe_names: vec!["bitwarden.exe".into()],
            company: Some("Bitwarden Inc.".into()),
            enabled: false,
            ..Default::default()
        };
        config.universal_apps = vec![notepad, browser, bitwarden];
        let enabled_of = |config: &Config, key: &str| {
            let id = crate::identity::profile_id_for_key(key);
            Registry::build(config).get(&id).unwrap().enabled
        };
        assert!(
            enabled_of(&config, "exe:notepad.exe#microsoft-corporation"),
            "untouched regular rule auto-shows in Smart mode"
        );
        assert!(
            !enabled_of(&config, "exe:librewolf.exe#mozilla-corporation"),
            "untouched browser rule stays hidden by default"
        );
        assert!(
            !enabled_of(&config, "exe:bitwarden.exe#bitwarden-inc"),
            "sensitive rule stays hidden"
        );

        config.smart_auto_include_browsers = true;
        assert!(enabled_of(&config, "exe:librewolf.exe#mozilla-corporation"));
        assert!(!enabled_of(&config, "exe:bitwarden.exe#bitwarden-inc"));

        // Stored enabled and explicit overrides beat the gate.
        config.smart_auto_include_browsers = false;
        config.universal_apps[1].enabled = true;
        config
            .set_auto_show_override(
                &crate::identity::profile_id_for_key("exe:notepad.exe#microsoft-corporation"),
                Some(crate::config::AutoShowVisibility::Mute),
            )
            .unwrap();
        assert!(
            enabled_of(&config, "exe:librewolf.exe#mozilla-corporation"),
            "stored enabled browser rule stays shown"
        );
        assert!(
            !enabled_of(&config, "exe:notepad.exe#microsoft-corporation"),
            "explicit mute wins over the gate"
        );
    }

    #[test]
    fn t3_code_beta_exe_classifies_to_builtin_t3_code_profile() {
        // Regression: T3 Code (Beta) ships as `T3 Code (Beta).exe` (publisher
        // T3 Tools). It must match the built-in T3 Code profile — Agent
        // category, "AI coding agent" label, Tier-2 `t3-code.png` icon —
        // instead of falling through to an "Added app" rule with the generic
        // `signal_neutral` fallback.
        let registry = Registry::build(&Config::default());
        let expected_icon =
            "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/t3-code.png";
        for exe in ["T3 Code (Beta).exe", "T3 Code.exe"] {
            let path = r"C:\Users\user\AppData\Local\Programs\t3code\T3 Code (Beta).exe";
            let profile = registry
                .classify(exe, path)
                .unwrap_or_else(|| panic!("{exe} must classify to the built-in t3-code profile"));
            assert_eq!(profile.id, "t3-code");
            assert_eq!(profile.display_name, "T3 Code");
            assert_eq!(profile.category, Category::Agent);
            assert_eq!(profile.activity_label, "AI coding agent");
            assert!(profile.builtin);
            assert_eq!(profile.icon_url.as_deref(), Some(expected_icon));
            assert_eq!(profile.recommended_artwork_key.as_deref(), Some(expected_icon));
            assert_eq!(profile.artwork.large_image.as_deref(), Some("signal_neutral"));
        }
    }

    #[test]
    fn stage2_normalized_fallback_matches_channel_and_version_variants() {
        let registry = Registry::build(&Config::default());
        // Stage 2 fires only after exact matching fails: channel tokens
        // (beta, no parens) and version tokens are stripped and the
        // normalized stem must match exactly one built-in.
        let cases: &[(&str, &str)] = &[
            ("T3 Code Beta.exe", "t3-code"),
            ("T3 Code (Beta).exe", "t3-code"),
            ("Ableton Live 13 Suite.exe", "ableton-live"),
            ("gimp-3.2.exe", "gimp"),
        ];
        for (exe, expected_id) in cases {
            let path = format!(r"C:\Apps\{exe}");
            let profile = registry
                .classify(exe, &path)
                .unwrap_or_else(|| panic!("{exe} must classify to {expected_id}"));
            assert_eq!(profile.id, *expected_id, "{exe}");
            assert!(profile.builtin, "{exe}");
        }

        // Exact Stage 1 still wins for the dedicated Insiders profile:
        // `insiders` is never stripped into plain `code`.
        let insiders = registry
            .classify(
                "Code - Insiders.exe",
                r"C:\Users\user\AppData\Local\Programs\Microsoft VS Code Insiders\Code - Insiders.exe",
            )
            .unwrap();
        assert_eq!(insiders.id, "vscode-insiders");

        // `gx` is a distinct product (Opera GX), never stripped to Opera.
        assert!(
            registry
                .classify("opera_gx.exe", r"C:\Apps\Opera GX\opera_gx.exe")
                .is_none(),
            "opera_gx.exe must not collapse into opera"
        );
        // The Hermes agent-payload helper is not `Hermes Agent.exe`.
        assert!(
            registry
                .classify("hermes.exe", r"C:\Apps\hermes.exe")
                .is_none(),
            "hermes.exe helper must not match the hermes built-in"
        );
        // The shared `claude` stem is owned by two built-ins; Stage 2 keeps
        // the Stage-1 path discipline, so the MSIX path selects the desktop
        // profile and a plain path selects Claude Code. (The uniqueness
        // guard rejects a stem owned by several profiles only when path
        // rules cannot disambiguate.)
        assert_eq!(
            registry
                .classify(
                    "Claude Beta.exe",
                    r"C:\Program Files\WindowsApps\AnthropicPBC.Claude_1.0.0.0_x64__abc\app\Claude Beta.exe"
                )
                .map(|p| p.id.as_str()),
            Some("claude-desktop")
        );
        assert_eq!(
            registry
                .classify("Claude Beta.exe", r"C:\Apps\Claude Beta\Claude Beta.exe")
                .map(|p| p.id.as_str()),
            Some("claude-code")
        );
    }

    #[test]
    fn precomputed_indexes_match_profile_order_and_stage2_stems() {
        let registry = Registry::build(&Config::default());
        let index_of = |id: &str| {
            registry
                .all()
                .iter()
                .position(|profile| profile.id == id)
                .unwrap()
        };
        // Exact exe index: every built-in name resolves to its owning index.
        for def in BUILTIN_PROFILES {
            for name in def.process_names {
                let hits = &registry.exe_index[&name.to_ascii_lowercase()];
                assert!(
                    hits.contains(&index_of(def.id)),
                    "{name} index must contain {}",
                    def.id
                );
            }
        }
        // Stage-2 stem index: full stems and stripped keys both present, one
        // entry per owning profile (no duplicates from multi-name profiles).
        for (stem, id) in [
            ("gimp", "gimp"),
            ("gimp-3-0", "gimp"),
            ("t3-code", "t3-code"),
            ("opencode", "opencode"),
            ("ableton-live", "ableton-live"),
        ] {
            let hits = &registry.stem_index[stem];
            assert_eq!(
                hits.iter().filter(|index| **index == index_of(id)).count(),
                1,
                "stem {stem} must list {id} exactly once: {hits:?}"
            );
        }
        assert!(registry.stage2_stems().contains("gimp"));
        assert!(registry.stage2_stems().contains("opencode"));
        // `opera` is a genuine stem, but `opera_gx.exe` yields no fallback
        // key (asserted in the Stage-2 test), so it can never look it up.
        assert!(registry.stage2_stems().contains("opera"));
        assert!(!registry.stage2_stems().contains("opera-gx"));
        assert!(registry.stem_index["code-insiders"].contains(&index_of("vscode-insiders")));
        // id_index backs `get` for every profile.
        for profile in registry.all() {
            assert_eq!(registry.get(&profile.id).map(|p| p.id.as_str()), Some(profile.id.as_str()));
        }
        assert!(registry.get("no-such-profile").is_none());
    }

    #[test]
    fn universal_stage2_variant_of_unconstrained_builtin_is_suppressed() {
        for (key, exe, builtin_id) in [
            ("exe:gimp-3.2.exe", "gimp-3.2.exe", "gimp"),
            ("exe:opencode-nightly.exe", "opencode-nightly.exe", "opencode"),
            ("exe:t3-code-beta.exe", "T3 Code Beta.exe", "t3-code"),
        ] {
            let mut config = Config::default();
            config.universal_apps.push(crate::config::UniversalApp {
                key: key.into(),
                display_name: "Variant".into(),
                exe_names: vec![exe.into()],
                enabled: true,
                ..Default::default()
            });
            let registry = Registry::build(&config);
            assert!(
                registry
                    .all()
                    .iter()
                    .all(|profile| profile.source != crate::identity::AppSource::Universal),
                "{exe} universal must be suppressed as a Stage-2 duplicate"
            );
            let matched = registry
                .classify(exe, &format!(r"C:\Apps\{exe}"))
                .unwrap_or_else(|| panic!("{exe} must classify to {builtin_id}"));
            assert_eq!(matched.id, builtin_id);
            assert!(matched.builtin);
        }

        // A Stage-2 variant of a *constrained* built-in is not suppressed by
        // the unconstrained rule: path discipline still decides ownership.
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "exe:claude-beta.exe".into(),
            display_name: "Claude Beta Variant".into(),
            exe_names: vec!["Claude Beta.exe".into()],
            company: Some("Anthropic".into()),
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        assert!(
            registry
                .all()
                .iter()
                .any(|profile| profile.source == crate::identity::AppSource::Universal),
            "constrained built-ins are outside the Stage-2 suppression rule"
        );
    }

    #[test]
    fn universal_naming_a_builtin_msix_family_is_suppressed() {
        for (key, package_family, hint) in [
            (
                "pkg:openai.codex_2p2nqsd0c76g0",
                Some("openai.codex_2p2nqsd0c76g0"),
                None,
            ),
            (
                "pkg:anthropicpbc.claude_fnn82j28hfe8t",
                Some("anthropicpbc.claude_fnn82j28hfe8t"),
                None,
            ),
            (
                "pkg:nousresearchinc.hermesagent_sznbd6dv1j3v4",
                Some("nousresearchinc.hermesagent_sznbd6dv1j3v4"),
                None,
            ),
            (
                "pkg:microsoft.windowsterminal_8wekyb3d8bbwe",
                Some("microsoft.windowsterminal_8wekyb3d8bbwe"),
                None,
            ),
            // Key-only and hint-only surfaces suppress too.
            ("pkg:openai.codex_whatever", None, None),
            (
                "exe:chatgpt.exe",
                None,
                Some(r"C:\Program Files\WindowsApps\OpenAI.Codex_1.0.0.0_x64__abc\app"),
            ),
        ] {
            let mut config = Config::default();
            config.universal_apps.push(crate::config::UniversalApp {
                key: key.into(),
                display_name: "Packaged".into(),
                exe_names: vec!["ChatGPT.exe".into()],
                package_family: package_family.map(str::to_string),
                install_dir_hint: hint.map(str::to_string),
                enabled: true,
                ..Default::default()
            });
            let registry = Registry::build(&config);
            assert!(
                registry
                    .all()
                    .iter()
                    .all(|profile| profile.source != crate::identity::AppSource::Universal),
                "{key} must be suppressed as a built-in MSIX duplicate"
            );
        }

        // An unrelated package family sharing a built-in exe name stays
        // distinct (existing exemption), as does a plain constrained rule.
        let mut config = Config::default();
        config.universal_apps.push(crate::config::UniversalApp {
            key: "pkg:acme.chatgpt_abc123".into(),
            display_name: "Acme Packaged".into(),
            exe_names: vec!["ChatGPT.exe".into()],
            package_family: Some("acme.chatgpt_abc123".into()),
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        assert!(registry
            .all()
            .iter()
            .any(|profile| profile.source == crate::identity::AppSource::Universal));
    }

}
