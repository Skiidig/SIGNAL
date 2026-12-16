//! Builds the single normalized activity from a selected profile, session, and
//! optional verified bridge metadata. This is the only place activity text is
//! assembled.

use crate::activity::{
    valid_asset_key, Activity, ActivityAssets, ActivityTimestamps, PresenceSnapshot,
};
use crate::bridge::BridgeMetadata;
use crate::config::{ArtworkConfig, PrivacyConfig};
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
}

pub fn build_presence(input: BuildInput<'_>) -> Result<PresenceBuild, BuildError> {
    let metadata = input
        .metadata
        .filter(|meta| input.privacy.allow_bridge_metadata && meta.is_fresh(input.now_ms));
    let available_capability = metadata
        .map(BridgeMetadata::available_capability)
        .unwrap_or(CapabilityLevel::L1);
    let metadata_used = metadata.is_some();

    let (mut activity, snapshot_display_name, snapshot_model, snapshot_reasoning) =
        build_activity(&input, metadata);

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

/// Build the activity from the profile and the allowed verified metadata.
fn build_activity(
    input: &BuildInput<'_>,
    metadata: Option<&BridgeMetadata>,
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
    let default_details = activity_label.clone();
    let default_state = if extras.is_empty() {
        None
    } else {
        Some(extras.join(" · "))
    };

    let expand = |template: &str| {
        expand_template(
            template,
            &app_name,
            &activity_label,
            model.map(String::as_str),
            reasoning,
            task,
        )
    };

    let details = match &input.profile.details_template {
        Some(template) => expand(template).or_else(|| Some(default_details.clone())),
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
        assets: build_assets(input.profile, input.neutral_artwork, &app_name),
        buttons: None,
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

/// Profile artwork when it has a usable image, otherwise
/// the neutral fallback. Tooltips follow the visible application identity.
fn build_assets(
    profile: &ResolvedProfile,
    neutral: &ArtworkConfig,
    app_name: &str,
) -> Option<ActivityAssets> {
    let profile_has_image = profile
        .artwork
        .large_image
        .as_deref()
        .map(valid_asset_key)
        .unwrap_or(false)
        || profile
            .artwork
            .small_image
            .as_deref()
            .map(valid_asset_key)
            .unwrap_or(false);
    let neutral_has_image = neutral
        .large_image
        .as_deref()
        .map(valid_asset_key)
        .unwrap_or(false)
        || neutral
            .small_image
            .as_deref()
            .map(valid_asset_key)
            .unwrap_or(false);

    let artwork = if profile_has_image {
        &profile.artwork
    } else if neutral_has_image {
        neutral
    } else {
        return None;
    };

    let large_image = artwork
        .large_image
        .clone()
        .filter(|key| valid_asset_key(key));
    let small_image = artwork
        .small_image
        .clone()
        .filter(|key| valid_asset_key(key));
    if large_image.is_none() && small_image.is_none() {
        return None;
    }
    Some(ActivityAssets {
        large_image: large_image.clone(),
        large_text: normalize_optional(
            artwork
                .large_text
                .clone()
                .or_else(|| large_image.as_ref().map(|_| app_name.to_string())),
        ),
        small_image,
        small_text: normalize_optional(artwork.small_text.clone()),
    })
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

/// Replaces supported tokens. Missing values are removed along with a dangling
/// separator; unsupported braces remain literal but are still sanitized.
fn expand_template(
    template: &str,
    app: &str,
    activity: &str,
    model: Option<&str>,
    reasoning: Option<&str>,
    task: Option<&str>,
) -> Option<String> {
    let mut value = template.to_string();
    for (token, replacement) in [
        ("{app}", app),
        ("{activity}", activity),
        ("{model}", model.unwrap_or("")),
        ("{reasoning}", reasoning.unwrap_or("")),
        ("{task}", task.unwrap_or("")),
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
            discord_app_id: Some("123456789012345678".into()),
            neutral_artwork: &neutral,
            allow_dynamic_name,
            source: SelectionSource::Foreground,
            now_ms: 1_800_000_000_000,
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
            details: Some(r#"C:\Secret\details.txt"#.into()),
            state: Some(r#"C:\Secret\state.txt"#.into()),
            artwork: ArtworkConfig {
                large_image: Some("signal_neutral".into()),
                large_text: Some(r#"C:\Secret\large.txt"#.into()),
                small_image: Some("signal_neutral".into()),
                small_text: Some(r#"C:\Secret\small.txt"#.into()),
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
            details: Some("{model} {reasoning} {task}".into()),
            state: Some("{reasoning}".into()),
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
}
