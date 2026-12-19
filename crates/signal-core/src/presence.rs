//! Builds the single normalized activity from a selected profile, session, and
//! optional verified bridge metadata. This is the only place activity text is
//! assembled.

use crate::activity::{
    valid_asset_key, Activity, ActivityAssets, ActivityButton, ActivityTimestamps,
    PresenceSnapshot,
};
use crate::bridge::BridgeMetadata;
use crate::config::{
    is_valid_button_label, is_valid_button_url, ArtworkConfig, PrivacyConfig, MAX_PRESENCE_BUTTONS,
};
use crate::context::{ContextInput, ContextRegistry, RichContext};
use crate::icon::{
    is_valid_icon_url, resolve_app_icon, resolve_asset_for_app_id, DEFAULT_SIGNAL_ASSET_KEY,
};
use crate::model::{CapabilityLevel, SelectionSource};
use crate::privacy::{redact_sensitive, sanitize_single_line};
use crate::registry::ResolvedProfile;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    InvalidActivity(String),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BuildError::InvalidActivity(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for BuildError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresenceBuild {
    pub snapshot: PresenceSnapshot,
    /// Actual metadata level available for this session, not the profile ceiling.
    pub available_capability: CapabilityLevel,
    /// True when verified bridge metadata contributed to this build.
    pub metadata_used: bool,
}

pub struct BuildInput<'a> {
    pub profile: &'a ResolvedProfile,
    pub session_start_ms: i64,
    pub metadata: Option<&'a BridgeMetadata>,
    pub privacy: &'a PrivacyConfig,
    pub discord_app_id: Option<String>,
    /// Fallback artwork when a profile has no valid artwork of its own.
    pub neutral_artwork: &'a ArtworkConfig,
    /// False when Discord rejected a dynamic title in this process. The builder
    /// then omits `activity.name` so the preview and outbound payload agree.
    pub allow_dynamic_name: bool,
    pub source: SelectionSource,
    pub now_ms: i64,
    /// Optional foreground window title captured only when rich context is
    /// explicitly enabled. Ignored when `privacy.rich_context_enabled` is false.
    pub window_title: Option<&'a str>,
}

pub fn build_presence(input: BuildInput<'_>) -> Result<PresenceBuild, BuildError> {
    let metadata = input
        .metadata
        .filter(|meta| input.privacy.allow_bridge_metadata && meta.is_fresh(input.now_ms));
    let bridge_capability = metadata
        .map(BridgeMetadata::available_capability)
        .unwrap_or(CapabilityLevel::L1);
    // Rich context is extracted only behind the explicit master switch plus
    // at least one granular flag and a captured window title. When any gate
    // is closed this is `None` and the build below is the v2.5 behavior.
    let rich_context = extract_rich_context(&input);
    let rich_capability = rich_context
        .as_ref()
        .map(|context| context.capability)
        .unwrap_or(CapabilityLevel::L1);
    // Verified L3 bridge metadata is never downgraded by L2 rich context,
    // while verified L2 rich context upgrades an L1 (or bridge-L1) build.
    let available_capability = bridge_capability.max(rich_capability);
    let metadata_used = metadata.is_some();

    let (mut activity, snapshot_display_name, snapshot_model, snapshot_reasoning) =
        build_activity(&input, metadata, rich_context.as_ref());

    if activity.name.is_some() {
        // Mirror the verified SIG-008 probe: the dynamic title was confirmed
        // with the standard Playing activity type. Omit the field when no
        // dynamic title is present so the registered identity is untouched.
        activity.activity_type = Some(0);
    }

    // Defense in depth: scrub anything path- or token-shaped, then enforce the
    // exact Discord payload limits.
    activity.redact_text_fields();
    activity
        .validate(input.now_ms)
        .map_err(|err| BuildError::InvalidActivity(format!("activity failed validation: {err}")))?;
    // The dashboard snapshot is an outward-facing preview even when the dynamic
    // title is omitted. It must obey the same privacy policy as the payload.
    let snapshot_display_name =
        sanitize_single_line(&redact_sensitive(&snapshot_display_name), 128)
            .unwrap_or_else(|| "Application".to_string());

    Ok(PresenceBuild {
        snapshot: PresenceSnapshot {
            profile_id: input.profile.id.clone(),
            // The snapshot is the dashboard's view of what may be published.
            // It must obey the same app-name decision as the payload; the
            // Applications view keeps the real local name for management.
            display_name: snapshot_display_name,
            category: input.profile.category,
            capability: available_capability,
            activity,
            discord_app_id: input.discord_app_id,
            source: input.source,
            session_start_ms: input.session_start_ms,
            updated_at_ms: input.now_ms,
            model: snapshot_model,
            reasoning: snapshot_reasoning,
        },
        available_capability,
        metadata_used,
    })
}

/// Extract privacy-safe rich context from the foreground window title.
///
/// Returns `None` unless the owner explicitly enabled rich context, at
/// least one granular flag is on, and a window title was captured. The
/// extractors themselves re-check the granular flags, so every field on
/// the returned context is safe to consume here.
fn extract_rich_context(input: &BuildInput<'_>) -> Option<RichContext> {
    if !input.privacy.rich_context_enabled {
        return None;
    }
    let context_privacy = input.privacy.to_context_privacy();
    if !context_privacy.any_enabled() {
        return None;
    }
    let window_title = input.window_title?;
    let exe_name = input
        .profile
        .process_names
        .first()
        .map(String::as_str)
        .unwrap_or("");
    ContextRegistry::default().extract(&ContextInput {
        profile_id: &input.profile.id,
        exe_name,
        window_title,
        privacy: context_privacy,
    })
}

/// Default `details` text contributed by rich context: the extractor's own
/// `details` suggestion first, then a synthesis from its already
/// privacy-gated file, project, or activity fields (Blender and developer
/// browsers legitimately leave `details` unset). Fields are present only
/// when the matching granular flag allowed them, so this chain cannot
/// surface a value the owner hid.
fn rich_default_details(context: &RichContext) -> Option<String> {
    context
        .details
        .clone()
        .or_else(|| context.file.as_ref().map(|file| format!("Editing {file}")))
        .or_else(|| {
            context
                .project
                .as_ref()
                .map(|project| format!("Working in {project}"))
        })
        .or_else(|| context.activity.clone())
}

/// Build the activity from the profile and the allowed verified metadata.
fn build_activity(
    input: &BuildInput<'_>,
    metadata: Option<&BridgeMetadata>,
    rich_context: Option<&RichContext>,
) -> (Activity, String, Option<String>, Option<String>) {
    let activity_label = sanitize_single_line(&input.profile.activity_label, 64)
        .unwrap_or_else(|| "In use".to_string());
    let configured_name = sanitize_single_line(&input.profile.display_name, 64)
        .filter(|name| name.chars().count() >= 2);
    let app_name = configured_name
        .clone()
        .unwrap_or_else(|| activity_label.clone());
    // Fall back to the registered Discord application after a title rejection.
    let dynamic_name = if input.allow_dynamic_name {
        configured_name
    } else {
        None
    };

    // Filter once, then use the same values for template expansion, fallback
    // text, and the snapshot so no path can publish a field the user hid.
    let model = metadata
        .and_then(|meta| meta.model.as_ref())
        .filter(|_| input.privacy.show_model_names);
    let reasoning = if input.privacy.show_reasoning {
        metadata
            .and_then(|meta| meta.reasoning)
            .and_then(|r| r.label())
    } else {
        None
    };
    let task = if input.privacy.show_task_state {
        metadata.and_then(|meta| meta.state).and_then(|s| s.label())
    } else {
        None
    };

    let mut extras: Vec<String> = Vec::new();
    if let Some(model) = model {
        extras.push(model.clone());
    }
    if let Some(reasoning) = reasoning {
        extras.push(reasoning.to_string());
    }
    if let Some(task) = task {
        extras.push(task.to_string());
    }

    // The dynamic title already shows the application, so the default details
    // line describes the activity instead of repeating the name. Verified
    // metadata, when enabled, occupies the state line.
    //
    // Rich context may enrich both defaults, with strict precedence:
    // explicit user templates (handled below) always win; non-empty bridge
    // extras always keep `default_state`; rich `state` fills `default_state`
    // only when the bridge contributed nothing visible. A collapsed custom
    // details template falls back to the plain profile label, never to rich
    // text the template did not ask for.
    let rich_project = rich_context.and_then(|context| context.project.as_deref());
    let rich_file = rich_context.and_then(|context| context.file.as_deref());
    let profile_default_details = activity_label.clone();
    let default_details = rich_context
        .and_then(rich_default_details)
        .and_then(|text| normalize_optional(Some(text)))
        .unwrap_or_else(|| profile_default_details.clone());
    let default_state = if extras.is_empty() {
        rich_context
            .and_then(|context| context.state.clone())
            .and_then(|text| normalize_optional(Some(text)))
    } else {
        Some(extras.join(" · "))
    };

    let expand = |template: &str| {
        expand_template(
            template,
            TemplateTokens {
                app: &app_name,
                activity: &activity_label,
                model: model.map(String::as_str),
                reasoning,
                task,
                project: rich_project,
                file: rich_file,
            },
        )
    };

    let details = match &input.profile.details_template {
        Some(template) => expand(template).or_else(|| Some(profile_default_details.clone())),
        None => Some(default_details.clone()),
    };
    let state = match &input.profile.state_template {
        Some(template) => expand(template),
        None => default_state,
    };

    let activity = Activity {
        name: dynamic_name,
        details: normalize_required(details, &default_details),
        state: normalize_optional(state),
        timestamps: session_timestamps(input),
        assets: build_assets(
            input.profile,
            input.neutral_artwork,
            &app_name,
            input.discord_app_id.as_deref(),
        ),
        buttons: build_buttons(input.profile),
        instance: false,
        activity_type: None,
    };
    (
        activity,
        app_name,
        model.cloned(),
        reasoning.map(str::to_string),
    )
}

fn session_timestamps(input: &BuildInput<'_>) -> Option<ActivityTimestamps> {
    if input.profile.show_session_timer && input.session_start_ms > 0 {
        Some(ActivityTimestamps {
            start: Some(input.session_start_ms / 1_000),
            end: None,
        })
    } else {
        None
    }
}

/// Profile artwork when it has a usable image, otherwise auto-resolved CDN icon
/// (for non-builtin profiles) or the neutral fallback. Tooltips follow the
/// visible application identity.
fn build_assets(
    profile: &ResolvedProfile,
    neutral: &ArtworkConfig,
    app_name: &str,
    discord_app_id: Option<&str>,
) -> Option<ActivityAssets> {
    let custom_icon_url = profile
        .icon_url
        .as_deref()
        .filter(|url| is_valid_icon_url(url))
        .map(str::to_string);

    // Tier-1 Portal keys and `signal_neutral` only exist under the built-in
    // SIGNAL application ID. For custom application IDs, rewrite those keys
    // to their mirrored jsDelivr CDN URLs (when a PNG exists).
    let profile_large_key = profile
        .artwork
        .large_image
        .clone()
        .filter(|key| valid_asset_key(key) && key != DEFAULT_SIGNAL_ASSET_KEY)
        .map(|key| resolve_asset_for_app_id(&key, discord_app_id));
    let profile_small_key = profile
        .artwork
        .small_image
        .clone()
        .filter(|key| valid_asset_key(key))
        .map(|key| resolve_asset_for_app_id(&key, discord_app_id));
    let neutral_large_key = neutral
        .large_image
        .clone()
        .filter(|key| valid_asset_key(key))
        .map(|key| resolve_asset_for_app_id(&key, discord_app_id));
    let neutral_small_key = neutral
        .small_image
        .clone()
        .filter(|key| valid_asset_key(key))
        .map(|key| resolve_asset_for_app_id(&key, discord_app_id));
    let default_neutral = resolve_asset_for_app_id(DEFAULT_SIGNAL_ASSET_KEY, discord_app_id);

    let primary_exe = profile
        .process_names
        .first()
        .map(String::as_str)
        .unwrap_or("");

    let used_profile_artwork =
        profile_large_key.is_some() || profile_small_key.is_some() || custom_icon_url.is_some();

    let large_image = if let Some(url) = custom_icon_url {
        Some(url)
    } else if let Some(key) = profile_large_key {
        Some(key)
    } else if !profile.builtin {
        let resolved = resolve_app_icon(&profile.display_name, primary_exe, None);
        if resolved.starts_with("https://") {
            Some(resolved)
        } else {
            neutral_large_key.or_else(|| Some(resolve_asset_for_app_id(&resolved, discord_app_id)))
        }
    } else {
        neutral_large_key.or(Some(default_neutral))
    };

    let small_image = if used_profile_artwork {
        profile_small_key
    } else {
        neutral_small_key
    };

    if large_image.is_none() && small_image.is_none() {
        return None;
    }

    let text_source = if used_profile_artwork {
        &profile.artwork
    } else {
        neutral
    };

    Some(ActivityAssets {
        large_image: large_image.clone(),
        large_text: normalize_optional(
            text_source
                .large_text
                .clone()
                .or_else(|| large_image.as_ref().map(|_| app_name.to_string())),
        ),
        small_image,
        small_text: normalize_optional(text_source.small_text.clone()),
    })
}

fn build_buttons(profile: &ResolvedProfile) -> Option<Vec<ActivityButton>> {
    if profile.buttons.is_empty() {
        return None;
    }
    let buttons: Vec<ActivityButton> = profile
        .buttons
        .iter()
        .filter_map(|button| {
            let label = button.label.trim();
            let url = button.url.trim();
            if is_valid_button_label(label) && is_valid_button_url(url) {
                Some(ActivityButton {
                    label: label.to_string(),
                    url: url.to_string(),
                })
            } else {
                None
            }
        })
        .take(MAX_PRESENCE_BUTTONS)
        .collect();
    if buttons.is_empty() {
        None
    } else {
        Some(buttons)
    }
}

fn normalize_required(value: Option<String>, fallback: &str) -> Option<String> {
    normalize_optional(value).or_else(|| sanitize_single_line(fallback, 128))
}

fn normalize_optional(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let cleaned = sanitize_single_line(&text, 128)?;
        if cleaned.chars().count() >= 2 {
            Some(cleaned)
        } else {
            None
        }
    })
}

/// Values available for `{token}` expansion in a presence template. Every
/// optional value has already passed its privacy gate, so a missing value
/// here means "hide this token", never "read it anyway".
#[derive(Clone, Copy)]
struct TemplateTokens<'a> {
    app: &'a str,
    activity: &'a str,
    model: Option<&'a str>,
    reasoning: Option<&'a str>,
    task: Option<&'a str>,
    project: Option<&'a str>,
    file: Option<&'a str>,
}

/// Replaces supported tokens. Missing values are removed along with a dangling
/// separator; unsupported braces remain literal but are still sanitized.
fn expand_template(template: &str, tokens: TemplateTokens<'_>) -> Option<String> {
    let mut value = template.to_string();
    for (token, replacement) in [
        ("{app}", tokens.app),
        ("{activity}", tokens.activity),
        ("{model}", tokens.model.unwrap_or("")),
        ("{reasoning}", tokens.reasoning.unwrap_or("")),
        ("{task}", tokens.task.unwrap_or("")),
        ("{project}", tokens.project.unwrap_or("")),
        ("{file}", tokens.file.unwrap_or("")),
    ] {
        value = value.replace(token, replacement);
    }
    // Collapse separators left behind by missing optional tokens.
    for separator in [" · ", " - ", " — ", ", ,"] {
        while value.contains(separator) {
            value = value.replace(separator, " ");
        }
    }
    value = value.replace("  ", " ");
    normalize_optional(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::{AgentState, ReasoningLevel};
    use crate::config::{ArtworkConfig, Config, UniversalApp};
    use crate::registry::Registry;

    fn profile(id: &str) -> ResolvedProfile {
        Registry::build(&Config::default()).get(id).unwrap().clone()
    }

    fn metadata() -> BridgeMetadata {
        BridgeMetadata {
            adapter: "opencode".into(),
            updated_at_ms: 1_800_000_000_000,
            model: Some("GPT-5.2".into()),
            reasoning: Some(ReasoningLevel::High),
            state: Some(AgentState::Working),
            session_id: Some("session-1".into()),
        }
    }

    fn build(
        profile: &ResolvedProfile,
        metadata: Option<&BridgeMetadata>,
        privacy: PrivacyConfig,
    ) -> PresenceBuild {
        build_with(profile, metadata, privacy, true)
    }

    fn build_with(
        profile: &ResolvedProfile,
        metadata: Option<&BridgeMetadata>,
        privacy: PrivacyConfig,
        allow_dynamic_name: bool,
    ) -> PresenceBuild {
        build_with_artwork(
            profile,
            metadata,
            privacy,
            allow_dynamic_name,
            ArtworkConfig::default(),
        )
    }

    fn build_with_artwork(
        profile: &ResolvedProfile,
        metadata: Option<&BridgeMetadata>,
        privacy: PrivacyConfig,
        allow_dynamic_name: bool,
        neutral: ArtworkConfig,
    ) -> PresenceBuild {
        build_presence(BuildInput {
            profile,
            session_start_ms: 1_790_000_000_000,
            metadata,
            privacy: &privacy,
            discord_app_id: Some(crate::config::DEFAULT_DISCORD_APPLICATION_ID.into()),
            neutral_artwork: &neutral,
            allow_dynamic_name,
            source: SelectionSource::Foreground,
            now_ms: 1_800_000_000_000,
            window_title: None,
        })
        .unwrap()
    }

    fn build_with_discord_app_id(
        profile: &ResolvedProfile,
        discord_app_id: Option<&str>,
        neutral: ArtworkConfig,
    ) -> PresenceBuild {
        build_presence(BuildInput {
            profile,
            session_start_ms: 1_790_000_000_000,
            metadata: None,
            privacy: &PrivacyConfig::default(),
            discord_app_id: discord_app_id.map(str::to_string),
            neutral_artwork: &neutral,
            allow_dynamic_name: true,
            source: SelectionSource::Foreground,
            now_ms: 1_800_000_000_000,
            window_title: None,
        })
        .unwrap()
    }

    #[test]
    fn l1_build_uses_the_dynamic_title_and_a_non_duplicated_label() {
        let output = build(&profile("opencode"), None, PrivacyConfig::default());
        assert_eq!(output.available_capability, CapabilityLevel::L1);
        assert_eq!(
            output.snapshot.activity.name.as_deref(),
            Some("OpenCode"),
            "the title carries the application identity"
        );
        assert_eq!(
            output.snapshot.activity.activity_type,
            Some(0),
            "the verified probe used the standard Playing type"
        );
        assert_eq!(
            output.snapshot.activity.details.as_deref(),
            Some("AI coding agent"),
            "details must not repeat the dynamic title"
        );
        assert_eq!(output.snapshot.activity.state.as_deref(), None);
        assert_eq!(
            output.snapshot.activity.timestamps.as_ref().unwrap().start,
            Some(1_790_000_000)
        );
    }

    #[test]
    fn every_outward_field_is_redacted_before_preview_and_snapshot() {
        let mut config = Config::default();
        config.universal_apps.push(UniversalApp {
            key: "exe:pathapp.exe".into(),
            display_name: r#"C:\Secret\App"#.into(),
            exe_names: vec!["pathapp.exe".into()],
            install_dir_hint: Some(r"C:\Secret".into()),
            activity_label: "Using C:\\Secret\\app".into(),
            customization: crate::config::PresenceCustomization {
                details: Some(r#"C:\Secret\details.txt"#.into()),
                state: Some(r#"C:\Secret\state.txt"#.into()),
                artwork: ArtworkConfig {
                    large_image: Some("signal_neutral".into()),
                    large_text: Some(r#"C:\Secret\large.txt"#.into()),
                    small_image: Some("signal_neutral".into()),
                    small_text: Some(r#"C:\Secret\small.txt"#.into()),
                },
                ..Default::default()
            },
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        let profile = registry
            .all()
            .iter()
            .find(|profile| profile.id == crate::identity::profile_id_for_key("exe:pathapp.exe"))
            .expect("universal profile");
        let output = build_with_artwork(
            profile,
            None,
            PrivacyConfig::default(),
            true,
            ArtworkConfig {
                large_image: Some("signal_neutral".into()),
                ..Default::default()
            },
        );
        let activity = &output.snapshot.activity;
        for value in [
            output.snapshot.display_name.as_str(),
            activity.name.as_deref().unwrap_or_default(),
            activity.details.as_deref().unwrap_or_default(),
            activity.state.as_deref().unwrap_or_default(),
            activity
                .assets
                .as_ref()
                .and_then(|assets| assets.large_text.as_deref())
                .unwrap_or_default(),
            activity
                .assets
                .as_ref()
                .and_then(|assets| assets.small_text.as_deref())
                .unwrap_or_default(),
        ] {
            assert!(!value.contains("Secret"), "raw path leaked: {value}");
            assert!(
                value.contains("[path hidden]"),
                "redaction marker missing: {value}"
            );
        }
    }

    #[test]
    fn every_builtin_profile_uses_its_verified_dynamic_identity() {
        let registry = Registry::build(&Config::default());
        for profile in registry.all() {
            let output = build(profile, None, PrivacyConfig::default());
            assert_eq!(
                output.snapshot.activity.name.as_deref(),
                Some(profile.display_name.as_str()),
                "dynamic title for {}",
                profile.id
            );
            assert_eq!(
                output.snapshot.activity.details.as_deref(),
                Some(profile.activity_label.as_str()),
                "default details for {}",
                profile.id
            );
            assert_eq!(output.available_capability, CapabilityLevel::L1);
            assert!(!output.metadata_used);
            assert!(
                output.snapshot.activity.timestamps.is_some(),
                "session timer for {}",
                profile.id
            );
        }
    }

    #[test]
    fn model_is_shown_by_default_when_verified() {
        let output = build(
            &profile("opencode"),
            Some(&metadata()),
            PrivacyConfig::default(),
        );
        assert_eq!(output.available_capability, CapabilityLevel::L3);
        assert!(output.metadata_used);
        assert!(output
            .snapshot
            .activity
            .state
            .as_deref()
            .unwrap()
            .contains("GPT-5.2"));
        assert!(!output
            .snapshot
            .activity
            .state
            .as_deref()
            .unwrap()
            .contains("High reasoning"));
    }

    #[test]
    fn privacy_toggles_hide_model_and_state() {
        let privacy = PrivacyConfig {
            show_model_names: false,
            show_task_state: false,
            ..Default::default()
        };
        let output = build(&profile("opencode"), Some(&metadata()), privacy);
        assert_eq!(
            output.snapshot.activity.state.as_deref(),
            None,
            "no verified extra is visible, so the state line is omitted"
        );
        assert_eq!(output.snapshot.model, None);
    }

    #[test]
    fn absent_metadata_never_invents_model_reasoning_or_task() {
        let privacy = PrivacyConfig {
            show_model_names: true,
            show_reasoning: true,
            show_task_state: true,
            ..Default::default()
        };
        let output = build(&profile("opencode"), None, privacy);
        assert_eq!(output.snapshot.activity.state.as_deref(), None);
        assert_eq!(
            output.snapshot.activity.details.as_deref(),
            Some("AI coding agent")
        );
        assert!(output.snapshot.model.is_none());
        assert!(output.snapshot.reasoning.is_none());
        assert!(!output.metadata_used);
    }

    #[test]
    fn bridge_master_switch_ignores_metadata() {
        let privacy = PrivacyConfig {
            allow_bridge_metadata: false,
            ..Default::default()
        };
        let output = build(&profile("opencode"), Some(&metadata()), privacy);
        assert_eq!(output.available_capability, CapabilityLevel::L1);
        assert!(!output.metadata_used);
    }

    #[test]
    fn rejected_dynamic_names_fall_back_to_the_registered_identity() {
        let output = build_with(&profile("opencode"), None, PrivacyConfig::default(), false);
        assert_eq!(output.snapshot.activity.name.as_deref(), None);
        assert_eq!(
            output.snapshot.activity.details.as_deref(),
            Some("AI coding agent")
        );
    }

    #[test]
    fn custom_profile_uses_the_same_privacy_filtered_values() {
        let mut config = Config::default();
        config.custom_profiles.push(crate::config::CustomProfile {
            id: "audit-helper".into(),
            display_name: "Audit Helper".into(),
            process_names: vec!["audit-helper.exe".into()],
            activity_label: "Local helper".into(),
            customization: crate::config::PresenceCustomization {
                details: Some("{model} {reasoning} {task}".into()),
                state: Some("{reasoning}".into()),
                ..Default::default()
            },
            ..Default::default()
        });
        let profile = Registry::build(&config)
            .get("audit-helper")
            .unwrap()
            .clone();
        let output = build(
            &profile,
            Some(&metadata()),
            PrivacyConfig {
                show_model_names: false,
                show_reasoning: false,
                show_task_state: false,
                ..Default::default()
            },
        );
        let details = output.snapshot.activity.details.as_deref().unwrap();
        assert_eq!(details, "Local helper");
        assert!(!details.contains("Audit Helper"));
        assert!(!details.contains("GPT-5.2"));
        assert!(!details.contains("High reasoning"));
        assert!(!details.contains("Working"));
        assert_eq!(output.snapshot.display_name, "Audit Helper");
        assert!(output.snapshot.model.is_none());
        assert!(output.snapshot.reasoning.is_none());
    }

    #[test]
    fn timer_can_be_disabled() {
        let mut config = Config::default();
        config
            .profile_overrides
            .entry("opencode".into())
            .or_default()
            .show_session_timer = Some(false);
        let profile = Registry::build(&config).get("opencode").unwrap().clone();
        let output = build(&profile, None, PrivacyConfig::default());
        assert!(output.snapshot.activity.timestamps.is_none());
    }

    #[test]
    fn unavailable_template_tokens_are_removed() {
        let mut config = Config::default();
        let over = config
            .profile_overrides
            .entry("opencode".into())
            .or_default();
        over.state = Some("{model} · {task}".into());
        let profile = Registry::build(&config).get("opencode").unwrap().clone();
        let output = build(&profile, None, PrivacyConfig::default());
        assert!(output.snapshot.activity.state.is_none());
    }

    #[test]
    fn paths_in_templates_are_redacted() {
        let mut config = Config::default();
        config
            .profile_overrides
            .entry("opencode".into())
            .or_default()
            .details = Some(r"Working in C:\Users\alice\secret".into());
        let profile = Registry::build(&config).get("opencode").unwrap().clone();
        let output = build(&profile, None, PrivacyConfig::default());
        let details = output.snapshot.activity.details.unwrap();
        assert!(!details.contains("alice"));
        assert!(details.contains("[path hidden]"));
    }

    #[test]
    fn published_activity_redacts_full_paths_from_custom_templates_and_metadata() {
        let mut config = Config::default();
        let entry = config.override_entry("opencode");
        entry.details = Some(r#"Working in "C:\Fixture Root\SyntheticProject\example.txt""#.into());
        entry.state = Some(r#"Model {model}; "\\?\C:\機密 資料\草稿.txt""#.into());
        let mut report = metadata();
        report.model = Some(r#""D:/Private Models/DoNotPublish.txt""#.into());
        let registry = Registry::build(&config);
        let output = build(
            registry.get("opencode").unwrap(),
            Some(&report),
            config.privacy,
        );
        let activity = output.snapshot.activity;
        let mut publisher = crate::discord::publisher::Publisher::new(
            crate::discord::mock::MockTransport::new(),
            123,
            &Config::default().reconnect,
            crate::publication::PublicationGate::new(),
        );
        publisher.set_activity(
            "111111111111111111",
            Some(activity.clone()),
            1_800_000_000_500,
        );
        let sends = &publisher.transport_mut().sends;
        assert_eq!(sends.as_slice(), &[(123, Some(activity))]);
        let payload = serde_json::to_value(sends[0].1.as_ref().unwrap()).unwrap();
        assert_eq!(payload["details"], r#"Working in "[path hidden]""#);
        assert_eq!(
            payload["state"],
            r#"Model "[path hidden]"; "[path hidden]""#
        );
    }

    #[test]
    fn privacy_toggles_filter_template_tokens() {
        let mut config = Config::default();
        let over = config
            .profile_overrides
            .entry("opencode".into())
            .or_default();
        over.details = Some("{model} · {task}".into());
        over.state = Some("{reasoning} · {task}".into());
        let profile = Registry::build(&config).get("opencode").unwrap().clone();
        let output = build(
            &profile,
            Some(&metadata()),
            PrivacyConfig {
                show_task_state: false,
                show_reasoning: false,
                ..Default::default()
            },
        );
        let details = output.snapshot.activity.details.as_deref().unwrap();
        assert!(output.snapshot.activity.state.is_none());
        assert!(!details.contains("Working"));
        assert!(details.contains("GPT-5.2"));
        assert_eq!(output.snapshot.reasoning, None);
    }

    #[test]
    fn artwork_is_included_only_when_configured() {
        let mut config = Config::default();
        config
            .profile_overrides
            .entry("opencode".into())
            .or_default()
            .artwork
            .large_image = Some("opencode_logo".into());
        let profile = Registry::build(&config).get("opencode").unwrap().clone();
        let output = build(&profile, None, PrivacyConfig::default());
        let assets = output.snapshot.activity.assets.unwrap();
        assert_eq!(assets.large_image.as_deref(), Some("opencode_logo"));
        assert_eq!(assets.large_text.as_deref(), Some("OpenCode"));
    }

    #[test]
    fn missing_profile_artwork_falls_back_to_neutral_artwork() {
        let mut config = Config::default();
        let over = config.profile_overrides.entry("vscode".into()).or_default();
        over.artwork_configured = true;
        let output = build_with_artwork(
            Registry::build(&config).get("vscode").unwrap(),
            None,
            PrivacyConfig::default(),
            true,
            ArtworkConfig {
                large_image: Some("signal_neutral".into()),
                ..Default::default()
            },
        );
        let assets = output.snapshot.activity.assets.unwrap();
        assert_eq!(assets.large_image.as_deref(), Some("signal_neutral"));
        assert_eq!(
            assets.large_text.as_deref(),
            Some("Visual Studio Code"),
            "the tooltip follows the visible application identity"
        );
    }

    #[test]
    fn invalid_profile_asset_key_falls_back_instead_of_leaking_or_failing() {
        let mut config = Config::default();
        config
            .profile_overrides
            .entry("opencode".into())
            .or_default()
            .artwork
            .large_image = Some("../opencode".into());
        let profile = Registry::build(&config).get("opencode").unwrap().clone();
        let output = build_with_artwork(
            &profile,
            None,
            PrivacyConfig::default(),
            true,
            ArtworkConfig {
                large_image: Some("signal_neutral".into()),
                ..Default::default()
            },
        );
        let assets = output.snapshot.activity.assets.unwrap();
        assert_eq!(assets.large_image.as_deref(), Some("signal_neutral"));
    }

    #[test]
    fn one_character_custom_identity_omits_the_title_without_failing() {
        let mut config = Config::default();
        config.custom_profiles.push(crate::config::CustomProfile {
            id: "tiny".into(),
            display_name: "X".into(),
            process_names: vec!["tiny.exe".into()],
            activity_label: "Local tool".into(),
            ..Default::default()
        });
        let profile = Registry::build(&config).get("tiny").unwrap().clone();
        let output = build(&profile, None, PrivacyConfig::default());
        assert_eq!(output.snapshot.activity.name.as_deref(), None);
        assert_eq!(
            output.snapshot.activity.details.as_deref(),
            Some("Local tool")
        );
    }

    #[test]
    fn fx_p2_snapshot_model_is_separate_from_redacted_activity_state() {
        let mut report = metadata();
        report.model = Some(r#""D:/Private Models/DoNotPublish.txt""#.into());
        let output = build(
            &profile("opencode"),
            Some(&report),
            PrivacyConfig::default(),
        );
        let state = output.snapshot.activity.state.as_deref().unwrap();
        assert!(
            state.contains("[path hidden]"),
            "outbound activity.state is redacted: {state}"
        );
        assert!(!state.contains("Private"));
        // `snapshot.model` is the toggle-filtered metadata value, kept
        // separate from the redacted outbound activity text. No broader
        // redaction guarantee is claimed for it.
        assert_eq!(
            output.snapshot.model.as_deref(),
            Some(r#""D:/Private Models/DoNotPublish.txt""#)
        );
    }

    #[test]
    fn fx_p2_user_authored_literals_survive_metadata_toggles() {
        let mut config = Config::default();
        let over = config.override_entry("opencode");
        over.details = Some("Working in SecretProject".into());
        over.state = Some("Note · {model}".into());
        let registry = Registry::build(&config);
        let resolved = registry.get("opencode").unwrap();

        let shown = build(resolved, Some(&metadata()), config.privacy.clone());
        assert_eq!(
            shown.snapshot.activity.details.as_deref(),
            Some("Working in SecretProject")
        );
        // `expand_template` also collapses the separator around tokens.
        assert_eq!(
            shown.snapshot.activity.state.as_deref(),
            Some("Note GPT-5.2")
        );

        let hidden = build(
            resolved,
            Some(&metadata()),
            PrivacyConfig {
                show_model_names: false,
                show_reasoning: false,
                show_task_state: false,
                ..Default::default()
            },
        );
        // Explicit user-authored (non-token, non-path) literals are
        // unaffected by metadata toggles; only expanded tokens are removed.
        assert_eq!(
            hidden.snapshot.activity.details.as_deref(),
            Some("Working in SecretProject")
        );
        assert_eq!(hidden.snapshot.activity.state.as_deref(), Some("Note"));
        assert_eq!(hidden.snapshot.model, None);
    }

    #[test]
    fn custom_https_icon_url_is_wired_into_large_image() {
        let mut config = Config::default();
        config.custom_profiles.push(crate::config::CustomProfile {
            id: "my-tool".into(),
            display_name: "My Tool".into(),
            process_names: vec!["my-tool.exe".into()],
            customization: crate::config::PresenceCustomization {
                icon_url: Some("https://cdn.example.com/icons/my-tool.png".into()),
                ..Default::default()
            },
            ..Default::default()
        });
        let profile = Registry::build(&config).get("my-tool").unwrap().clone();
        let output = build(&profile, None, PrivacyConfig::default());
        let assets = output.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some("https://cdn.example.com/icons/my-tool.png")
        );
        assert_eq!(assets.large_text.as_deref(), Some("My Tool"));
    }

    #[test]
    fn known_custom_app_auto_resolves_dashboard_icon_cdn_url() {
        // Spotify stays a non-built-in universal example: cursor.exe is now
        // a Tier-2 built-in, so a universal rule for it would be shadowed.
        let mut config = Config::default();
        config.universal_apps.push(UniversalApp {
            key: "exe:spotify.exe#spotify-ab".into(),
            display_name: "Spotify".into(),
            exe_names: vec!["spotify.exe".into()],
            company: Some("Spotify AB".into()),
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        let profile = registry
            .get(&crate::identity::profile_id_for_key("exe:spotify.exe#spotify-ab"))
            .unwrap()
            .clone();
        let output = build(&profile, None, PrivacyConfig::default());
        let assets = output.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/spotify.png")
        );
    }

    #[test]
    fn tier1_presence_keeps_portal_key_for_builtin_app_id_only() {
        let builtin = crate::config::DEFAULT_DISCORD_APPLICATION_ID;
        let builtin_profile = profile("opencode");
        let output = build_with_discord_app_id(
            &builtin_profile,
            Some(builtin),
            ArtworkConfig::default(),
        );
        let assets = output.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some("app_opencode"),
            "built-in app ID keeps the Developer Portal key"
        );

        let mut custom_config = Config::default();
        custom_config.discord.app_id = Some("123456789012345678".into());
        let registry = Registry::build(&custom_config);
        let custom_profile = registry.get("opencode").unwrap().clone();
        let output = build_with_discord_app_id(
            &custom_profile,
            Some("123456789012345678"),
            ArtworkConfig::default(),
        );
        let assets = output.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some("https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/app_opencode.png")
        );
        assert_eq!(assets.large_text.as_deref(), Some("OpenCode"));

        // Even a profile built under the built-in ID maps its Portal keys at
        // build time if the effective publication ID is custom.
        let output = build_with_discord_app_id(
            &builtin_profile,
            Some("123456789012345678"),
            ArtworkConfig::default(),
        );
        let assets = output.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some("https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/app_opencode.png")
        );
    }

    #[test]
    fn neutral_fallback_uses_cdn_png_for_custom_app_id() {
        let mut config = Config::default();
        config
            .profile_overrides
            .entry("vscode".into())
            .or_default()
            .artwork_configured = true;
        let resolved = Registry::build(&config).get("vscode").unwrap().clone();
        let neutral = ArtworkConfig {
            large_image: Some("signal_neutral".into()),
            ..Default::default()
        };

        let builtin = build_with_discord_app_id(
            &resolved,
            Some(crate::config::DEFAULT_DISCORD_APPLICATION_ID),
            neutral.clone(),
        );
        assert_eq!(
            builtin
                .snapshot
                .activity
                .assets
                .expect("assets")
                .large_image
                .as_deref(),
            Some("signal_neutral")
        );

        let custom = build_with_discord_app_id(&resolved, Some("123456789012345678"), neutral);
        let assets = custom.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some("https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/signal_neutral.png")
        );
        assert_eq!(assets.large_text.as_deref(), Some("Visual Studio Code"));

        // A neutral-only built-in profile resolves the mirrored neutral PNG
        // when a custom app ID is configured.
        let mut custom_config = Config::default();
        custom_config.discord.app_id = Some("123456789012345678".into());
        let rustrover = Registry::build(&custom_config)
            .get("rustrover")
            .unwrap()
            .clone();
        let output = build_with_discord_app_id(
            &rustrover,
            Some("123456789012345678"),
            ArtworkConfig::default(),
        );
        assert_eq!(
            output
                .snapshot
                .activity
                .assets
                .expect("assets")
                .large_image
                .as_deref(),
            Some("https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/signal_neutral.png")
        );
    }

    #[test]
    fn tier2_builtin_presence_uses_tier2_url_first() {
        let output = build(&profile("zed"), None, PrivacyConfig::default());
        let assets = output.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some("https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/zed.png")
        );
        assert_eq!(assets.large_text.as_deref(), Some("Zed"));
    }

    #[test]
    fn tier2_cleared_artwork_falls_back_to_signal_neutral_without_leaking() {
        let mut config = Config::default();
        config
            .profile_overrides
            .entry("zed".into())
            .or_default()
            .artwork_configured = true;
        let resolved = Registry::build(&config).get("zed").unwrap().clone();
        let output = build(&resolved, None, PrivacyConfig::default());
        let assets = output.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some(crate::icon::DEFAULT_SIGNAL_ASSET_KEY)
        );
        assert!(
            !assets
                .large_image
                .as_deref()
                .unwrap_or_default()
                .contains(crate::icon::TIER2_ICON_BASE_URL),
            "a cleared Tier-2 profile must not leak its CDN URL"
        );
    }

    #[test]
    fn tier2_custom_icon_url_wins_in_presence() {
        let mut config = Config::default();
        config
            .profile_overrides
            .entry("zed".into())
            .or_default()
            .icon_url = Some("https://cdn.example.com/icons/my-zed.png".into());
        let resolved = Registry::build(&config).get("zed").unwrap().clone();
        let output = build(&resolved, None, PrivacyConfig::default());
        let assets = output.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some("https://cdn.example.com/icons/my-zed.png")
        );
    }

    #[test]
    fn unknown_custom_app_falls_back_to_default_signal_asset_key() {
        let mut config = Config::default();
        config.custom_profiles.push(crate::config::CustomProfile {
            id: "obscure-tool".into(),
            display_name: "Obscure Tool".into(),
            process_names: vec!["obscure.exe".into()],
            ..Default::default()
        });
        let profile = Registry::build(&config).get("obscure-tool").unwrap().clone();
        let output = build(&profile, None, PrivacyConfig::default());
        let assets = output.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some(crate::icon::DEFAULT_SIGNAL_ASSET_KEY)
        );
    }

    #[test]
    fn universal_profile_with_signal_neutral_or_empty_asset_auto_resolves_cdn_icon() {
        // acad.exe and zen.exe are now Tier-2 built-ins, so these
        // non-built-in universal examples use Inkscape and VLC instead.
        let cases = [
            (
                "exe:inkscape.exe#inkscape",
                "Inkscape",
                "inkscape.exe",
                Some("signal_neutral"),
                "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/inkscape.png",
            ),
            (
                "exe:vlc.exe#videolan",
                "VLC",
                "vlc.exe",
                None,
                "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/vlc.png",
            ),
            (
                "exe:dsh.exe#deepseek",
                "DeepSeek Harness",
                "dsh.exe",
                Some("signal_neutral"),
                "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/deepseek.png",
            ),
        ];

        for (key, display_name, exe, configured_asset, expected_url) in cases {
            let mut config = Config::default();
            config.universal_apps.push(UniversalApp {
                key: key.into(),
                display_name: display_name.into(),
                exe_names: vec![exe.into()],
                customization: crate::config::PresenceCustomization {
                    artwork: ArtworkConfig {
                        large_image: configured_asset.map(str::to_string),
                        ..Default::default()
                    },
                    icon_url: None,
                    ..Default::default()
                },
                enabled: true,
                ..Default::default()
            });
            let registry = Registry::build(&config);
            let profile = registry
                .get(&crate::identity::profile_id_for_key(key))
                .expect("universal profile")
                .clone();
            let output = build(&profile, None, PrivacyConfig::default());
            let assets = output.snapshot.activity.assets.expect("assets");
            assert_eq!(
                assets.large_image.as_deref(),
                Some(expected_url),
                "expected auto-resolved CDN icon for {display_name}"
            );
        }

        // Unknown app with signal_neutral still falls back to signal_neutral.
        let mut config = Config::default();
        config.universal_apps.push(UniversalApp {
            key: "exe:unknown-app.exe#acme".into(),
            display_name: "Unknown Acme Tool".into(),
            exe_names: vec!["unknown-app.exe".into()],
            customization: crate::config::PresenceCustomization {
                artwork: ArtworkConfig {
                    large_image: Some("signal_neutral".into()),
                    ..Default::default()
                },
                icon_url: None,
                ..Default::default()
            },
            enabled: true,
            ..Default::default()
        });
        let registry = Registry::build(&config);
        let profile = registry
            .get(&crate::identity::profile_id_for_key("exe:unknown-app.exe#acme"))
            .expect("unknown universal profile")
            .clone();
        let output = build(&profile, None, PrivacyConfig::default());
        let assets = output.snapshot.activity.assets.expect("assets");
        assert_eq!(
            assets.large_image.as_deref(),
            Some(crate::icon::DEFAULT_SIGNAL_ASSET_KEY)
        );
    }

    #[test]
    fn presence_wires_zero_one_and_two_valid_buttons_and_omits_empty_in_ipc() {
        let mut config = Config::default();
        config.custom_profiles.push(crate::config::CustomProfile {
            id: "btn-app".into(),
            display_name: "Button App".into(),
            process_names: vec!["btn.exe".into()],
            ..Default::default()
        });
        let p0 = Registry::build(&config).get("btn-app").unwrap().clone();
        let out0 = build(&p0, None, PrivacyConfig::default());
        assert!(out0.snapshot.activity.buttons.is_none());
        let json0 = serde_json::to_value(&out0.snapshot.activity).unwrap();
        assert!(json0.get("buttons").is_none());

        config.custom_profiles[0].buttons = vec![crate::config::PresenceButton {
            label: "GitHub".into(),
            url: "https://github.com/example".into(),
        }];
        let p1 = Registry::build(&config).get("btn-app").unwrap().clone();
        let out1 = build(&p1, None, PrivacyConfig::default());
        assert_eq!(out1.snapshot.activity.buttons.as_ref().unwrap().len(), 1);

        config.custom_profiles[0].buttons.push(crate::config::PresenceButton {
            label: "Docs".into(),
            url: "https://docs.example.com".into(),
        });
        let p2 = Registry::build(&config).get("btn-app").unwrap().clone();
        let out2 = build(&p2, None, PrivacyConfig::default());
        let buttons = out2.snapshot.activity.buttons.as_ref().unwrap();
        assert_eq!(buttons.len(), 2);
        assert_eq!(buttons[0].label, "GitHub");
        assert_eq!(buttons[1].url, "https://docs.example.com");

        let json2 = serde_json::to_value(&out2.snapshot.activity).unwrap();
        assert_eq!(json2["buttons"].as_array().unwrap().len(), 2);
    }
}
