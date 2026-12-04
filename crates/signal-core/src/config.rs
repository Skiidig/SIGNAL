//! Persisted configuration schema.
//!
//! The file is local JSON with no secrets. Every value is bounded and validated
//! before it is applied. Unknown fields are ignored for forward compatibility;
//! invalid values are repaired on load (with a recorded issue) and rejected on
//! save.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::activity::valid_asset_key;
use crate::model::{Category, SelectionMode, BUILTIN_PROFILE_IDS};
use crate::privacy::MAX_ACTIVITY_TEXT_CHARS;

pub const CONFIG_VERSION: u32 = 1;
pub const MAX_CUSTOM_PROFILES: usize = 64;
pub const MIN_PRIORITY: i32 = 0;
pub const MAX_PRIORITY: i32 = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransportMode {
    #[default]
    Mock,
    Live,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
}

impl LogLevel {
    pub fn allows(self, other: LogLevel) -> bool {
        let rank = |level: LogLevel| match level {
            LogLevel::Error => 0,
            LogLevel::Warn => 1,
            LogLevel::Info => 2,
            LogLevel::Debug => 3,
        };
        rank(other) <= rank(self)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Density {
    Comfortable,
    #[default]
    Compact,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MotionPreference {
    #[default]
    System,
    Reduced,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub version: u32,
    pub discord: DiscordConfig,
    pub selection: SelectionConfig,
    pub idle: IdleConfig,
    pub privacy: PrivacyConfig,
    pub reconnect: ReconnectConfig,
    pub tray: TrayConfig,
    pub startup: StartupConfig,
    pub compatibility: CompatibilityConfig,
    pub appearance: AppearanceConfig,
    pub diagnostics: DiagnosticsConfig,
    pub profile_overrides: BTreeMap<String, ProfileOverride>,
    pub custom_profiles: Vec<CustomProfile>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            discord: DiscordConfig::default(),
            selection: SelectionConfig::default(),
            idle: IdleConfig::default(),
            privacy: PrivacyConfig::default(),
            reconnect: ReconnectConfig::default(),
            tray: TrayConfig::default(),
            startup: StartupConfig::default(),
            compatibility: CompatibilityConfig::default(),
            appearance: AppearanceConfig::default(),
            diagnostics: DiagnosticsConfig::default(),
            profile_overrides: BTreeMap::new(),
            custom_profiles: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiscordConfig {
    pub mode: TransportMode,
    /// Public application ID from the Discord Developer Portal. Never a token.
    pub app_id: Option<String>,
    pub clear_on_exit: bool,
    /// Neutral artwork used when a profile has no configured artwork of its own.
    pub neutral_artwork: ArtworkConfig,
}

impl Default for DiscordConfig {
    fn default() -> Self {
        Self {
            mode: TransportMode::Mock,
            app_id: None,
            clear_on_exit: true,
            neutral_artwork: ArtworkConfig::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SelectionConfig {
    pub mode: SelectionMode,
    pub pinned_profile_id: Option<String>,
    pub switch_debounce_ms: u64,
    pub fallback_to_priority: bool,
}

impl Default for SelectionConfig {
    fn default() -> Self {
        Self {
            mode: SelectionMode::Foreground,
            pinned_profile_id: None,
            switch_debounce_ms: 1200,
            fallback_to_priority: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IdleConfig {
    pub enabled: bool,
    pub timeout_secs: u64,
}

impl Default for IdleConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            timeout_secs: 15 * 60,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrivacyConfig {
    /// Show a model name only when a verified bridge supplied one.
    pub show_model_names: bool,
    pub show_reasoning: bool,
    pub show_task_state: bool,
    /// Master switch for reading any bridge metadata.
    pub allow_bridge_metadata: bool,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            show_model_names: true,
            show_reasoning: false,
            show_task_state: false,
            allow_bridge_metadata: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReconnectConfig {
    pub initial_delay_ms: u64,
    pub max_delay_ms: u64,
    pub jitter_percent: u8,
}

impl Default for ReconnectConfig {
    fn default() -> Self {
        Self {
            initial_delay_ms: 1000,
            max_delay_ms: 30_000,
            jitter_percent: 20,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrayConfig {
    pub close_to_tray: bool,
    pub start_minimized: bool,
}

impl Default for TrayConfig {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            start_minimized: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StartupConfig {
    /// Always false until the owner explicitly enables it.
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompatibilityConfig {
    /// Legacy compatibility setting for process-name discovery.
    pub detect_amwin: bool,
    /// Optional: pause SIGNAL while the recognized client is running. Off by default; the
    /// relationship between two RPC clients is not deterministic.
    pub auto_pause_with_amwin: bool,
}

impl Default for CompatibilityConfig {
    fn default() -> Self {
        Self {
            detect_amwin: true,
            auto_pause_with_amwin: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppearanceConfig {
    pub density: Density,
    pub motion: MotionPreference,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            density: Density::Compact,
            motion: MotionPreference::System,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiagnosticsConfig {
    pub log_level: LogLevel,
    pub retain_entries: usize,
}

impl Default for DiagnosticsConfig {
    fn default() -> Self {
        Self {
            log_level: LogLevel::Info,
            retain_entries: 200,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtworkConfig {
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileOverride {
    pub enabled: Option<bool>,
    pub priority: Option<i32>,
    pub discord_app_id: Option<String>,
    /// Supports `{app}` and `{activity}` tokens plus literal text.
    pub details: Option<String>,
    /// Supports `{app}`, `{activity}`, `{model}`, and `{reasoning}` tokens.
    pub state: Option<String>,
    pub show_session_timer: Option<bool>,
    pub artwork: ArtworkConfig,
    /// Explicit opt-in; bridge files are never read merely because they exist.
    pub bridge_enabled: bool,
    /// Set when the owner has saved artwork fields, including clearing them.
    /// Absent means no artwork decision has been made, so a built-in default
    /// key may be applied.
    pub artwork_configured: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomProfile {
    pub id: String,
    pub display_name: String,
    pub process_names: Vec<String>,
    pub path_contains: Vec<String>,
    /// Reject a match when the image path contains one of these fragments.
    pub exclude_path_contains: Vec<String>,
    pub category: Category,
    pub activity_label: String,
    pub enabled: bool,
    pub priority: i32,
    pub discord_app_id: Option<String>,
    pub details: Option<String>,
    pub state: Option<String>,
    pub show_session_timer: bool,
    pub artwork: ArtworkConfig,
}

impl Default for CustomProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            display_name: String::new(),
            process_names: Vec::new(),
            path_contains: Vec::new(),
            exclude_path_contains: Vec::new(),
            category: Category::Other,
            activity_label: "In use".to_string(),
            enabled: true,
            priority: 10,
            discord_app_id: None,
            details: None,
            state: None,
            show_session_timer: true,
            artwork: ArtworkConfig::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IssueSeverity {
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigIssue {
    pub field: String,
    pub message: String,
    pub severity: IssueSeverity,
}

impl ConfigIssue {
    fn warning(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
            severity: IssueSeverity::Warning,
        }
    }

    fn error(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
            severity: IssueSeverity::Error,
        }
    }
}

/// Strict validation used before persisting user changes.
pub fn validate_config(config: &Config) -> Vec<ConfigIssue> {
    let mut issues = Vec::new();

    if config.version != CONFIG_VERSION {
        issues.push(ConfigIssue::error(
            "version",
            format!("expected configuration version {CONFIG_VERSION}"),
        ));
    }

    if let Some(app_id) = &config.discord.app_id {
        if !is_valid_app_id(app_id) {
            issues.push(ConfigIssue::error(
                "discord.appId",
                "application ID must be 17-20 digits",
            ));
        }
    }

    if config.discord.mode == TransportMode::Live && config.discord.app_id.is_none() {
        issues.push(ConfigIssue::error(
            "discord.appId",
            "live mode requires a Discord application ID",
        ));
    }

    validate_artwork(
        &mut issues,
        "discord.neutralArtwork",
        &config.discord.neutral_artwork,
    );

    if !(250..=10_000).contains(&config.selection.switch_debounce_ms) {
        issues.push(ConfigIssue::error(
            "selection.switchDebounceMs",
            "must be between 250 and 10000 ms",
        ));
    }

    if config.selection.mode == SelectionMode::Pinned
        && config
            .selection
            .pinned_profile_id
            .as_deref()
            .unwrap_or("")
            .is_empty()
    {
        issues.push(ConfigIssue::error(
            "selection.pinnedProfileId",
            "pinned mode requires a profile",
        ));
    }

    if config.idle.timeout_secs < 60 || config.idle.timeout_secs > 86_400 {
        issues.push(ConfigIssue::error(
            "idle.timeoutSecs",
            "must be between 60 and 86400 seconds",
        ));
    }

    if !(250..=120_000).contains(&config.reconnect.initial_delay_ms) {
        issues.push(ConfigIssue::error(
            "reconnect.initialDelayMs",
            "must be between 250 and 120000 ms",
        ));
    }
    if !(1_000..=300_000).contains(&config.reconnect.max_delay_ms) {
        issues.push(ConfigIssue::error(
            "reconnect.maxDelayMs",
            "must be between 1000 and 300000 ms",
        ));
    }
    if config.reconnect.max_delay_ms < config.reconnect.initial_delay_ms {
        issues.push(ConfigIssue::error(
            "reconnect.maxDelayMs",
            "must be greater than or equal to the initial delay",
        ));
    }
    if config.reconnect.jitter_percent > 50 {
        issues.push(ConfigIssue::error(
            "reconnect.jitterPercent",
            "must be 50 or less",
        ));
    }

    if config.diagnostics.retain_entries < 50 || config.diagnostics.retain_entries > 1000 {
        issues.push(ConfigIssue::error(
            "diagnostics.retainEntries",
            "must be between 50 and 1000",
        ));
    }

    for (id, over) in &config.profile_overrides {
        if !BUILTIN_PROFILE_IDS.contains(&id.as_str()) {
            issues.push(ConfigIssue::error(
                format!("profileOverrides.{id}"),
                "unknown built-in profile",
            ));
        }
        if let Some(app_id) = &over.discord_app_id {
            if !is_valid_app_id(app_id) {
                issues.push(ConfigIssue::error(
                    format!("profileOverrides.{id}.discordAppId"),
                    "application ID must be 17-20 digits",
                ));
            }
        }
        if let Some(details) = &over.details {
            if details.chars().count() > MAX_ACTIVITY_TEXT_CHARS
                || details.contains('\r')
                || details.contains('\n')
            {
                issues.push(ConfigIssue::error(
                    format!("profileOverrides.{id}.details"),
                    "must be a single line of at most 128 characters",
                ));
            }
        }
        if let Some(state) = &over.state {
            if state.chars().count() > MAX_ACTIVITY_TEXT_CHARS
                || state.contains('\r')
                || state.contains('\n')
            {
                issues.push(ConfigIssue::error(
                    format!("profileOverrides.{id}.state"),
                    "must be a single line of at most 128 characters",
                ));
            }
        }
        validate_artwork(
            &mut issues,
            &format!("profileOverrides.{id}.artwork"),
            &over.artwork,
        );
    }

    let mut seen = BTreeSet::new();
    for (index, profile) in config.custom_profiles.iter().enumerate() {
        let field = format!("customProfiles[{index}]");
        if !is_valid_profile_id(&profile.id) {
            issues.push(ConfigIssue::error(
                format!("{field}.id"),
                "use 2-40 lowercase letters, digits, or hyphens",
            ));
            continue;
        }
        if BUILTIN_PROFILE_IDS.contains(&profile.id.as_str()) {
            issues.push(ConfigIssue::error(
                format!("{field}.id"),
                "identifier is reserved by a built-in profile",
            ));
        }
        if !seen.insert(profile.id.clone()) {
            issues.push(ConfigIssue::error(
                format!("{field}.id"),
                "duplicate profile identifier",
            ));
        }
        validate_custom_profile(&mut issues, &field, profile);
    }

    if config.custom_profiles.len() > MAX_CUSTOM_PROFILES {
        issues.push(ConfigIssue::error(
            "customProfiles",
            format!("at most {MAX_CUSTOM_PROFILES} custom profiles are supported"),
        ));
    }

    issues
}

fn validate_custom_profile(issues: &mut Vec<ConfigIssue>, field: &str, profile: &CustomProfile) {
    let name_len = profile.display_name.trim().chars().count();
    if name_len == 0 || name_len > 64 || profile.display_name.chars().any(char::is_control) {
        issues.push(ConfigIssue::error(
            format!("{field}.displayName"),
            "display name must be a single line of 1-64 characters",
        ));
    }
    if profile.process_names.is_empty() || profile.process_names.len() > 10 {
        issues.push(ConfigIssue::error(
            format!("{field}.processNames"),
            "provide 1-10 executable names",
        ));
    }
    for (i, name) in profile.process_names.iter().enumerate() {
        if !is_valid_process_name(name) {
            issues.push(ConfigIssue::error(
                format!("{field}.processNames[{i}]"),
                "use an executable file name without a path or wildcards",
            ));
        }
    }
    if profile.path_contains.len() > 5 {
        issues.push(ConfigIssue::error(
            format!("{field}.pathContains"),
            "at most 5 path fragments",
        ));
    }
    for (i, fragment) in profile.path_contains.iter().enumerate() {
        if fragment.trim().is_empty() || fragment.chars().count() > 260 || fragment.contains('\0') {
            issues.push(ConfigIssue::error(
                format!("{field}.pathContains[{i}]"),
                "path fragment must be 1-260 characters",
            ));
        }
    }
    if profile.exclude_path_contains.len() > 5 {
        issues.push(ConfigIssue::error(
            format!("{field}.excludePathContains"),
            "at most 5 exclusion fragments",
        ));
    }
    for (i, fragment) in profile.exclude_path_contains.iter().enumerate() {
        if fragment.trim().is_empty() || fragment.chars().count() > 260 || fragment.contains('\0') {
            issues.push(ConfigIssue::error(
                format!("{field}.excludePathContains[{i}]"),
                "exclusion fragment must be 1-260 characters",
            ));
        }
    }
    if !(MIN_PRIORITY..=MAX_PRIORITY).contains(&profile.priority) {
        issues.push(ConfigIssue::error(
            format!("{field}.priority"),
            "priority must be between 0 and 1000",
        ));
    }
    let label_len = profile.activity_label.trim().chars().count();
    if label_len == 0 || label_len > 64 || profile.activity_label.contains('\n') {
        issues.push(ConfigIssue::error(
            format!("{field}.activityLabel"),
            "activity label must be a single line of 1-64 characters",
        ));
    }
    if let Some(app_id) = &profile.discord_app_id {
        if !is_valid_app_id(app_id) {
            issues.push(ConfigIssue::error(
                format!("{field}.discordAppId"),
                "application ID must be 17-20 digits",
            ));
        }
    }
    validate_artwork(issues, &format!("{field}.artwork"), &profile.artwork);
}

fn validate_artwork(issues: &mut Vec<ConfigIssue>, field: &str, artwork: &ArtworkConfig) {
    for (name, value) in [
        ("largeImage", artwork.large_image.as_deref()),
        ("smallImage", artwork.small_image.as_deref()),
    ] {
        if let Some(key) = value {
            if !valid_asset_key(key) {
                issues.push(ConfigIssue::error(
                    format!("{field}.{name}"),
                    "artwork keys may contain letters, digits, _, -, :, and .",
                ));
            }
        }
    }
    for (name, value) in [
        ("largeText", artwork.large_text.as_deref()),
        ("smallText", artwork.small_text.as_deref()),
    ] {
        if let Some(text) = value {
            if text.chars().count() > MAX_ACTIVITY_TEXT_CHARS || text.contains('\n') {
                issues.push(ConfigIssue::error(
                    format!("{field}.{name}"),
                    "must be a single line of at most 128 characters",
                ));
            }
        }
    }
}

/// Repair a loaded configuration. Structural problems (invalid IDs, unknown
/// profiles, out-of-range values) are corrected and reported. The result always
/// passes `validate_config` unless a live mode lacks an app ID, which is
/// downgraded to mock mode.
pub fn sanitize_config(mut config: Config) -> (Config, Vec<ConfigIssue>) {
    let mut issues = Vec::new();

    if config.version != CONFIG_VERSION {
        issues.push(ConfigIssue::warning(
            "version",
            format!("migrated to configuration version {CONFIG_VERSION}"),
        ));
        config.version = CONFIG_VERSION;
    }

    if let Some(app_id) = config.discord.app_id.clone() {
        let cleaned: String = app_id.chars().filter(|c| c.is_ascii_digit()).collect();
        if cleaned.len() != app_id.len() || !is_valid_app_id(&cleaned) {
            config.discord.app_id = None;
            issues.push(ConfigIssue::warning(
                "discord.appId",
                "invalid application ID was cleared",
            ));
        }
    }

    if config.discord.mode == TransportMode::Live && config.discord.app_id.is_none() {
        config.discord.mode = TransportMode::Mock;
        issues.push(ConfigIssue::warning(
            "discord.mode",
            "live mode without an application ID was reset to simulated mode",
        ));
    }

    config.discord.neutral_artwork = sanitize_artwork(
        std::mem::take(&mut config.discord.neutral_artwork),
        &mut issues,
        "discord.neutralArtwork",
    );
    // The helper appends only the field name; the calls below pass the full
    // artwork prefix so warning fields line up with validation.

    let debounce = config.selection.switch_debounce_ms.clamp(250, 10_000);
    if debounce != config.selection.switch_debounce_ms {
        issues.push(ConfigIssue::warning(
            "selection.switchDebounceMs",
            "switch settle time was clamped to 250-10000 ms",
        ));
        config.selection.switch_debounce_ms = debounce;
    }
    let idle_timeout = config.idle.timeout_secs.clamp(60, 86_400);
    if idle_timeout != config.idle.timeout_secs {
        issues.push(ConfigIssue::warning(
            "idle.timeoutSecs",
            "idle timeout was clamped to 60-86400 seconds",
        ));
        config.idle.timeout_secs = idle_timeout;
    }
    let initial = config.reconnect.initial_delay_ms.clamp(250, 120_000);
    if initial != config.reconnect.initial_delay_ms {
        issues.push(ConfigIssue::warning(
            "reconnect.initialDelayMs",
            "initial reconnect delay was clamped",
        ));
        config.reconnect.initial_delay_ms = initial;
    }
    let maximum = config.reconnect.max_delay_ms.clamp(1_000, 300_000);
    if maximum != config.reconnect.max_delay_ms {
        issues.push(ConfigIssue::warning(
            "reconnect.maxDelayMs",
            "maximum reconnect delay was clamped",
        ));
        config.reconnect.max_delay_ms = maximum;
    }
    if config.reconnect.max_delay_ms < config.reconnect.initial_delay_ms {
        config.reconnect.max_delay_ms = config.reconnect.initial_delay_ms;
        issues.push(ConfigIssue::warning(
            "reconnect.maxDelayMs",
            "maximum delay was raised to the initial delay",
        ));
    }
    let jitter = config.reconnect.jitter_percent.min(50);
    if jitter != config.reconnect.jitter_percent {
        issues.push(ConfigIssue::warning(
            "reconnect.jitterPercent",
            "jitter was clamped to 50 percent",
        ));
        config.reconnect.jitter_percent = jitter;
    }
    let retain = config.diagnostics.retain_entries.clamp(50, 1000);
    if retain != config.diagnostics.retain_entries {
        issues.push(ConfigIssue::warning(
            "diagnostics.retainEntries",
            "retained log entries were clamped to 50-1000",
        ));
        config.diagnostics.retain_entries = retain;
    }

    if config.selection.mode == SelectionMode::Pinned {
        let valid_pin = config
            .selection
            .pinned_profile_id
            .as_deref()
            .map(|id| {
                BUILTIN_PROFILE_IDS.contains(&id)
                    || config.custom_profiles.iter().any(|p| p.id == id)
            })
            .unwrap_or(false);
        if !valid_pin {
            config.selection.mode = SelectionMode::Foreground;
            config.selection.pinned_profile_id = None;
            issues.push(ConfigIssue::warning(
                "selection",
                "pinned profile was missing; policy reset to foreground",
            ));
        }
    }

    let mut cleaned_overrides = BTreeMap::new();
    for (id, mut over) in std::mem::take(&mut config.profile_overrides) {
        if !BUILTIN_PROFILE_IDS.contains(&id.as_str()) {
            issues.push(ConfigIssue::warning(
                format!("profileOverrides.{id}"),
                "unknown profile override was dropped",
            ));
            continue;
        }
        if over
            .discord_app_id
            .as_ref()
            .map(|id| !is_valid_app_id(id))
            .unwrap_or(false)
        {
            over.discord_app_id = None;
            issues.push(ConfigIssue::warning(
                format!("profileOverrides.{id}.discordAppId"),
                "invalid application ID was cleared",
            ));
        }
        if let Some(priority) = over.priority {
            over.priority = Some(priority.clamp(MIN_PRIORITY, MAX_PRIORITY));
        }
        for slot in [&mut over.details, &mut over.state] {
            if let Some(text) = slot.take() {
                let cleaned = crate::privacy::sanitize_single_line(&text, MAX_ACTIVITY_TEXT_CHARS);
                *slot = cleaned;
            }
        }
        over.artwork = sanitize_artwork(
            over.artwork,
            &mut issues,
            &format!("profileOverrides.{id}.artwork"),
        );
        cleaned_overrides.insert(id, over);
    }
    config.profile_overrides = cleaned_overrides;

    let mut ids = BTreeSet::new();
    let mut custom = Vec::new();
    for mut profile in std::mem::take(&mut config.custom_profiles) {
        profile.id = profile.id.trim().to_ascii_lowercase();
        if !is_valid_profile_id(&profile.id) || BUILTIN_PROFILE_IDS.contains(&profile.id.as_str()) {
            issues.push(ConfigIssue::warning(
                "customProfiles",
                format!(
                    "profile with invalid or reserved id '{}' was dropped",
                    profile.id
                ),
            ));
            continue;
        }
        if !ids.insert(profile.id.clone()) {
            issues.push(ConfigIssue::warning(
                "customProfiles",
                format!("duplicate profile '{}' was dropped", profile.id),
            ));
            continue;
        }
        profile.display_name = crate::privacy::sanitize_single_line(&profile.display_name, 64)
            .unwrap_or_else(|| profile.id.clone());
        profile.process_names = profile
            .process_names
            .into_iter()
            .map(|name| name.trim().to_ascii_lowercase())
            .filter(|name| !name.is_empty())
            .take(10)
            .collect();
        if profile.process_names.is_empty() {
            issues.push(ConfigIssue::warning(
                "customProfiles",
                format!(
                    "profile '{}' has no usable process names and was dropped",
                    profile.id
                ),
            ));
            continue;
        }
        profile.path_contains = profile
            .path_contains
            .into_iter()
            .map(|fragment| fragment.trim().to_string())
            .filter(|fragment| !fragment.is_empty())
            .take(5)
            .collect();
        profile.exclude_path_contains = profile
            .exclude_path_contains
            .into_iter()
            .map(|fragment| fragment.trim().to_string())
            .filter(|fragment| !fragment.is_empty())
            .take(5)
            .collect();
        profile.priority = profile.priority.clamp(MIN_PRIORITY, MAX_PRIORITY);
        if profile.activity_label.trim().is_empty() {
            profile.activity_label = "In use".to_string();
        }
        profile.activity_label = crate::privacy::sanitize_single_line(&profile.activity_label, 64)
            .unwrap_or_else(|| "In use".to_string());
        if profile
            .discord_app_id
            .as_ref()
            .map(|id| !is_valid_app_id(id))
            .unwrap_or(false)
        {
            profile.discord_app_id = None;
        }
        profile.artwork = sanitize_artwork(
            profile.artwork,
            &mut issues,
            &format!("customProfiles.{}.artwork", profile.id),
        );
        custom.push(profile);
    }
    custom.truncate(MAX_CUSTOM_PROFILES);
    config.custom_profiles = custom;

    if config.discord.mode == TransportMode::Live && config.discord.app_id.is_none() {
        config.discord.mode = TransportMode::Mock;
    }

    (config, issues)
}

fn sanitize_artwork(
    mut artwork: ArtworkConfig,
    issues: &mut Vec<ConfigIssue>,
    field_prefix: &str,
) -> ArtworkConfig {
    for (name, slot) in [
        ("largeImage", &mut artwork.large_image),
        ("smallImage", &mut artwork.small_image),
    ] {
        if let Some(value) = slot.take() {
            if valid_asset_key(&value) {
                *slot = Some(value);
            } else {
                issues.push(ConfigIssue::warning(
                    format!("{field_prefix}.{name}"),
                    "invalid artwork key was cleared",
                ));
            }
        }
    }
    for slot in [&mut artwork.large_text, &mut artwork.small_text] {
        if let Some(value) = slot.take() {
            *slot = crate::privacy::sanitize_single_line(&value, MAX_ACTIVITY_TEXT_CHARS);
        }
    }
    artwork
}

pub fn is_valid_app_id(value: &str) -> bool {
    (17..=20).contains(&value.len()) && value.chars().all(|c| c.is_ascii_digit())
}

pub fn is_valid_profile_id(value: &str) -> bool {
    let len = value.chars().count();
    (2..=40).contains(&len)
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !value.starts_with('-')
        && !value.ends_with('-')
}

pub fn is_valid_process_name(value: &str) -> bool {
    let len = value.chars().count();
    (1..=128).contains(&len)
        && !value.contains('\\')
        && !value.contains('/')
        && !value.contains('*')
        && !value.contains('?')
        && !value.contains('\0')
}

impl Config {
    pub fn effective_override(&self, profile_id: &str) -> ProfileOverride {
        self.profile_overrides
            .get(profile_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn override_entry(&mut self, profile_id: &str) -> &mut ProfileOverride {
        self.profile_overrides
            .entry(profile_id.to_string())
            .or_default()
    }

    pub fn discord_app_id_for(&self, profile_id: &str) -> Option<String> {
        let override_id = self
            .profile_overrides
            .get(profile_id)
            .and_then(|over| over.discord_app_id.clone());
        if override_id.is_some() {
            return override_id;
        }
        if let Some(custom) = self.custom_profiles.iter().find(|p| p.id == profile_id) {
            if custom.discord_app_id.is_some() {
                return custom.discord_app_id.clone();
            }
        }
        self.discord.app_id.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        let issues = validate_config(&Config::default());
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn live_mode_requires_app_id() {
        let mut config = Config::default();
        config.discord.mode = TransportMode::Live;
        let issues = validate_config(&config);
        assert!(issues.iter().any(|i| i.field == "discord.appId"));
    }

    #[test]
    fn accepts_valid_snowflake() {
        assert!(is_valid_app_id("123456789012345678"));
        assert!(!is_valid_app_id("123"));
        assert!(!is_valid_app_id("1234567890123456789x"));
    }

    #[test]
    fn rejects_unsafe_profile_ids() {
        assert!(is_valid_profile_id("my-app"));
        assert!(!is_valid_profile_id("../evil"));
        assert!(!is_valid_profile_id("Upper"));
        assert!(!is_valid_profile_id("-x"));
    }

    #[test]
    fn rejects_paths_in_process_names() {
        assert!(is_valid_process_name("Code.exe"));
        assert!(!is_valid_process_name(r"C:\Code.exe"));
        assert!(!is_valid_process_name("*.exe"));
    }

    #[test]
    fn custom_profile_validation_catches_duplicates() {
        let mut config = Config::default();
        let profile = CustomProfile {
            id: "mine".into(),
            display_name: "Mine".into(),
            process_names: vec!["mine.exe".into()],
            priority: 20,
            ..Default::default()
        };
        config.custom_profiles = vec![profile.clone(), profile];
        let issues = validate_config(&config);
        assert!(issues.iter().any(|i| i.message.contains("duplicate")));
    }

    #[test]
    fn sanitize_drops_reserved_profile() {
        let mut config = Config::default();
        config.custom_profiles.push(CustomProfile {
            id: "opencode".into(),
            display_name: "Fake".into(),
            process_names: vec!["fake.exe".into()],
            ..Default::default()
        });
        let (config, issues) = sanitize_config(config);
        assert!(config.custom_profiles.is_empty());
        assert!(!issues.is_empty());
    }

    #[test]
    fn sanitize_clamps_out_of_range() {
        let mut config = Config::default();
        config.selection.switch_debounce_ms = 5;
        config.idle.timeout_secs = 1;
        config.reconnect.jitter_percent = 99;
        let (config, _) = sanitize_config(config);
        assert_eq!(config.selection.switch_debounce_ms, 250);
        assert_eq!(config.idle.timeout_secs, 60);
        assert_eq!(config.reconnect.jitter_percent, 50);
        assert!(validate_config(&config).is_empty());
    }

    #[test]
    fn sanitize_resets_live_without_id() {
        let mut config = Config::default();
        config.discord.mode = TransportMode::Live;
        let (config, issues) = sanitize_config(config);
        assert_eq!(config.discord.mode, TransportMode::Mock);
        assert!(!issues.is_empty());
    }

    #[test]
    fn neutral_artwork_is_validated_and_sanitized() {
        let mut config = Config::default();
        config.discord.neutral_artwork.large_image = Some("../not-an-asset".into());
        assert!(validate_config(&config)
            .iter()
            .any(|issue| issue.field == "discord.neutralArtwork.largeImage"));

        let (config, issues) = sanitize_config(config);
        assert!(config.discord.neutral_artwork.large_image.is_none());
        assert!(issues
            .iter()
            .any(|issue| issue.field == "discord.neutralArtwork.largeImage"));
        assert!(validate_config(&config).is_empty());
    }

    #[test]
    fn custom_identity_must_be_single_line_and_is_repaired_on_load() {
        let mut config = Config::default();
        config.custom_profiles.push(CustomProfile {
            id: "line-break".into(),
            display_name: "Open\nCode".into(),
            process_names: vec!["line-break.exe".into()],
            ..Default::default()
        });
        assert!(validate_config(&config)
            .iter()
            .any(|issue| issue.field == "customProfiles[0].displayName"));

        let (config, _) = sanitize_config(config);
        assert_eq!(config.custom_profiles[0].display_name, "Open Code");
        assert!(validate_config(&config).is_empty());
    }

    #[test]
    fn per_profile_app_id_wins() {
        let mut config = Config::default();
        config.discord.app_id = Some("111111111111111111".into());
        config.profile_overrides.insert(
            "opencode".into(),
            ProfileOverride {
                discord_app_id: Some("222222222222222222".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            config.discord_app_id_for("opencode").as_deref(),
            Some("222222222222222222")
        );
        assert_eq!(
            config.discord_app_id_for("vscode").as_deref(),
            Some("111111111111111111")
        );
    }
}
