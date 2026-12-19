//! End-to-end integration tests for rich-context wiring in `build_presence`.
//!
//! Each case drives a real built-in profile through `build_presence` with a
//! captured window title and asserts the published activity text and the
//! available capability level. Privacy is the contract under test:
//!
//! * rich context off (the default) is byte-identical to the v2.5 build;
//! * the granular project/file/activity toggles gate every emitted field;
//! * secret files, chat titles, prompt sentences, and private or banking
//!   browser tabs never leak title text;
//! * verified L3 bridge metadata keeps its capability level and its state
//!   line even when L2 rich context is active;
//! * explicit user templates win over rich defaults, with `{project}` and
//!   `{file}` collapsing cleanly when their data is gated off.
//!
//! Run with:
//! `cargo test -p signal-core --test context_presence_integration`

use signal_core::bridge::{AgentState, BridgeMetadata, ReasoningLevel};
use signal_core::config::{ArtworkConfig, Config, PrivacyConfig, DEFAULT_DISCORD_APPLICATION_ID};
use signal_core::model::{CapabilityLevel, SelectionSource};
use signal_core::presence::{build_presence, BuildInput, PresenceBuild};
use signal_core::registry::{Registry, ResolvedProfile};

const NOW_MS: i64 = 1_800_000_000_000;
const SESSION_START_MS: i64 = 1_790_000_000_000;
const TOKEN: &str = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";

fn rich(project: bool, file: bool, activity: bool) -> PrivacyConfig {
    PrivacyConfig {
        rich_context_enabled: true,
        show_project_name: project,
        show_file_name: file,
        show_activity_detail: activity,
        ..Default::default()
    }
}

fn full() -> PrivacyConfig {
    rich(true, true, true)
}

fn profile(id: &str) -> ResolvedProfile {
    Registry::build(&Config::default())
        .get(id)
        .unwrap_or_else(|| panic!("built-in profile {id}"))
        .clone()
}

fn profile_with_templates(id: &str, details: Option<&str>, state: Option<&str>) -> ResolvedProfile {
    let mut config = Config::default();
    let over = config.profile_overrides.entry(id.to_string()).or_default();
    over.details = details.map(str::to_string);
    over.state = state.map(str::to_string);
    Registry::build(&config)
        .get(id)
        .unwrap_or_else(|| panic!("built-in profile {id}"))
        .clone()
}

fn build_with_metadata(
    profile: &ResolvedProfile,
    privacy: &PrivacyConfig,
    window_title: Option<&str>,
    metadata: Option<&BridgeMetadata>,
) -> PresenceBuild {
    let neutral = ArtworkConfig::default();
    build_presence(BuildInput {
        profile,
        session_start_ms: SESSION_START_MS,
        metadata,
        privacy,
        discord_app_id: Some(DEFAULT_DISCORD_APPLICATION_ID.to_string()),
        neutral_artwork: &neutral,
        allow_dynamic_name: true,
        source: SelectionSource::Foreground,
        now_ms: NOW_MS,
        window_title,
    })
    .expect("build_presence should succeed")
}

fn build(
    profile: &ResolvedProfile,
    privacy: &PrivacyConfig,
    window_title: Option<&str>,
) -> PresenceBuild {
    build_with_metadata(profile, privacy, window_title, None)
}

fn bridge_metadata() -> BridgeMetadata {
    BridgeMetadata {
        adapter: "opencode".to_string(),
        updated_at_ms: NOW_MS,
        model: Some("GPT-5.2".to_string()),
        reasoning: Some(ReasoningLevel::High),
        state: Some(AgentState::Working),
        session_id: Some("session-1".to_string()),
    }
}

fn details(build: &PresenceBuild) -> &str {
    build
        .snapshot
        .activity
        .details
        .as_deref()
        .expect("details is always present")
}

fn state(build: &PresenceBuild) -> Option<&str> {
    build.snapshot.activity.state.as_deref()
}

/// Everything a viewer of the streamed payload could see, for leak checks.
fn published_text(build: &PresenceBuild) -> String {
    let activity = &build.snapshot.activity;
    [
        activity.name.as_deref(),
        activity.details.as_deref(),
        activity.state.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" | ")
}

fn assert_no_leak(build: &PresenceBuild, needle: &str) {
    assert!(
        !published_text(build).contains(needle),
        "leaked {needle:?} in {:?}",
        published_text(build)
    );
}

// ---------------------------------------------------------------------------
// Master switch and gates: default-off behavior is identical to v2.5.
// ---------------------------------------------------------------------------

#[test]
fn default_off_completely_ignores_window_title_and_stays_l1() {
    let profile = profile("vscode");
    let title = Some("main.rs - SIGNAL - Visual Studio Code");

    let with_title = build(&profile, &PrivacyConfig::default(), title);
    let without_title = build(&profile, &PrivacyConfig::default(), None);

    assert_eq!(with_title.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&with_title), "Code editor");
    assert_eq!(state(&with_title), None);
    assert_no_leak(&with_title, "main.rs");
    assert_no_leak(&with_title, "SIGNAL");
    assert_eq!(
        with_title.snapshot.activity, without_title.snapshot.activity,
        "a title must not change anything while rich context is off"
    );
}

#[test]
fn granular_flags_without_the_master_switch_stay_l1() {
    let profile = profile("vscode");
    // `to_context_privacy` is fail-closed while the master switch is off,
    // even when every granular flag is stored as enabled.
    let privacy = PrivacyConfig {
        rich_context_enabled: false,
        show_project_name: true,
        show_file_name: true,
        show_activity_detail: true,
        ..Default::default()
    };
    let output = build(
        &profile,
        &privacy,
        Some("main.rs - SIGNAL - Visual Studio Code"),
    );
    assert_eq!(output.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&output), "Code editor");
    assert_eq!(state(&output), None);
}

#[test]
fn rich_enabled_without_any_granular_flag_or_title_stays_v25() {
    let profile = profile("vscode");

    let no_flags = build(
        &profile,
        &rich(false, false, false),
        Some("main.rs - SIGNAL - Visual Studio Code"),
    );
    assert_eq!(no_flags.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&no_flags), "Code editor");
    assert_eq!(state(&no_flags), None);

    let no_title = build(&profile, &full(), None);
    assert_eq!(no_title.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&no_title), "Code editor");
    assert_eq!(state(&no_title), None);
}

// ---------------------------------------------------------------------------
// VS Code family.
// ---------------------------------------------------------------------------

#[test]
fn vscode_full_rich_context_upgrades_l1_to_l2() {
    let output = build(
        &profile("vscode"),
        &full(),
        Some("main.rs - SIGNAL - Visual Studio Code"),
    );
    assert_eq!(output.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&output), "Editing main.rs");
    assert_eq!(state(&output), Some("Workspace: SIGNAL"));
}

#[test]
fn vscode_granular_toggles_gate_project_file_and_activity() {
    let profile = profile("vscode");
    let title = Some("\u{25CF} main.rs - SIGNAL - SSH: devbox - Visual Studio Code");

    // Project only: the workspace shows, the file and remote kind do not.
    let project_only = build(&profile, &rich(true, false, false), title);
    assert_eq!(project_only.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&project_only), "Working in SIGNAL");
    assert_eq!(state(&project_only), None);
    assert_no_leak(&project_only, "main.rs");

    // File only: the file shows, the workspace does not.
    let file_only = build(&profile, &rich(false, true, false), title);
    assert_eq!(file_only.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&file_only), "Editing main.rs");
    assert_eq!(state(&file_only), None);
    assert_no_leak(&file_only, "SIGNAL");

    // Project + file without activity detail: no remote kind, no dirty text.
    let no_activity = build(&profile, &rich(true, true, false), title);
    assert_eq!(details(&no_activity), "Editing main.rs");
    assert_eq!(state(&no_activity), Some("Workspace: SIGNAL"));
    assert_no_leak(&no_activity, "SSH");
    assert_no_leak(&no_activity, "devbox");
    assert_no_leak(&no_activity, "Unsaved");

    // Activity detail additionally surfaces the generic remote kind, never
    // the host or distro name.
    let clean = Some("main.rs - SIGNAL - SSH: devbox.internal - Visual Studio Code");
    let with_activity = build(&profile, &rich(true, true, true), clean);
    assert_eq!(with_activity.available_capability, CapabilityLevel::L2);
    assert_no_leak(&with_activity, "devbox");
    assert_no_leak(&with_activity, "internal");

    // Activity-only on a clean title has nothing safe to emit: stays L1.
    let activity_only = build(
        &profile,
        &rich(false, false, true),
        Some("main.rs - SIGNAL - Visual Studio Code"),
    );
    assert_eq!(activity_only.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&activity_only), "Code editor");
    assert_eq!(state(&activity_only), None);
    assert_no_leak(&activity_only, "main.rs");
    assert_no_leak(&activity_only, "SIGNAL");
}

// ---------------------------------------------------------------------------
// JetBrains family.
// ---------------------------------------------------------------------------

#[test]
fn jetbrains_full_rich_context_upgrades_to_l2() {
    let output = build(
        &profile("intellij-idea"),
        &full(),
        Some("myproj \u{2013} App.kt"),
    );
    assert_eq!(output.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&output), "Editing App.kt");
    assert_eq!(state(&output), Some("Project: myproj"));
}

#[test]
fn jetbrains_granular_toggles_gate_project_file_and_activity() {
    let profile = profile("intellij-idea");
    let title = Some("myproj \u{2013} App.kt");

    let project_only = build(&profile, &rich(true, false, false), title);
    assert_eq!(project_only.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&project_only), "Working on myproj");
    assert_no_leak(&project_only, "App.kt");

    let file_only = build(&profile, &rich(false, true, false), title);
    assert_eq!(file_only.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&file_only), "Editing App.kt");
    assert_eq!(state(&file_only), None);
    assert_no_leak(&file_only, "myproj");

    // Activity-only emits the generic verb with no names and stays L1.
    let activity_only = build(&profile, &rich(false, false, true), title);
    assert_eq!(activity_only.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&activity_only), "Editing");
    assert_no_leak(&activity_only, "myproj");
    assert_no_leak(&activity_only, "App.kt");
}

// ---------------------------------------------------------------------------
// Blender. The extractor emits project/file/activity without a details
// suggestion, so the presence builder synthesizes the details line from
// those gated fields.
// ---------------------------------------------------------------------------

#[test]
fn blender_full_rich_context_upgrades_to_l2_and_shows_the_file() {
    let output = build(
        &profile("blender"),
        &full(),
        Some(r"Blender [C:\Users\alice\Projects\scene.blend]"),
    );
    assert_eq!(output.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&output), "Editing scene.blend");
    assert_eq!(state(&output), None);
    assert_no_leak(&output, "alice");
    assert_no_leak(&output, "Projects");
}

#[test]
fn blender_granular_toggles_gate_project_file_and_activity() {
    let profile = profile("blender");
    let clean = Some("scene.blend - Blender 4.3");
    let dirty = Some("*scene.blend - Blender 4.3");

    let project_only = build(&profile, &rich(true, false, false), dirty);
    assert_eq!(project_only.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&project_only), "Working in scene");
    assert_no_leak(&project_only, "scene.blend");
    assert_no_leak(&project_only, "Unsaved");

    let file_only = build(&profile, &rich(false, true, false), clean);
    assert_eq!(file_only.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&file_only), "Editing scene.blend");

    // Activity-only on a clean file emits nothing: stays at the label.
    let activity_only = build(&profile, &rich(false, false, true), clean);
    assert_eq!(activity_only.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&activity_only), "3D modeling");
    assert_no_leak(&activity_only, "scene");

    // Activity-only on a dirty file surfaces only the generic unsaved text.
    let dirty_activity = build(&profile, &rich(false, false, true), dirty);
    assert_eq!(dirty_activity.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&dirty_activity), "Unsaved scene");
    assert_no_leak(&dirty_activity, "scene.blend");

    // A render window is generic activity detail, never a project or path.
    let render = build(&profile, &full(), Some("Blender Render (Frame 42)"));
    assert_eq!(render.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&render), "Rendering");
    assert_no_leak(&render, "Frame");
}

// ---------------------------------------------------------------------------
// Creative suites (Figma document, Photoshop file, Premiere stem).
// ---------------------------------------------------------------------------

#[test]
fn creative_suites_full_rich_context_upgrades_to_l2() {
    let figma = build(
        &profile("figma"),
        &full(),
        Some("Website Redesign \u{2013} Figma"),
    );
    assert_eq!(figma.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&figma), "Working on Website Redesign");

    let photoshop = build(
        &profile("photoshop"),
        &full(),
        Some("poster.psd @ 100% (RGB/8)*"),
    );
    assert_eq!(photoshop.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&photoshop), "Editing poster.psd");
    assert_no_leak(&photoshop, "RGB");
    assert_no_leak(&photoshop, "100%");

    let premiere = build(
        &profile("premiere-pro"),
        &full(),
        Some(r"Adobe Premiere Pro 2025 - C:\path\to\edit.prproj *"),
    );
    assert_eq!(premiere.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&premiere), "Editing edit.prproj");
    assert_eq!(state(&premiere), Some("Project: edit"));
    assert_no_leak(&premiere, r"C:\path");
}

#[test]
fn creative_suites_granular_toggles_gate_project_and_file() {
    // Figma documents are project-gated.
    let figma_profile = profile("figma");
    let figma_title = Some("Website Redesign \u{2013} Figma");
    let figma_project = build(&figma_profile, &rich(true, false, false), figma_title);
    assert_eq!(figma_project.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&figma_project), "Working on Website Redesign");

    let figma_file_only = build(&figma_profile, &rich(false, true, false), figma_title);
    assert_eq!(figma_file_only.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&figma_file_only), "Product design");
    assert_no_leak(&figma_file_only, "Website Redesign");

    // Photoshop documents are file-gated: project-only reveals nothing.
    let ps_profile = profile("photoshop");
    let ps_title = Some("poster.psd @ 100% (RGB/8)*");
    let ps_file = build(&ps_profile, &rich(false, true, false), ps_title);
    assert_eq!(ps_file.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&ps_file), "Editing poster.psd");

    let ps_project_only = build(&ps_profile, &rich(true, false, false), ps_title);
    assert_eq!(ps_project_only.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&ps_project_only), "Editing images");
    assert_no_leak(&ps_project_only, "poster.psd");
}

// ---------------------------------------------------------------------------
// AI coding agents: structured workspaces only, chat/prompt text never.
// ---------------------------------------------------------------------------

#[test]
fn ai_agent_structured_workspace_upgrades_to_l2_when_project_allowed() {
    let profile = profile("opencode");

    let project_only = build(
        &profile,
        &rich(true, false, false),
        Some("OpenCode - signal"),
    );
    assert_eq!(project_only.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&project_only), "Working in signal");
    assert_eq!(state(&project_only), None);

    // The same workspace is invisible without the project toggle.
    let suppressed = build(
        &profile,
        &rich(false, true, true),
        Some("OpenCode - signal"),
    );
    assert_eq!(suppressed.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&suppressed), "AI coding session");
    assert_no_leak(&suppressed, "signal");

    // File permission alone never invents a file for agents.
    let file_only = build(
        &profile,
        &rich(false, true, false),
        Some("OpenCode - signal"),
    );
    assert_eq!(file_only.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&file_only), "AI coding agent");
    assert_no_leak(&file_only, "signal");
}

#[test]
fn ai_agent_prompt_sentences_and_claude_chat_titles_never_leak() {
    // An OpenCode prompt sentence is not a workspace, even fully enabled.
    let prompt = build(
        &profile("opencode"),
        &full(),
        Some("OpenCode - How do I fix my AWS secret key?"),
    );
    assert_eq!(prompt.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&prompt), "AI coding session");
    assert_no_leak(&prompt, "AWS");
    assert_no_leak(&prompt, "secret");
    assert_no_leak(&prompt, "How do I fix");

    // Claude Desktop titles are conversation summaries: always stripped,
    // even a structured-looking `Claude - <name>` title.
    let claude_profile = profile("claude-desktop");
    for title in [
        "How do I fix my AWS secret key?",
        "Refactor auth middleware for alice@corp.com",
        "Claude - backend-api",
    ] {
        let output = build(&claude_profile, &full(), Some(title));
        assert_eq!(output.available_capability, CapabilityLevel::L1, "{title}");
        assert_eq!(details(&output), "AI chat session", "{title}");
        assert_eq!(state(&output), None, "{title}");
        assert_no_leak(&output, "AWS");
        assert_no_leak(&output, "alice");
        assert_no_leak(&output, "backend-api");
        assert_no_leak(&output, "Refactor");
    }

    // Project-only permission on Claude Desktop emits nothing at all.
    let claude_project_only = build(
        &claude_profile,
        &rich(true, false, false),
        Some("Claude - backend-api"),
    );
    assert_eq!(
        claude_project_only.available_capability,
        CapabilityLevel::L1
    );
    assert_eq!(details(&claude_project_only), "AI chat");
    assert_no_leak(&claude_project_only, "backend-api");
}

// ---------------------------------------------------------------------------
// Developer browsers: GitHub slugs, localhost ports, docs; nothing else.
// ---------------------------------------------------------------------------

#[test]
fn dev_browser_github_and_localhost_gate_project_and_port() {
    let chrome = profile("chrome");

    let github_full = build(
        &chrome,
        &full(),
        Some("Fix parser bug · rust-lang/rust · GitHub - Google Chrome"),
    );
    assert_eq!(github_full.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&github_full), "Working in rust-lang/rust");
    assert_no_leak(&github_full, "Fix parser");

    // Without the project toggle the slug disappears but the generic
    // GitHub activity remains.
    let github_no_project = build(
        &chrome,
        &rich(false, true, true),
        Some("rust-lang/rust - Google Chrome"),
    );
    assert_eq!(details(&github_no_project), "Browsing GitHub");
    assert_no_leak(&github_no_project, "rust-lang/rust");

    let localhost_full = build(
        &chrome,
        &full(),
        Some("localhost:3000/admin?token=supersecrettokenvalue - Google Chrome"),
    );
    assert_eq!(localhost_full.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&localhost_full), "Localhost :3000");
    assert_no_leak(&localhost_full, "admin");
    assert_no_leak(&localhost_full, "supersecrettokenvalue");

    // Without activity detail the port is never emitted.
    let localhost_no_activity = build(
        &chrome,
        &rich(true, true, false),
        Some("localhost:3000 - Google Chrome"),
    );
    assert_eq!(details(&localhost_no_activity), "Local development");
    assert_no_leak(&localhost_no_activity, "3000");
}

#[test]
fn dev_browser_private_and_banking_tabs_fall_back_to_l1_defaults() {
    let chrome = profile("chrome");

    for title in [
        "rust-lang/rust - Incognito - Google Chrome",
        "Sign in - Chase Bank - Google Chrome",
        "Account Overview - Wells Fargo - Google Chrome",
        "Inbox (2) - Gmail - Google Chrome",
    ] {
        let output = build(&chrome, &full(), Some(title));
        assert_eq!(output.available_capability, CapabilityLevel::L1, "{title}");
        assert_eq!(details(&output), "Web browsing", "{title}");
        assert_eq!(state(&output), None, "{title}");
    }
    let incognito = build(
        &chrome,
        &full(),
        Some("rust-lang/rust - Incognito - Google Chrome"),
    );
    assert_no_leak(&incognito, "rust-lang");
    assert_no_leak(&incognito, "Incognito");

    let banking = build(
        &chrome,
        &full(),
        Some("Sign in - Chase Bank - Google Chrome"),
    );
    assert_no_leak(&banking, "Chase");
}

// ---------------------------------------------------------------------------
// Secret files fall back safely with zero leakage.
// ---------------------------------------------------------------------------

#[test]
fn secret_files_never_leak_through_rich_context() {
    // VS Code: `.env` is suppressed; the clean workspace may still show.
    let env = build(
        &profile("vscode"),
        &full(),
        Some(".env.local - SIGNAL - Visual Studio Code"),
    );
    assert_eq!(details(&env), "Working in SIGNAL");
    assert_no_leak(&env, ".env");

    // Photoshop: a token-shaped `.psd` name yields generic L1 text only.
    let token_title = format!("{TOKEN}.psd @ 100% (RGB/8)");
    let token_psd = build(&profile("photoshop"), &full(), Some(&token_title));
    assert_eq!(token_psd.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&token_psd), "Editing images");
    assert_no_leak(&token_psd, &TOKEN[..24]);
    assert_no_leak(&token_psd, ".psd");

    // Blender: a token stem blocks the whole context back to L1 defaults.
    let token_blend = format!("{TOKEN}.blend - Blender 4.3");
    let blend = build(&profile("blender"), &full(), Some(&token_blend));
    assert_eq!(blend.available_capability, CapabilityLevel::L1);
    assert_eq!(details(&blend), "3D modeling");
    assert_no_leak(&blend, &TOKEN[..24]);

    // Full paths in file slots collapse to basenames; directories never show.
    let path = build(
        &profile("vscode"),
        &full(),
        Some(r"C:\Users\alice\dev\main.rs - SIGNAL - Visual Studio Code"),
    );
    assert_eq!(details(&path), "Editing main.rs");
    assert_no_leak(&path, "alice");
    assert_no_leak(&path, r"C:\");
}

// ---------------------------------------------------------------------------
// Bridge (L3) precedence over rich context (L2).
// ---------------------------------------------------------------------------

#[test]
fn l3_bridge_metadata_keeps_capability_and_state_over_rich_context() {
    let profile = profile("vscode");
    let privacy = PrivacyConfig {
        show_reasoning: true,
        show_task_state: true,
        ..full()
    };
    let metadata = bridge_metadata();
    let output = build_with_metadata(
        &profile,
        &privacy,
        Some("main.rs - SIGNAL - Visual Studio Code"),
        Some(&metadata),
    );

    // Rich details may still enrich the details line...
    assert_eq!(details(&output), "Editing main.rs");
    // ...but verified bridge extras own the state line and the level.
    assert_eq!(output.available_capability, CapabilityLevel::L3);
    assert!(output.metadata_used);
    assert_eq!(state(&output), Some("GPT-5.2 · High reasoning · Working"));
    assert_no_leak(&output, "Workspace: SIGNAL");
}

#[test]
fn rich_state_fills_only_when_bridge_extras_are_empty() {
    let profile = profile("vscode");
    // Bridge metadata is present (so the level stays L3) but every visible
    // bridge toggle is off, leaving no extras for the state line.
    let privacy = PrivacyConfig {
        show_model_names: false,
        show_reasoning: false,
        show_task_state: false,
        ..full()
    };
    let metadata = bridge_metadata();
    let output = build_with_metadata(
        &profile,
        &privacy,
        Some("main.rs - SIGNAL - Visual Studio Code"),
        Some(&metadata),
    );
    assert_eq!(output.available_capability, CapabilityLevel::L3);
    assert_eq!(state(&output), Some("Workspace: SIGNAL"));
    assert_no_leak(&output, "GPT-5.2");
}

#[test]
fn bridge_master_switch_off_lets_rich_context_upgrades_through() {
    let profile = profile("vscode");
    let privacy = PrivacyConfig {
        allow_bridge_metadata: false,
        ..full()
    };
    let metadata = bridge_metadata();
    let output = build_with_metadata(
        &profile,
        &privacy,
        Some("main.rs - SIGNAL - Visual Studio Code"),
        Some(&metadata),
    );
    assert!(!output.metadata_used);
    assert_eq!(output.available_capability, CapabilityLevel::L2);
    assert_eq!(details(&output), "Editing main.rs");
    assert_eq!(state(&output), Some("Workspace: SIGNAL"));
}

// ---------------------------------------------------------------------------
// Custom templates: always win over rich defaults; tokens collapse cleanly.
// ---------------------------------------------------------------------------

#[test]
fn custom_templates_win_over_rich_defaults() {
    let profile = profile_with_templates(
        "vscode",
        Some("{project} in {app}"),
        Some("{file} · {model}"),
    );
    let metadata = bridge_metadata();
    let output = build_with_metadata(
        &profile,
        &full(),
        Some("main.rs - SIGNAL - Visual Studio Code"),
        Some(&metadata),
    );

    assert_eq!(details(&output), "SIGNAL in Visual Studio Code");
    // `expand_template` collapses the separator around tokens to a space,
    // matching the established v2.5 template behavior.
    assert_eq!(state(&output), Some("main.rs GPT-5.2"));
    assert_eq!(output.available_capability, CapabilityLevel::L3);
    assert_no_leak(&output, "Editing main.rs");
    assert_no_leak(&output, "Workspace");
}

#[test]
fn project_and_file_template_tokens_collapse_when_gated_off() {
    let profile = profile_with_templates(
        "vscode",
        Some("{project} · {file}"),
        Some("{project} · {file}"),
    );
    let title = Some("main.rs - SIGNAL - Visual Studio Code");

    // Both gated off (only activity detail on): details collapse to the
    // plain profile label and state disappears entirely.
    let both_off = build(&profile, &rich(false, false, true), title);
    assert_eq!(details(&both_off), "Code editor");
    assert_eq!(state(&both_off), None);
    assert_no_leak(&both_off, "SIGNAL");
    assert_no_leak(&both_off, "main.rs");
    assert_no_leak(&both_off, "·");

    // File only: the project token and its separator collapse away.
    let file_only = build(&profile, &rich(false, true, false), title);
    assert_eq!(details(&file_only), "main.rs");
    assert_eq!(state(&file_only), Some("main.rs"));
    assert_no_leak(&file_only, "SIGNAL");

    // Project only: symmetric collapse of the file token.
    let project_only = build(&profile, &rich(true, false, false), title);
    assert_eq!(details(&project_only), "SIGNAL");
    assert_eq!(state(&project_only), Some("SIGNAL"));
    assert_no_leak(&project_only, "main.rs");
}

#[test]
fn project_and_file_tokens_expose_gated_fields_for_blender_and_browsers() {
    // Blender's project is the `.blend` stem and its file the basename;
    // the template proves each granular toggle independently.
    let blender = profile_with_templates("blender", Some("{project} · {file}"), None);
    let title = Some("scene.blend - Blender 4.3");

    let both = build(&blender, &full(), title);
    // Separator collapsed to a space by `expand_template` (see above).
    assert_eq!(details(&both), "scene scene.blend");
    assert_eq!(both.available_capability, CapabilityLevel::L2);

    let project_only = build(&blender, &rich(true, false, false), title);
    assert_eq!(details(&project_only), "scene");
    assert_no_leak(&project_only, "scene.blend");

    let file_only = build(&blender, &rich(false, true, false), title);
    assert_eq!(details(&file_only), "scene.blend");

    // Browser GitHub slugs reach the payload only through the token (or the
    // owner enabling the project toggle for the synthesized default).
    let chrome = profile_with_templates("chrome", Some("{project}"), Some("{project}"));
    let github = Some("rust-lang/rust - Google Chrome");
    let shown = build(&chrome, &full(), github);
    assert_eq!(details(&shown), "rust-lang/rust");
    assert_eq!(state(&shown), Some("rust-lang/rust"));

    let hidden = build(&chrome, &rich(false, true, true), github);
    assert_eq!(details(&hidden), "Web browsing");
    assert_eq!(state(&hidden), None);
    assert_no_leak(&hidden, "rust-lang");
}
