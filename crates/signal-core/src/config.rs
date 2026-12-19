//! Persisted configuration schema.
//!
//! The file is local JSON with no secrets. Every value is bounded and validated
//! before it is applied. Unknown fields are ignored for forward compatibility;
//! invalid values are repaired on load (with a recorded issue) and rejected on
//! save.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};

use serde::{Deserialize, Serialize};

use crate::activity::{valid_asset_key, MAX_BUTTON_LABEL_CHARS, MAX_BUTTON_URL_CHARS};
use crate::icon::{is_valid_https_url, is_valid_icon_url};
use crate::model::{Category, SelectionMode, BUILTIN_PROFILE_IDS};
use crate::privacy::MAX_ACTIVITY_TEXT_CHARS;

pub const CONFIG_VERSION: u32 = 2;
pub const MAX_CUSTOM_PROFILES: usize = 64;
pub const MAX_UNIVERSAL_APPS: usize = 200;
pub const MAX_PRESENCE_BUTTONS: usize = 2;
/// Upper bound for user-muted observed application keys. Muting only
/// hides unconfigured rows in the Running views; it never alters sharing.
pub const MAX_MUTED_APPS: usize = 256;
/// Upper bound for explicit Smart Auto visibility overrides, keyed by
/// profile id (configured apps) or canonical app key (observed apps).
pub const MAX_AUTO_SHOW_OVERRIDES: usize = 512;
pub const MIN_PRIORITY: i32 = 0;
pub const MAX_PRIORITY: i32 = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransportMode {
    #[default]
    Mock,
    Live,
}

/// Discovery/publication policy. `Manual` is the v2.3.0 behavior: only
/// explicitly enabled apps may appear. `Smart` additionally auto-shows
/// eligible open applications unless the built-in blocklist
/// (`crate::auto_show`) or an explicit per-app mute hides them. Defaults to
/// `Manual` so migrated configurations never start broadcasting apps the
/// owner has not chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoShowMode {
    #[default]
    Manual,
    Smart,
}

/// Explicit per-app Smart Auto decision. Always wins over the built-in
/// blocklist and the stored enabled state in Smart mode; ignored in Manual
/// mode (where the stored enabled state remains authoritative).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoShowVisibility {
    Allow,
    Mute,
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
    /// Canonical idle/AFK pause gate. Legacy `idle` sections are migrated
    /// into this section on load by `sanitize_config`.
    #[serde(default)]
    pub idle_detection: IdleDetectionConfig,
    /// Read-only capture of the removed legacy `idle` section. Never
    /// serialized; `sanitize_config` folds it into `idle_detection`.
    #[serde(default, skip_serializing, rename = "idle")]
    legacy_idle: Option<LegacyIdleConfig>,
    pub privacy: PrivacyConfig,
    pub reconnect: ReconnectConfig,
    pub tray: TrayConfig,
    pub startup: StartupConfig,
    pub compatibility: CompatibilityConfig,
    pub appearance: AppearanceConfig,
    pub diagnostics: DiagnosticsConfig,
    pub profile_overrides: BTreeMap<String, ProfileOverride>,
    pub custom_profiles: Vec<CustomProfile>,
    /// Owner-approved non-built-in applications. Empty by default: discovery is
    /// never publication consent.
    pub universal_apps: Vec<UniversalApp>,
    /// Canonical app/executable keys hidden from the default Running
    /// views by one-click Hide on unconfigured observed apps. Purely a
    /// local display filter: it never disables or unpublishes a
    /// configured rule. Legacy files without this key load empty.
    #[serde(default)]
    pub muted_apps: Vec<String>,
    /// Smart Auto policy (v2.4). Legacy files without these keys deserialize
    /// to `Manual` with browsers excluded and no per-app overrides, so an
    /// upgrade never changes what is published until the owner opts in.
    #[serde(default)]
    pub auto_show_mode: AutoShowMode,
    /// Whether Smart Auto may auto-show browsers. Per-browser explicit
    /// allows always win regardless of this setting.
    #[serde(default)]
    pub smart_auto_include_browsers: bool,
    /// Explicit per-app Smart Auto decisions keyed by profile id
    /// (configured apps) or canonical app key (observed running apps).
    #[serde(default)]
    pub auto_show_overrides: BTreeMap<String, AutoShowVisibility>,
    pub discovery: DiscoveryConfig,
    pub experience: ExperienceConfig,
    /// Passive GitHub Releases update check preference (enabled by default).
    #[serde(default = "default_true")]
    pub check_for_updates: bool,
}

fn default_true() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            discord: DiscordConfig::default(),
            selection: SelectionConfig::default(),
            idle_detection: IdleDetectionConfig::default(),
            legacy_idle: None,
            privacy: PrivacyConfig::default(),
            reconnect: ReconnectConfig::default(),
            tray: TrayConfig::default(),
            startup: StartupConfig::default(),
            compatibility: CompatibilityConfig::default(),
            appearance: AppearanceConfig::default(),
            diagnostics: DiagnosticsConfig::default(),
            profile_overrides: BTreeMap::new(),
            custom_profiles: Vec::new(),
            universal_apps: Vec::new(),
            muted_apps: Vec::new(),
            auto_show_mode: AutoShowMode::Manual,
            smart_auto_include_browsers: false,
            auto_show_overrides: BTreeMap::new(),
            discovery: DiscoveryConfig::default(),
            experience: ExperienceConfig::default(),
            check_for_updates: true,
        }
    }
}

/// Official SIGNAL public Discord Application ID, built in so fresh
/// installs can publish with zero Developer Portal setup (like AMWin-RP).
/// This is the *public* identifier only — never a secret, token, or the
/// application's Public Key. Users may override it per installation with
/// their own registered application ID (see `DiscordConfig::app_id`).
pub const DEFAULT_DISCORD_APPLICATION_ID: &str = "1577898853691293777";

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

impl DiscordConfig {
    /// The application ID actually used for publication: the owner's
    /// custom override when one is stored (and well-formed), otherwise
    /// the built-in SIGNAL ID. Storage stays clean — `app_id: None`
    /// means "use built-in", never "unconfigured".
    pub fn effective_app_id(&self) -> &str {
        self.app_id
            .as_deref()
            .map(str::trim)
            .filter(|id| is_valid_app_id(id))
            .unwrap_or(DEFAULT_DISCORD_APPLICATION_ID)
    }

    /// Whether no custom override is stored, so the built-in SIGNAL ID
    /// is in effect.
    pub fn uses_builtin_app_id(&self) -> bool {
        self.app_id
            .as_deref()
            .map(str::trim)
            .filter(|id| is_valid_app_id(id))
            .is_none()
    }
}

/// Version of the separate durable-consent record (`consent.json`). This is
/// deliberately independent of `CONFIG_VERSION`: consent corruption or an
/// unsupported future consent format must never force a main-configuration
/// migration, and a main-configuration migration must never invent consent.
pub const CONSENT_VERSION: u32 = 1;

/// The consent policy revision the owner most recently granted against.
/// Increment when the meaning of the approved rules changes (which
/// applications, metadata, or transport behaviour a grant covers). A record
/// granted under any other revision is stale and resolves to not granted.
pub const CURRENT_CONSENT_POLICY_REVISION: u64 = 1;

/// Durable, default-off opt-in for live publication, persisted separately
/// from `Config` (see `config_store` in the desktop crate). Legacy saved
/// `discord.mode` remains only a preference; this record is the durable
/// authority a future unattended arm must check, and it is also what a
/// crash/restart must honour (absent, corrupt, unsupported, stale, or
/// mismatched records all resolve to not granted — never auto-repaired).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct DurableConsent {
    pub version: u32,
    pub granted: bool,
    /// The one owner-controlled public application ID this grant covers.
    pub app_id: Option<String>,
    /// Policy revision the grant was made against; see
    /// `CURRENT_CONSENT_POLICY_REVISION`.
    pub policy_revision: u64,
    /// Unix milliseconds when the grant was recorded.
    pub granted_at: Option<i64>,
}

impl Default for DurableConsent {
    fn default() -> Self {
        Self {
            version: CONSENT_VERSION,
            granted: false,
            app_id: None,
            policy_revision: CURRENT_CONSENT_POLICY_REVISION,
            granted_at: None,
        }
    }
}

impl DurableConsent {
    /// A fresh grant bound to one validated application identity.
    pub fn granted_for(app_id: &str, granted_at_ms: i64) -> Self {
        Self {
            version: CONSENT_VERSION,
            granted: true,
            app_id: Some(app_id.to_string()),
            policy_revision: CURRENT_CONSENT_POLICY_REVISION,
            granted_at: Some(granted_at_ms.max(0)),
        }
    }

    /// An explicit revocation tombstone: current version, not granted.
    pub fn revoked() -> Self {
        Self::default()
    }

    /// The fail-closed consent pair consumed by connection-readiness
    /// checks: `Some((app_id, policy_revision))` only when the record is
    /// granted, at the current versions, bound to a well-formed identity
    /// with a grant timestamp, and matching `expected_app_id` when given.
    /// Every other shape resolves to `None` (not granted).
    pub fn valid_pair(&self, expected_app_id: Option<&str>) -> Option<(&str, u64)> {
        if !self.granted
            || self.version != CONSENT_VERSION
            || self.policy_revision != CURRENT_CONSENT_POLICY_REVISION
            || self.granted_at.is_none()
        {
            return None;
        }
        let app_id = self.app_id.as_deref()?;
        if !is_valid_app_id(app_id) {
            return None;
        }
        if let Some(expected) = expected_app_id {
            if expected.trim() != app_id {
                return None;
            }
        }
        Some((app_id, self.policy_revision))
    }

    /// Whether this record is a currently valid grant for the expected
    /// (or, when `None`, any well-formed) application identity.
    pub fn is_valid_for(&self, expected_app_id: Option<&str>) -> bool {
        self.valid_pair(expected_app_id).is_some()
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

/// Removed legacy `idle` section, accepted only so existing config files can
/// be migrated into the canonical `idle_detection` section on load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct LegacyIdleConfig {
    enabled: bool,
    #[serde(rename = "timeoutSecs")]
    timeout_secs: u64,
}

impl Default for LegacyIdleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            timeout_secs: 15 * 60,
        }
    }
}

/// Canonical idle/AFK pause gate. **Defaults to disabled**: when `enabled` is
/// false the runtime never pauses for idle time. When enabled, the engine
/// evaluates the measured `snapshot.idle_ms` against the minute threshold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IdleDetectionConfig {
    pub enabled: bool,
    pub timeout_minutes: u32,
}

impl Default for IdleDetectionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            timeout_minutes: 15,
        }
    }
}

impl IdleDetectionConfig {
    /// Pure idle gate: active only when enabled *and* a measured system
    /// idle duration meets or exceeds the timeout. A missing measurement
    /// never pauses. When the user returns, the next measurement drops below
    /// the threshold and this clears.
    pub fn is_active(&self, idle_seconds: Option<u64>) -> bool {
        self.enabled
            && idle_seconds.is_some_and(|secs| secs >= u64::from(self.timeout_minutes) * 60)
    }

    /// Milliseconds variant used by the engine with `snapshot.idle_ms`.
    pub fn is_active_ms(&self, idle_ms: u64) -> bool {
        self.enabled && idle_ms >= u64::from(self.timeout_minutes) * 60_000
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
    /// Opt-in master switch for reading the active foreground window title
    /// locally to extract rich context. Off by default.
    #[serde(default)]
    pub rich_context_enabled: bool,
    /// Allow emitting workspace, project, or repository names from rich context.
    #[serde(default)]
    pub show_project_name: bool,
    /// Allow emitting active file or document basenames (never full paths).
    #[serde(default)]
    pub show_file_name: bool,
    /// Allow emitting non-sensitive activity/sub-state details (e.g. Rendering,
    /// Localhost port, Reading docs).
    #[serde(default)]
    pub show_activity_detail: bool,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            show_model_names: true,
            show_reasoning: false,
            show_task_state: false,
            allow_bridge_metadata: true,
            rich_context_enabled: false,
            show_project_name: false,
            show_file_name: false,
            show_activity_detail: false,
        }
    }
}

impl PrivacyConfig {
    /// Derive the fail-closed [`crate::context::ContextPrivacy`] for rich
    /// context extraction. Always returns `ContextPrivacy::strict()` whenever
    /// `rich_context_enabled` is false.
    pub const fn to_context_privacy(&self) -> crate::context::ContextPrivacy {
        if !self.rich_context_enabled {
            return crate::context::ContextPrivacy::strict();
        }
        crate::context::ContextPrivacy {
            show_project_name: self.show_project_name,
            show_file_name: self.show_file_name,
            show_activity_detail: self.show_activity_detail,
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompatibilityConfig {
    /// Optional: pause SIGNAL while AMWin-RP is running. Kept as a silent
    /// backend-only coexistence control; the UI no longer exposes it.
    pub auto_pause_with_amwin: bool,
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
pub struct PresenceButton {
    pub label: String,
    pub url: String,
}

/// Shared presence presentation fields for built-in overrides, custom
/// profiles, and universal apps. Flattened on the wire so the JSON shape is
/// identical to the previous per-struct fields; `T` is `Option<bool>` for
/// overrides (inherit default) and `bool` for explicit rules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PresenceCustomization<T = bool> {
    pub discord_app_id: Option<String>,
    /// Supports `{app}` and `{activity}` tokens plus literal text.
    pub details: Option<String>,
    /// Supports `{app}`, `{activity}`, `{model}`, and `{reasoning}` tokens.
    pub state: Option<String>,
    pub show_session_timer: T,
    pub artwork: ArtworkConfig,
    /// Optional custom HTTPS icon URL used as Discord Rich Presence `large_image`.
    #[serde(default)]
    pub icon_url: Option<String>,
    /// Optional clickable link buttons (max 2) attached to Discord Rich Presence.
    #[serde(default)]
    pub buttons: Vec<PresenceButton>,
}

impl Default for PresenceCustomization<bool> {
    fn default() -> Self {
        Self {
            discord_app_id: None,
            details: None,
            state: None,
            show_session_timer: true,
            artwork: ArtworkConfig::default(),
            icon_url: None,
            buttons: Vec::new(),
        }
    }
}

impl Default for PresenceCustomization<Option<bool>> {
    fn default() -> Self {
        Self {
            discord_app_id: None,
            details: None,
            state: None,
            show_session_timer: None,
            artwork: ArtworkConfig::default(),
            icon_url: None,
            buttons: Vec::new(),
        }
    }
}

impl<T> PresenceCustomization<T> {
    fn validate(&self, issues: &mut Vec<ConfigIssue>, field: &str) {
        if let Some(app_id) = &self.discord_app_id {
            if !is_valid_app_id(app_id) {
                issues.push(ConfigIssue::error(
                    format!("{field}.discordAppId"),
                    "application ID must be 17-20 digits",
                ));
            }
        }
        for (name, value) in [("details", &self.details), ("state", &self.state)] {
            if let Some(text) = value {
                if text.chars().count() > MAX_ACTIVITY_TEXT_CHARS
                    || text.contains('\r')
                    || text.contains('\n')
                {
                    issues.push(ConfigIssue::error(
                        format!("{field}.{name}"),
                        "must be a single line of at most 128 characters",
                    ));
                }
            }
        }
        validate_artwork(issues, &format!("{field}.artwork"), &self.artwork);
        validate_icon_url(issues, &format!("{field}.iconUrl"), self.icon_url.as_deref());
        validate_buttons(issues, &format!("{field}.buttons"), &self.buttons);
    }

    fn sanitize(&mut self, issues: &mut Vec<ConfigIssue>, field: &str) {
        if self
            .discord_app_id
            .as_ref()
            .map(|id| !is_valid_app_id(id))
            .unwrap_or(false)
        {
            self.discord_app_id = None;
            issues.push(ConfigIssue::warning(
                format!("{field}.discordAppId"),
                "invalid application ID was cleared",
            ));
        }
        for slot in [&mut self.details, &mut self.state] {
            if let Some(text) = slot.take() {
                *slot = crate::privacy::sanitize_single_line(&text, MAX_ACTIVITY_TEXT_CHARS);
            }
        }
        self.artwork = sanitize_artwork(
            std::mem::take(&mut self.artwork),
            issues,
            &format!("{field}.artwork"),
        );
        sanitize_icon_url(
            &mut self.icon_url,
            issues,
            &format!("{field}.iconUrl"),
        );
        self.buttons = sanitize_buttons(
            std::mem::take(&mut self.buttons),
            issues,
            &format!("{field}.buttons"),
        );
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileOverride {
    pub enabled: Option<bool>,
    pub priority: Option<i32>,
    #[serde(flatten)]
    pub customization: PresenceCustomization<Option<bool>>,
    /// Explicit opt-in; bridge files are never read merely because they exist.
    pub bridge_enabled: bool,
    /// Set when the owner has saved artwork fields, including clearing them.
    /// Absent means no artwork decision has been made, so a built-in default
    /// key may be applied.
    pub artwork_configured: bool,
}

impl Deref for ProfileOverride {
    type Target = PresenceCustomization<Option<bool>>;
    fn deref(&self) -> &Self::Target {
        &self.customization
    }
}

impl DerefMut for ProfileOverride {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.customization
    }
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
    #[serde(flatten)]
    pub customization: PresenceCustomization<bool>,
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
            customization: PresenceCustomization::default(),
        }
    }
}

impl Deref for CustomProfile {
    type Target = PresenceCustomization<bool>;
    fn deref(&self) -> &Self::Target {
        &self.customization
    }
}

impl DerefMut for CustomProfile {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.customization
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UniversalApp {
    /// Canonical local key from `identity::canonical_key`. Never published.
    pub key: String,
    pub display_name: String,
    /// Executable names this rule may match. Always lowercased on save.
    pub exe_names: Vec<String>,
    pub package_family: Option<String>,
    /// Publisher metadata captured when the owner approved the app.
    pub company: Option<String>,
    /// Local install-directory fragment used only to disambiguate a shared
    /// executable name. Never published or shown in the dashboard.
    pub install_dir_hint: Option<String>,
    pub category: Category,
    pub activity_label: String,
    pub enabled: bool,
    pub priority: i32,
    #[serde(flatten)]
    pub customization: PresenceCustomization<bool>,
    /// Unix milliseconds when the owner added the app.
    pub added_at_ms: i64,
}

impl Default for UniversalApp {
    fn default() -> Self {
        Self {
            key: String::new(),
            display_name: String::new(),
            exe_names: Vec::new(),
            package_family: None,
            company: None,
            install_dir_hint: None,
            category: Category::Other,
            activity_label: "In use".to_string(),
            enabled: false,
            priority: 10,
            customization: PresenceCustomization::default(),
            added_at_ms: 0,
        }
    }
}

impl Deref for UniversalApp {
    type Target = PresenceCustomization<bool>;
    fn deref(&self) -> &Self::Target {
        &self.customization
    }
}

impl DerefMut for UniversalApp {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.customization
    }
}

impl UniversalApp {
    /// Stable profile id used by pinning, sessions and presence snapshots.
    pub fn profile_id(&self) -> String {
        crate::identity::profile_id_for_key(&self.key)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiscoveryConfig {
    /// Show unapproved running applications in the local dashboard. This is a
    /// local UI preference, never publication consent.
    pub show_running_apps: bool,
    /// Upper bound for the observed running list (10-60).
    pub max_running_apps: u32,
    /// Bound for a local installed-application scan (50-1000).
    pub max_catalog_entries: u32,
}

impl Default for DiscoveryConfig {
    fn default() -> Self {
        Self {
            show_running_apps: true,
            max_running_apps: 60,
            max_catalog_entries: 500,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExperienceConfig {
    /// Set after the owner dismisses the first-run introduction. Onboarding
    /// never enables an application, a connection or startup.
    pub onboarding_completed: bool,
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

    // No live-mode app ID requirement: an unset custom ID resolves to the
    // built-in SIGNAL Application ID (`DiscordConfig::effective_app_id`).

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

    if !(1..=240).contains(&config.idle_detection.timeout_minutes) {
        issues.push(ConfigIssue::error(
            "idleDetection.timeoutMinutes",
            "must be between 1 and 240 minutes",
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
        over.customization
            .validate(&mut issues, &format!("profileOverrides.{id}"));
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

    validate_discovery(&mut issues, &config.discovery);

    if config.universal_apps.len() > MAX_UNIVERSAL_APPS {
        issues.push(ConfigIssue::error(
            "universalApps",
            format!("at most {MAX_UNIVERSAL_APPS} applications are supported"),
        ));
    }
    let mut universal_keys = BTreeSet::new();
    let mut universal_ids = BTreeSet::new();
    for (index, app) in config.universal_apps.iter().enumerate() {
        let field = format!("universalApps[{index}]");
        if !crate::identity::is_valid_app_key(&app.key) {
            issues.push(ConfigIssue::error(
                format!("{field}.key"),
                "application key is not a canonical local identity",
            ));
        }
        if !universal_keys.insert(app.key.clone()) {
            issues.push(ConfigIssue::error(
                format!("{field}.key"),
                "duplicate application key",
            ));
        }
        if !universal_ids.insert(app.profile_id()) {
            issues.push(ConfigIssue::error(
                format!("{field}.key"),
                "application identity collides with another entry",
            ));
        }
        validate_universal_app(&mut issues, &field, app);
    }

    if config.muted_apps.len() > MAX_MUTED_APPS {
        issues.push(ConfigIssue::error(
            "mutedApps",
            format!("at most {MAX_MUTED_APPS} muted applications are supported"),
        ));
    }
    let mut muted_seen = BTreeSet::new();
    for (index, key) in config.muted_apps.iter().enumerate() {
        let field = format!("mutedApps[{index}]");
        if normalize_muted_app_key(key).as_deref() != Some(key.as_str()) {
            issues.push(ConfigIssue::error(
                &field,
                "muted application key is not a canonical local identity",
            ));
            continue;
        }
        if !muted_seen.insert(key.clone()) {
            issues.push(ConfigIssue::error(
                &field,
                "duplicate muted application key",
            ));
        }
    }

    if config.auto_show_overrides.len() > MAX_AUTO_SHOW_OVERRIDES {
        issues.push(ConfigIssue::error(
            "autoShowOverrides",
            format!("at most {MAX_AUTO_SHOW_OVERRIDES} Smart Auto overrides are supported"),
        ));
    }
    for key in config.auto_show_overrides.keys() {
        if !is_valid_auto_show_key(key) {
            issues.push(ConfigIssue::error(
                format!("autoShowOverrides.{key}"),
                "Smart Auto override key is not a canonical local identity",
            ));
        }
    }

    issues
}

fn validate_discovery(issues: &mut Vec<ConfigIssue>, discovery: &DiscoveryConfig) {
    if !(10..=60).contains(&discovery.max_running_apps) {
        issues.push(ConfigIssue::error(
            "discovery.maxRunningApps",
            "must be between 10 and 60",
        ));
    }
    if !(50..=1000).contains(&discovery.max_catalog_entries) {
        issues.push(ConfigIssue::error(
            "discovery.maxCatalogEntries",
            "must be between 50 and 1000",
        ));
    }
}

fn validate_universal_app(issues: &mut Vec<ConfigIssue>, field: &str, app: &UniversalApp) {
    let name_len = app.display_name.trim().chars().count();
    if name_len == 0 || name_len > 64 || app.display_name.chars().any(char::is_control) {
        issues.push(ConfigIssue::error(
            format!("{field}.displayName"),
            "display name must be a single line of 1-64 characters",
        ));
    }
    if app.exe_names.is_empty() || app.exe_names.len() > 3 {
        issues.push(ConfigIssue::error(
            format!("{field}.exeNames"),
            "provide 1-3 executable names",
        ));
    }
    let mut names = BTreeSet::new();
    for (i, name) in app.exe_names.iter().enumerate() {
        if !is_valid_process_name(name) || !name.to_ascii_lowercase().ends_with(".exe") {
            issues.push(ConfigIssue::error(
                format!("{field}.exeNames[{i}]"),
                "use an executable file name ending in .exe, without a path",
            ));
        }
        if !names.insert(name.to_ascii_lowercase()) {
            issues.push(ConfigIssue::error(
                format!("{field}.exeNames[{i}]"),
                "duplicate executable name",
            ));
        }
    }
    if let Some(family) = &app.package_family {
        let valid = !family.is_empty()
            && family.chars().count() <= 128
            && family
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        if !valid {
            issues.push(ConfigIssue::error(
                format!("{field}.packageFamily"),
                "package family contains unsupported characters",
            ));
        }
    }
    if let Some(company) = &app.company {
        if company.chars().count() > 96 || company.chars().any(char::is_control) {
            issues.push(ConfigIssue::error(
                format!("{field}.company"),
                "publisher metadata must be a single line of at most 96 characters",
            ));
        }
    }
    if let Some(hint) = &app.install_dir_hint {
        if hint.chars().count() > 260 || hint.contains('\0') || hint.trim().is_empty() {
            issues.push(ConfigIssue::error(
                format!("{field}.installDirHint"),
                "install hint must be 1-260 characters",
            ));
        }
    }
    if !(MIN_PRIORITY..=MAX_PRIORITY).contains(&app.priority) {
        issues.push(ConfigIssue::error(
            format!("{field}.priority"),
            "priority must be between 0 and 1000",
        ));
    }
    let label_len = app.activity_label.trim().chars().count();
    if label_len == 0 || label_len > 64 || app.activity_label.contains('\n') {
        issues.push(ConfigIssue::error(
            format!("{field}.activityLabel"),
            "activity label must be a single line of 1-64 characters",
        ));
    }
    app.customization.validate(issues, field);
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
    profile.customization.validate(issues, field);
}

pub fn is_valid_button_label(label: &str) -> bool {
    let trimmed = label.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= MAX_BUTTON_LABEL_CHARS
        && !label.chars().any(char::is_control)
}

pub fn is_valid_button_url(url: &str) -> bool {
    is_valid_https_url(url, MAX_BUTTON_URL_CHARS)
}

fn validate_buttons(issues: &mut Vec<ConfigIssue>, field: &str, buttons: &[PresenceButton]) {
    if buttons.len() > MAX_PRESENCE_BUTTONS {
        issues.push(ConfigIssue::error(
            field,
            format!("Discord allows at most {MAX_PRESENCE_BUTTONS} buttons"),
        ));
    }
    for (index, button) in buttons.iter().enumerate() {
        if !is_valid_button_label(&button.label) {
            issues.push(ConfigIssue::error(
                format!("{field}[{index}].label"),
                format!("button label must be 1-{MAX_BUTTON_LABEL_CHARS} characters"),
            ));
        }
        if !is_valid_button_url(&button.url) {
            issues.push(ConfigIssue::error(
                format!("{field}[{index}].url"),
                format!("button URL must be a valid https:// URL of at most {MAX_BUTTON_URL_CHARS} characters without whitespace"),
            ));
        }
    }
}

fn validate_icon_url(issues: &mut Vec<ConfigIssue>, field: &str, icon_url: Option<&str>) {
    if let Some(url) = icon_url {
        if !is_valid_icon_url(url) {
            issues.push(ConfigIssue::error(
                field,
                "icon URL must be a valid https:// URL of at most 256 characters without whitespace",
            ));
        }
    }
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

    if let Some(legacy) = config.legacy_idle.take() {
        let legacy_timeout = (legacy.timeout_secs.saturating_add(30) / 60).clamp(1, 240) as u32;
        if config.idle_detection == IdleDetectionConfig::default() {
            config.idle_detection.enabled = legacy.enabled;
            config.idle_detection.timeout_minutes = legacy_timeout;
        } else if legacy.enabled && !config.idle_detection.enabled {
            // Older mixed files treated either enabled section as the active
            // idle gate; preserve that effective behavior.
            config.idle_detection.enabled = true;
            config.idle_detection.timeout_minutes = legacy_timeout;
        }
        issues.push(ConfigIssue::warning(
            "idleDetection",
            "legacy idle settings were migrated to idleDetection",
        ));
    }

    // Muted apps are a display-only filter. Repair them here so a bad
    // hand-edited list can never trip the strict validation below.
    let sanitized_muted = sanitize_muted_app_keys(&config.muted_apps);
    if sanitized_muted != config.muted_apps {
        issues.push(ConfigIssue::warning(
            "mutedApps",
            "invalid or duplicate muted application keys were removed",
        ));
        config.muted_apps = sanitized_muted;
    }

    // Smart Auto overrides: drop invalid keys and cap the map so a bad
    // hand-edited file can never trip strict validation on load.
    let sanitized_overrides = sanitize_auto_show_overrides(&config.auto_show_overrides);
    if sanitized_overrides != config.auto_show_overrides {
        issues.push(ConfigIssue::warning(
            "autoShowOverrides",
            "invalid or excess Smart Auto overrides were removed",
        ));
        config.auto_show_overrides = sanitized_overrides;
    }

    if config.version != CONFIG_VERSION {
        issues.push(ConfigIssue::warning(
            "version",
            format!(
                "migrated configuration from version {} to {CONFIG_VERSION}",
                config.version
            ),
        ));
        config.version = CONFIG_VERSION;
    }

    if let Some(app_id) = config.discord.app_id.clone() {
        let cleaned: String = app_id.chars().filter(|c| c.is_ascii_digit()).collect();
        if cleaned.len() != app_id.len() || !is_valid_app_id(&cleaned) {
            config.discord.app_id = None;
            issues.push(ConfigIssue::warning(
                "discord.appId",
                "invalid application ID was cleared; built-in SIGNAL ID will be used",
            ));
        }
    }

    // No live-mode downgrade for a missing custom ID: it resolves to the
    // built-in SIGNAL Application ID (see `effective_app_id`).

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
    let idle_timeout = config.idle_detection.timeout_minutes.clamp(1, 240);
    if idle_timeout != config.idle_detection.timeout_minutes {
        issues.push(ConfigIssue::warning(
            "idleDetection.timeoutMinutes",
            "idle pause timeout was clamped to 1-240 minutes",
        ));
        config.idle_detection.timeout_minutes = idle_timeout;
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

    let mut cleaned_overrides = BTreeMap::new();
    for (id, mut over) in std::mem::take(&mut config.profile_overrides) {
        if !BUILTIN_PROFILE_IDS.contains(&id.as_str()) {
            issues.push(ConfigIssue::warning(
                format!("profileOverrides.{id}"),
                "unknown profile override was dropped",
            ));
            continue;
        }
        if let Some(priority) = over.priority {
            over.priority = Some(priority.clamp(MIN_PRIORITY, MAX_PRIORITY));
        }
        over.customization
            .sanitize(&mut issues, &format!("profileOverrides.{id}"));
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
            .filter(|name| is_valid_process_name(name))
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
            .filter(|fragment| {
                !fragment.is_empty()
                    && fragment.chars().count() <= 260
                    && !fragment.contains('\0')
            })
            .take(5)
            .collect();
        profile.exclude_path_contains = profile
            .exclude_path_contains
            .into_iter()
            .map(|fragment| fragment.trim().to_string())
            .filter(|fragment| {
                !fragment.is_empty()
                    && fragment.chars().count() <= 260
                    && !fragment.contains('\0')
            })
            .take(5)
            .collect();
        profile.priority = profile.priority.clamp(MIN_PRIORITY, MAX_PRIORITY);
        if profile.activity_label.trim().is_empty() {
            profile.activity_label = "In use".to_string();
        }
        profile.activity_label = crate::privacy::sanitize_single_line(&profile.activity_label, 64)
            .unwrap_or_else(|| "In use".to_string());
        profile
            .customization
            .sanitize(&mut issues, &format!("customProfiles.{}", profile.id));
        custom.push(profile);
    }
    custom.truncate(MAX_CUSTOM_PROFILES);
    config.custom_profiles = custom;

    // Universal applications: repair every field the same way custom profiles
    // are repaired. An invalid approval is dropped, never broadened.
    let mut universal_keys = BTreeSet::new();
    let mut universal_ids = BTreeSet::new();
    let mut universal = Vec::new();
    for mut app in std::mem::take(&mut config.universal_apps) {
        app.key = app.key.trim().to_ascii_lowercase();
        if !crate::identity::is_valid_app_key(&app.key) {
            issues.push(ConfigIssue::warning(
                "universalApps",
                "application with an invalid identity was dropped",
            ));
            continue;
        }
        if !universal_keys.insert(app.key.clone()) {
            issues.push(ConfigIssue::warning(
                "universalApps",
                format!("duplicate application '{}' was dropped", app.key),
            ));
            continue;
        }
        let profile_id = app.profile_id();
        if !universal_ids.insert(profile_id) {
            issues.push(ConfigIssue::warning(
                "universalApps",
                format!("application '{}' collides with another entry", app.key),
            ));
            continue;
        }
        app.display_name = crate::privacy::sanitize_single_line(&app.display_name, 64)
            .unwrap_or_else(|| crate::identity::friendly_name(&app.key, "", ""));
        let mut seen_exe_names = BTreeSet::new();
        app.exe_names = app
            .exe_names
            .into_iter()
            .map(|name| name.trim().to_ascii_lowercase())
            .filter(|name| {
                is_valid_process_name(name)
                    && name.ends_with(".exe")
                    && seen_exe_names.insert(name.clone())
            })
            .take(3)
            .collect();
        if app.exe_names.is_empty() {
            issues.push(ConfigIssue::warning(
                "universalApps",
                format!(
                    "application '{}' has no usable executable name and was dropped",
                    app.key
                ),
            ));
            continue;
        }
        app.package_family = app
            .package_family
            .map(|family| family.trim().to_ascii_lowercase())
            .filter(|family| {
                !family.is_empty()
                    && family.chars().count() <= 128
                    && family
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            });
        app.company = app
            .company
            .and_then(|company| crate::privacy::sanitize_single_line(&company, 96))
            .filter(|company| !company.is_empty());
        app.install_dir_hint = app
            .install_dir_hint
            .map(|hint| hint.trim().to_string())
            .filter(|hint| !hint.is_empty() && hint.chars().count() <= 260 && !hint.contains('\0'));
        app.priority = app.priority.clamp(MIN_PRIORITY, MAX_PRIORITY);
        app.activity_label = crate::privacy::sanitize_single_line(&app.activity_label, 64)
            .unwrap_or_else(|| "In use".to_string());
        app.customization
            .sanitize(&mut issues, &format!("universalApps.{}", app.key));
        universal.push(app);
    }
    universal.truncate(MAX_UNIVERSAL_APPS);
    config.universal_apps = universal;

    // Pinned validation runs last, against the sanitized and truncated
    // custom/universal lists: a pin to a profile that was dropped above
    // (invalid id, no usable executable name, or past the cap) resets to
    // Foreground instead of pointing at a profile that no longer exists.
    if config.selection.mode == SelectionMode::Pinned {
        let valid_pin = config
            .selection
            .pinned_profile_id
            .as_deref()
            .map(|id| {
                BUILTIN_PROFILE_IDS.contains(&id)
                    || config.custom_profiles.iter().any(|p| p.id == id)
                    || config.universal_apps.iter().any(|p| p.profile_id() == id)
            })
            .unwrap_or(false);
        if !valid_pin {
            config.selection.mode = SelectionMode::Foreground;
            config.selection.pinned_profile_id = None;
            issues.push(ConfigIssue::warning(
                "selection",
                "pinned profile was missing; selection policy was reset",
            ));
        }
    }

    if !(10..=60).contains(&config.discovery.max_running_apps) {
        config.discovery.max_running_apps = config.discovery.max_running_apps.clamp(10, 60);
        issues.push(ConfigIssue::warning(
            "discovery.maxRunningApps",
            "running-application limit was clamped to 10-60",
        ));
    }
    if !(50..=1000).contains(&config.discovery.max_catalog_entries) {
        config.discovery.max_catalog_entries = config.discovery.max_catalog_entries.clamp(50, 1000);
        issues.push(ConfigIssue::warning(
            "discovery.maxCatalogEntries",
            "catalog limit was clamped to 50-1000",
        ));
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

fn sanitize_icon_url(slot: &mut Option<String>, issues: &mut Vec<ConfigIssue>, field: &str) {
    if let Some(value) = slot.take() {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return;
        }
        if is_valid_icon_url(trimmed) {
            *slot = Some(trimmed.to_string());
        } else {
            issues.push(ConfigIssue::warning(
                field,
                "invalid icon URL was cleared",
            ));
        }
    }
}

fn sanitize_buttons(
    buttons: Vec<PresenceButton>,
    issues: &mut Vec<ConfigIssue>,
    field: &str,
) -> Vec<PresenceButton> {
    let mut cleaned = Vec::new();
    let mut dropped = false;
    for button in buttons {
        let label = button.label.trim();
        let url = button.url.trim();
        if !is_valid_button_label(label) || !is_valid_button_url(url) {
            dropped = true;
            continue;
        }
        if cleaned.len() >= MAX_PRESENCE_BUTTONS {
            dropped = true;
            continue;
        }
        cleaned.push(PresenceButton {
            label: label.to_string(),
            url: url.to_string(),
        });
    }
    if dropped {
        issues.push(ConfigIssue::warning(
            field,
            "invalid or excess presence buttons were removed",
        ));
    }
    cleaned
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
        if let Some(universal) = self
            .universal_apps
            .iter()
            .find(|p| p.profile_id() == profile_id)
        {
            if universal.discord_app_id.is_some() {
                return universal.discord_app_id.clone();
            }
        }
        Some(self.discord.effective_app_id().to_string())
    }

    /// Whether this configuration uses the built-in SIGNAL Application ID
    /// (no valid custom override stored).
    pub fn uses_builtin_discord_app_id(&self) -> bool {
        self.discord.uses_builtin_app_id()
    }

    /// Find an approved universal rule by its canonical key.
    pub fn universal_app(&self, key: &str) -> Option<&UniversalApp> {
        self.universal_apps.iter().find(|app| app.key == key)
    }

    /// Find an approved universal rule by the profile id used in snapshots.
    pub fn universal_app_by_profile(&self, profile_id: &str) -> Option<&UniversalApp> {
        self.universal_apps
            .iter()
            .find(|app| app.profile_id() == profile_id)
    }

    /// Whether this canonical key is currently muted in the Running views.
    /// Muting is display-only: configured rules keep their enabled state
    /// and publication behavior regardless of this list.
    pub fn is_muted_app(&self, key: &str) -> bool {
        normalize_muted_app_key(key)
            .is_some_and(|normalized| self.muted_apps.iter().any(|m| m == &normalized))
    }

    /// Mutes one observed app by canonical key. Returns `Ok(true)` when
    /// the key was newly added, `Ok(false)` when it was already muted.
    pub fn mute_observed_app(&mut self, key: &str) -> Result<bool, String> {
        let normalized = normalize_muted_app_key(key).ok_or_else(|| {
            "Use a canonical application key to hide an observed app.".to_string()
        })?;
        if self
            .muted_apps
            .iter()
            .any(|existing| existing == &normalized)
        {
            return Ok(false);
        }
        if self.muted_apps.len() >= MAX_MUTED_APPS {
            return Err(format!(
                "At most {MAX_MUTED_APPS} muted applications are supported."
            ));
        }
        self.muted_apps.push(normalized);
        Ok(true)
    }

    /// Removes one muted key. Returns `Ok(true)` when a key was removed,
    /// `Ok(false)` when it was not muted.
    pub fn unmute_observed_app(&mut self, key: &str) -> Result<bool, String> {
        let normalized = normalize_muted_app_key(key).ok_or_else(|| {
            "Use a canonical application key to restore an observed app.".to_string()
        })?;
        let before = self.muted_apps.len();
        self.muted_apps.retain(|existing| existing != &normalized);
        Ok(self.muted_apps.len() != before)
    }

    /// The explicit Smart Auto decision for one profile id or canonical
    /// app key, when the owner has made one.
    pub fn auto_show_override(&self, key: &str) -> Option<AutoShowVisibility> {
        self.auto_show_overrides.get(key).copied()
    }

    /// Records (`Some`) or clears (`None`) one explicit Smart Auto decision.
    /// Returns `Ok(true)` when the map changed. Keys must be profile ids or
    /// canonical app keys; anything else is rejected rather than stored.
    pub fn set_auto_show_override(
        &mut self,
        key: &str,
        visibility: Option<AutoShowVisibility>,
    ) -> Result<bool, String> {
        let key = key.trim();
        if !is_valid_auto_show_key(key) {
            return Err(
                "Use a canonical application key or profile id for a Smart Auto override."
                    .to_string(),
            );
        }
        match visibility {
            Some(visibility) => {
                if self.auto_show_overrides.get(key) == Some(&visibility) {
                    return Ok(false);
                }
                if !self.auto_show_overrides.contains_key(key)
                    && self.auto_show_overrides.len() >= MAX_AUTO_SHOW_OVERRIDES
                {
                    return Err(format!(
                        "At most {MAX_AUTO_SHOW_OVERRIDES} Smart Auto overrides are supported."
                    ));
                }
                self.auto_show_overrides.insert(key.to_string(), visibility);
                Ok(true)
            }
            None => Ok(self.auto_show_overrides.remove(key).is_some()),
        }
    }

    /// Sets one profile's priority wherever it is stored (built-in
    /// override, custom profile, or universal rule). Returns false for
    /// unknown profiles or out-of-range values.
    pub fn set_profile_priority(&mut self, profile_id: &str, priority: i32) -> bool {
        if !(MIN_PRIORITY..=MAX_PRIORITY).contains(&priority) {
            return false;
        }
        if BUILTIN_PROFILE_IDS.contains(&profile_id) {
            self.override_entry(profile_id).priority = Some(priority);
            return true;
        }
        if let Some(profile) = self
            .custom_profiles
            .iter_mut()
            .find(|profile| profile.id == profile_id)
        {
            profile.priority = priority;
            return true;
        }
        if let Some(app) = self
            .universal_apps
            .iter_mut()
            .find(|app| app.profile_id() == profile_id)
        {
            app.priority = priority;
            return true;
        }
        false
    }

    /// Deterministic profile order used by priority fallback and the
    /// Configured list: priority descending, then display name, then id.
    pub fn ordered_profile_ids(&self) -> Vec<String> {
        let registry = crate::registry::Registry::build(self);
        let mut profiles: Vec<_> = registry.all().iter().collect();
        profiles.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| {
                    a.display_name
                        .to_ascii_lowercase()
                        .cmp(&b.display_name.to_ascii_lowercase())
                })
                .then_with(|| a.id.cmp(&b.id))
        });
        profiles.iter().map(|profile| profile.id.clone()).collect()
    }

    /// Moves one profile one step up (higher priority) or down in the
    /// deterministic order, then renumbers every priority across the
    /// full range so relative order is strictly preserved elsewhere.
    /// Returns `Ok(true)` when the order changed.
    pub fn move_profile_priority(
        &mut self,
        profile_id: &str,
        direction: PriorityMove,
    ) -> Result<bool, String> {
        let mut order = self.ordered_profile_ids();
        let Some(index) = order.iter().position(|id| id == profile_id) else {
            return Err("Unknown application profile.".to_string());
        };
        let target = match direction {
            PriorityMove::Up => {
                if index == 0 {
                    return Ok(false);
                }
                index - 1
            }
            PriorityMove::Down => {
                if index + 1 >= order.len() {
                    return Ok(false);
                }
                index + 1
            }
        };
        order.swap(index, target);
        let count = order.len();
        if count < 2 {
            return Ok(false);
        }
        let span = i64::from(MAX_PRIORITY - MIN_PRIORITY);
        for (rank, id) in order.iter().enumerate() {
            let priority =
                MIN_PRIORITY + (span - (rank as i64 * span) / ((count - 1) as i64)) as i32;
            // Every id came from the registry built from this config, so
            // a miss here would mean the config changed under us.
            debug_assert!(self.set_profile_priority(id, priority));
        }
        Ok(true)
    }
}

/// Direction for one-step priority reordering in the Configured list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PriorityMove {
    Up,
    Down,
}

/// Normalizes a muted-app candidate to a canonical lowercase key, or
/// `None` when it is not a safe local identity. Path separators and
/// whitespace are rejected so a key can never smuggle a filesystem path.
pub fn normalize_muted_app_key(key: &str) -> Option<String> {
    let normalized = key.trim().to_ascii_lowercase();
    if normalized.is_empty()
        || normalized
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
        || normalized.contains('\\')
        || normalized.contains('/')
        || !crate::identity::is_valid_app_key(&normalized)
    {
        return None;
    }
    Some(normalized)
}

/// Whether a Smart Auto override key is a safe local identity: a profile
/// id (configured apps) or a canonical app key (observed running apps).
/// Keys never contain paths, so they cannot smuggle filesystem locations.
pub fn is_valid_auto_show_key(key: &str) -> bool {
    if key.is_empty()
        || key
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\' || c == '/')
    {
        return false;
    }
    is_valid_profile_id(key) || crate::identity::is_valid_app_key(key)
}

fn sanitize_auto_show_overrides(
    values: &BTreeMap<String, AutoShowVisibility>,
) -> BTreeMap<String, AutoShowVisibility> {
    let mut out = BTreeMap::new();
    for (key, visibility) in values {
        if is_valid_auto_show_key(key) {
            out.insert(key.clone(), *visibility);
        }
        if out.len() >= MAX_AUTO_SHOW_OVERRIDES {
            break;
        }
    }
    out
}

fn sanitize_muted_app_keys(values: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for value in values {
        let Some(normalized) = normalize_muted_app_key(value) else {
            continue;
        };
        if seen.insert(normalized.clone()) {
            out.push(normalized);
        }
        if out.len() >= MAX_MUTED_APPS {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_background_preview_and_detect_amwin_keys_are_ignored() {
        let legacy = r#"{
            "version": 2,
            "backgroundPreview": {"version": 1, "background": true, "startup": true, "tray": true},
            "compatibility": {"detectAmwin": true, "autoPauseWithAmwin": false}
        }"#;
        let loaded: Config = serde_json::from_str(legacy).unwrap();
        let wire = serde_json::to_string(&loaded).unwrap();
        assert!(!wire.contains("backgroundPreview"), "wire: {wire}");
        assert!(!wire.contains("detectAmwin"), "wire: {wire}");
        assert!(validate_config(&loaded).is_empty());
        assert!(!loaded.compatibility.auto_pause_with_amwin);
    }

    #[test]
    fn legacy_idle_is_migrated_into_canonical_idle_detection() {
        let legacy = r#"{"version":2,"idle":{"enabled":true,"timeoutSecs":900}}"#;
        let loaded: Config = serde_json::from_str(legacy).unwrap();
        let (migrated, issues) = sanitize_config(loaded);
        assert!(migrated.idle_detection.enabled);
        assert_eq!(migrated.idle_detection.timeout_minutes, 15);
        assert!(issues.iter().any(|issue| issue.field == "idleDetection"));
        assert!(!Config::default().idle_detection.enabled);
        assert!(validate_config(&migrated).is_empty());

        let timeout_only = r#"{"version":2,"idle":{"enabled":false,"timeoutSecs":1800}}"#;
        let loaded: Config = serde_json::from_str(timeout_only).unwrap();
        let (migrated, _) = sanitize_config(loaded);
        assert!(!migrated.idle_detection.enabled);
        assert_eq!(migrated.idle_detection.timeout_minutes, 30);

        let both = r#"{"version":2,"idle":{"enabled":true,"timeoutSecs":600},"idleDetection":{"enabled":true,"timeoutMinutes":45}}"#;
        let loaded: Config = serde_json::from_str(both).unwrap();
        let (migrated, _) = sanitize_config(loaded);
        assert!(migrated.idle_detection.enabled);
        assert_eq!(migrated.idle_detection.timeout_minutes, 45);

        let mut config = Config::default();
        config.idle_detection.enabled = true;
        config.idle_detection.timeout_minutes = 30;
        let wire = serde_json::to_string(&config).unwrap();
        assert!(
            wire.contains("\"idleDetection\""),
            "wire key drifted: {wire}"
        );
        assert!(!wire.contains("\"idle\":"));
        assert!(wire.contains("\"timeoutMinutes\":30"));
        let parsed: Config = serde_json::from_str(&wire).unwrap();
        assert_eq!(parsed.idle_detection, config.idle_detection);
    }

    #[test]
    fn smart_afk_gate_off_never_pauses_on_pauses_past_threshold_and_resumes() {
        let off = IdleDetectionConfig {
            enabled: false,
            timeout_minutes: 15,
        };
        // OFF: no measured idle duration (however large) ever activates.
        assert!(!off.is_active(None));
        assert!(!off.is_active(Some(0)));
        assert!(!off.is_active(Some(60 * 60 * 24)));

        let on = IdleDetectionConfig {
            enabled: true,
            timeout_minutes: 15,
        };
        assert!(!on.is_active(None), "unknown idle must never pause");
        assert!(!on.is_active(Some(14 * 60 + 59)));
        assert!(on.is_active(Some(15 * 60)), "threshold is inclusive");
        assert!(on.is_active(Some(15 * 60 + 1)));
        // User returns: idle resets, gate clears on the next measurement.
        assert!(!on.is_active(Some(0)));
        assert!(!on.is_active(Some(30)));

        assert!(!off.is_active_ms(60 * 60_000));
        assert!(!on.is_active_ms(14 * 60_000 + 59_999));
        assert!(on.is_active_ms(15 * 60_000));
        assert!(!on.is_active_ms(0));
    }

    #[test]
    fn smart_afk_timeout_is_validated_and_sanitized_to_range() {
        let mut config = Config::default();
        config.idle_detection.timeout_minutes = 0;
        assert!(validate_config(&config)
            .iter()
            .any(|issue| issue.field == "idleDetection.timeoutMinutes"));
        let (sanitized, issues) = sanitize_config(config);
        assert_eq!(sanitized.idle_detection.timeout_minutes, 1);
        assert!(issues
            .iter()
            .any(|issue| issue.field == "idleDetection.timeoutMinutes"));

        let mut config = Config::default();
        config.idle_detection.enabled = true;
        config.idle_detection.timeout_minutes = 999;
        let (sanitized, _) = sanitize_config(config);
        assert_eq!(sanitized.idle_detection.timeout_minutes, 240);
        assert!(sanitized.idle_detection.enabled);
    }

    #[test]
    fn legacy_config_without_muted_apps_deserializes_cleanly() {
        let legacy = r#"{"version":2,"idle":{"enabled":true,"timeoutSecs":900}}"#;
        let loaded: Config = serde_json::from_str(legacy).unwrap();
        assert!(loaded.muted_apps.is_empty());
        let wire = serde_json::to_string(&loaded).unwrap();
        assert!(
            wire.contains("\"mutedApps\":[]"),
            "wire key drifted: {wire}"
        );
    }

    #[test]
    fn mute_dedupes_normalizes_caps_and_unmute_restores() {
        let mut config = Config::default();
        assert!(config
            .mute_observed_app(" exe:Discord.EXE#Discord ")
            .unwrap());
        assert!(!config.mute_observed_app("exe:discord.exe#discord").unwrap());
        assert!(config.is_muted_app("EXE:DISCORD.EXE#DISCORD"));
        assert_eq!(
            config.muted_apps,
            vec!["exe:discord.exe#discord".to_string()]
        );
        assert!(config
            .mute_observed_app("pkg:microsoft.windows_terminal_8wekyb3d8bbwe")
            .unwrap());
        assert!(config.mute_observed_app("not-a-key").is_err());
        assert!(config
            .mute_observed_app(r"exe:C:\apps\terminal.exe")
            .is_err());
        assert!(config
            .unmute_observed_app("exe:discord.exe#discord")
            .unwrap());
        assert!(!config
            .unmute_observed_app("exe:discord.exe#discord")
            .unwrap());
        assert!(!config.is_muted_app("exe:discord.exe#discord"));

        let mut full = Config::default();
        for index in 0..MAX_MUTED_APPS {
            assert!(full
                .mute_observed_app(&format!("exe:app{index}.exe"))
                .unwrap());
        }
        assert!(full.mute_observed_app("exe:one-more.exe").is_err());
        assert_eq!(full.muted_apps.len(), MAX_MUTED_APPS);
    }

    #[test]
    fn muted_apps_are_validated_and_sanitized_on_load() {
        let config = Config {
            muted_apps: vec![
                "Exe:Terminal.EXE".to_string(),
                "exe:terminal.exe".to_string(),
                "bad key".to_string(),
                r"exe:C:\path\app.exe".to_string(),
            ],
            ..Default::default()
        };
        let issues = validate_config(&config);
        assert!(issues
            .iter()
            .any(|issue| issue.field.starts_with("mutedApps")));
        let (sanitized, warnings) = sanitize_config(config);
        assert_eq!(sanitized.muted_apps, vec!["exe:terminal.exe".to_string()]);
        assert!(warnings.iter().any(|issue| issue.field == "mutedApps"));
        assert!(validate_config(&sanitized)
            .iter()
            .all(|issue| !issue.field.starts_with("mutedApps")));
    }

    #[test]
    fn priority_move_renumbers_deterministically_and_persists_in_sources() {
        let mut config = Config::default();
        let builtin = BUILTIN_PROFILE_IDS[0].to_string();
        config.custom_profiles.push(CustomProfile {
            id: "fixture-editor".to_string(),
            display_name: "Fixture Editor".to_string(),
            process_names: vec!["fixture.exe".to_string()],
            enabled: true,
            priority: 95,
            ..CustomProfile::default()
        });
        config.universal_apps.push(UniversalApp {
            key: "exe:fixture.exe#acme".to_string(),
            display_name: "Fixture Universal".to_string(),
            exe_names: vec!["fixture.exe".to_string()],
            enabled: true,
            priority: 85,
            ..UniversalApp::default()
        });
        let universal_id = config.universal_apps[0].profile_id();
        let before = config.ordered_profile_ids();
        let fixture_pos = before.iter().position(|id| id == "fixture-editor").unwrap();
        assert!(config
            .move_profile_priority("fixture-editor", PriorityMove::Up)
            .unwrap());
        let after = config.ordered_profile_ids();
        assert_eq!(after.len(), before.len());
        assert_eq!(after[fixture_pos - 1], "fixture-editor");
        assert_eq!(after[fixture_pos], before[fixture_pos - 1]);
        // Every other relative pair keeps its order.
        let mut expected: Vec<_> = before.clone();
        expected.swap(fixture_pos, fixture_pos - 1);
        assert_eq!(after, expected);
        // Values were renumbered strictly descending and written back to
        // each storage source.
        let priorities: Vec<i32> = after
            .iter()
            .map(|id| {
                let registry = crate::registry::Registry::build(&config);
                registry.get(id).unwrap().priority
            })
            .collect();
        assert!(priorities.windows(2).all(|pair| pair[0] > pair[1]));
        assert!(
            config
                .custom_profiles
                .iter()
                .find(|p| p.id == "fixture-editor")
                .unwrap()
                .priority
                > 95
        );
        assert!(
            config
                .universal_apps
                .iter()
                .find(|app| app.profile_id() == universal_id)
                .unwrap()
                .priority
                <= MAX_PRIORITY
        );
        // Moving the top profile up is a no-op; unknown ids are rejected.
        assert!(!config
            .move_profile_priority(&after[0].clone(), PriorityMove::Up)
            .unwrap());
        assert!(config
            .move_profile_priority("no-such-profile", PriorityMove::Down)
            .is_err());
        // set_profile_priority reaches built-in overrides too.
        assert!(config.set_profile_priority(&builtin, 123));
        assert_eq!(config.profile_overrides[&builtin].priority, Some(123));
        assert!(!config.set_profile_priority(&builtin, MAX_PRIORITY + 1));
        let _ = universal_id;
    }

    #[test]
    fn default_config_is_valid() {
        let issues = validate_config(&Config::default());
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(Config::default().version, 2);
        assert!(Config::default().universal_apps.is_empty());
        assert!(!Config::default().experience.onboarding_completed);
    }

    #[test]
    fn absent_consent_defaults_off_and_never_pairs() {
        let consent = DurableConsent::default();
        assert!(!consent.granted);
        assert_eq!(consent.version, CONSENT_VERSION);
        assert_eq!(consent.valid_pair(None), None);
        assert_eq!(consent.valid_pair(Some("111111111111111111")), None);
        assert!(!consent.is_valid_for(None));
    }

    #[test]
    fn granted_consent_pairs_for_its_identity_only() {
        let consent = DurableConsent::granted_for("111111111111111111", 1_700_000_000_000);
        assert_eq!(
            consent.valid_pair(Some("111111111111111111")),
            Some(("111111111111111111", CURRENT_CONSENT_POLICY_REVISION))
        );
        assert_eq!(
            consent.valid_pair(None),
            Some(("111111111111111111", CURRENT_CONSENT_POLICY_REVISION))
        );
        // A grant for one identity never covers another.
        assert_eq!(consent.valid_pair(Some("222222222222222222")), None);
        // Serialized roundtrip keeps the pair.
        let wire = serde_json::to_string(&consent).unwrap();
        let parsed: DurableConsent = serde_json::from_str(&wire).unwrap();
        assert_eq!(parsed, consent);
    }

    #[test]
    fn partial_stale_and_unsupported_consent_fails_closed() {
        // Partial record: granted flag present, identity/timestamp missing.
        let partial: DurableConsent =
            serde_json::from_str(r#"{"version":1,"granted":true}"#).unwrap();
        assert_eq!(partial.valid_pair(None), None);

        let mut stale = DurableConsent::granted_for("111111111111111111", 100);
        stale.policy_revision = CURRENT_CONSENT_POLICY_REVISION - 1;
        assert_eq!(stale.valid_pair(None), None, "stale revision must not pair");

        let mut future = DurableConsent::granted_for("111111111111111111", 100);
        future.version = CONSENT_VERSION + 1;
        assert_eq!(
            future.valid_pair(None),
            None,
            "unsupported version must not pair"
        );

        let mut malformed = DurableConsent::granted_for("not-an-app-id", 100);
        malformed.app_id = Some("not-an-app-id".into());
        assert_eq!(malformed.valid_pair(None), None);

        let mut timeless = DurableConsent::granted_for("111111111111111111", 100);
        timeless.granted_at = None;
        assert_eq!(timeless.valid_pair(None), None);

        assert_eq!(DurableConsent::revoked().valid_pair(None), None);
    }

    #[test]
    fn universal_application_validation_rejects_duplicates_and_bad_keys() {
        let mut config = Config::default();
        let app = UniversalApp {
            key: "exe:studio.exe#acme".into(),
            display_name: "Studio".into(),
            exe_names: vec!["studio.exe".into()],
            enabled: true,
            ..Default::default()
        };
        config.universal_apps = vec![app.clone(), app.clone()];
        let issues = validate_config(&config);
        assert!(issues
            .iter()
            .any(|issue| issue.message.contains("duplicate")));

        config.universal_apps[0].key = "../etc/passwd".into();
        let issues = validate_config(&config);
        assert!(issues.iter().any(|issue| issue.field.ends_with(".key")));

        config.universal_apps[0].key = "exe:studio.exe#acme".into();
        config.universal_apps[0].exe_names = vec![r"C:\Studio.exe".into()];
        let issues = validate_config(&config);
        assert!(issues
            .iter()
            .any(|issue| issue.message.contains("executable file name")));
    }

    #[test]
    fn universal_application_is_dropped_when_it_has_no_usable_executable() {
        let mut config = Config::default();
        config.universal_apps.push(UniversalApp {
            key: "exe:nothing.exe".into(),
            display_name: "Nothing".into(),
            exe_names: vec!["bad path\\app.exe".into()],
            enabled: true,
            ..Default::default()
        });
        let (config, issues) = sanitize_config(config);
        assert!(config.universal_apps.is_empty());
        assert!(issues
            .iter()
            .any(|issue| issue.message.contains("no usable")));
    }

    #[test]
    fn universal_approval_survives_a_v1_configuration_migration() {
        let v1 = serde_json::json!({
            "version": 1,
            "discord": {"mode": "mock"},
            "selection": {"mode": "foreground"}
        });
        let parsed: Config = serde_json::from_value(v1).unwrap();
        let (config, issues) = sanitize_config(parsed);
        assert_eq!(config.version, 2);
        assert!(config.universal_apps.is_empty());
        assert!(config.discovery.show_running_apps);
        assert!(issues
            .iter()
            .any(|issue| issue.message.contains("migrated")));
    }

    #[test]
    fn pinned_universal_profile_survives_sanitization() {
        let mut config = Config::default();
        let app = UniversalApp {
            key: "exe:studio.exe#acme".into(),
            display_name: "Studio".into(),
            exe_names: vec!["studio.exe".into()],
            enabled: true,
            ..Default::default()
        };
        let profile_id = app.profile_id();
        config.universal_apps.push(app);
        config.selection.mode = SelectionMode::Pinned;
        config.selection.pinned_profile_id = Some(profile_id.clone());
        let (config, _) = sanitize_config(config);
        assert_eq!(config.selection.mode, SelectionMode::Pinned);
        assert_eq!(
            config.selection.pinned_profile_id.as_deref(),
            Some(profile_id.as_str())
        );
    }

    #[test]
    fn live_mode_without_custom_id_resolves_to_builtin() {
        // Fresh installs need zero Developer Portal setup: Live is valid
        // with no custom ID because resolution falls back to the built-in.
        let mut config = Config::default();
        config.discord.mode = TransportMode::Live;
        assert!(config.discord.app_id.is_none());
        let issues = validate_config(&config);
        assert!(
            !issues.iter().any(|i| i.field == "discord.appId"),
            "live mode must not require a custom ID: {issues:?}"
        );
        assert_eq!(
            config.discord.effective_app_id(),
            DEFAULT_DISCORD_APPLICATION_ID
        );
        assert!(config.discord.uses_builtin_app_id());
        assert!(config.uses_builtin_discord_app_id());
        assert_eq!(
            config.discord_app_id_for("vscode").as_deref(),
            Some(DEFAULT_DISCORD_APPLICATION_ID)
        );
    }

    #[test]
    fn fresh_install_resolves_builtin_and_custom_override_survives() {
        assert!(is_valid_app_id(DEFAULT_DISCORD_APPLICATION_ID));
        assert_eq!(DEFAULT_DISCORD_APPLICATION_ID, "1577898853691293777");

        // Fresh install: storage stays clean (None), resolution is built-in.
        let mut config = Config::default();
        assert!(config.discord.app_id.is_none());
        assert!(config.discord.uses_builtin_app_id());
        assert_eq!(
            config.discord.effective_app_id(),
            DEFAULT_DISCORD_APPLICATION_ID
        );

        // Custom override wins and survives a serialize round-trip (upgrade).
        config.discord.app_id = Some("123456789012345678".into());
        assert!(!config.discord.uses_builtin_app_id());
        assert!(!config.uses_builtin_discord_app_id());
        assert_eq!(config.discord.effective_app_id(), "123456789012345678");
        let wire = serde_json::to_string(&config).unwrap();
        let mut parsed: Config = serde_json::from_str(&wire).unwrap();
        assert_eq!(parsed.discord.app_id.as_deref(), Some("123456789012345678"));
        assert_eq!(parsed.discord.effective_app_id(), "123456789012345678");

        // Resetting to built-in is just clearing the override.
        parsed.discord.app_id = None;
        assert_eq!(
            parsed.discord.effective_app_id(),
            DEFAULT_DISCORD_APPLICATION_ID
        );

        // Blank/invalid stored values resolve to built-in defensively.
        let mut blank = Config::default();
        blank.discord.app_id = Some("  ".into());
        assert_eq!(
            blank.discord.effective_app_id(),
            DEFAULT_DISCORD_APPLICATION_ID
        );
        let mut invalid = Config::default();
        invalid.discord.app_id = Some("abc".into());
        assert!(validate_config(&invalid)
            .iter()
            .any(|i| i.field == "discord.appId"));
        let (sanitized, _) = sanitize_config(invalid);
        assert!(sanitized.discord.app_id.is_none());
        assert_eq!(
            sanitized.discord.effective_app_id(),
            DEFAULT_DISCORD_APPLICATION_ID
        );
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
        config.idle_detection.timeout_minutes = 0;
        config.reconnect.jitter_percent = 99;
        let (config, _) = sanitize_config(config);
        assert_eq!(config.selection.switch_debounce_ms, 250);
        assert_eq!(config.idle_detection.timeout_minutes, 1);
        assert_eq!(config.reconnect.jitter_percent, 50);
        assert!(validate_config(&config).is_empty());
    }

    #[test]
    fn sanitize_keeps_live_with_builtin_resolution() {
        let mut config = Config::default();
        config.discord.mode = TransportMode::Live;
        let (config, issues) = sanitize_config(config);
        assert_eq!(config.discord.mode, TransportMode::Live);
        assert!(config.discord.app_id.is_none(), "storage stays clean");
        assert!(!issues.iter().any(|i| i.field == "discord.mode"));
        assert_eq!(
            config.discord.effective_app_id(),
            DEFAULT_DISCORD_APPLICATION_ID
        );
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
    fn custom_profile_details_and_state_are_validated_and_sanitized() {
        let mut config = Config::default();
        config.custom_profiles.push(CustomProfile {
            id: "long-text".into(),
            display_name: "Long Text".into(),
            process_names: vec!["long-text.exe".into()],
            customization: PresenceCustomization {
                details: Some("x".repeat(MAX_ACTIVITY_TEXT_CHARS + 1)),
                state: Some("line\nbreak".into()),
                ..Default::default()
            },
            ..Default::default()
        });
        let issues = validate_config(&config);
        assert!(issues
            .iter()
            .any(|issue| issue.field == "customProfiles[0].details"));
        assert!(issues
            .iter()
            .any(|issue| issue.field == "customProfiles[0].state"));

        let (config, _) = sanitize_config(config);
        assert!(validate_config(&config).is_empty());
        let profile = &config.custom_profiles[0];
        assert_eq!(
            profile.details.as_deref().map(|text| text.chars().count()),
            Some(MAX_ACTIVITY_TEXT_CHARS)
        );
        assert_eq!(profile.state.as_deref(), Some("line break"));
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
                customization: PresenceCustomization {
                    discord_app_id: Some("222222222222222222".into()),
                    ..Default::default()
                },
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
        // Clearing the global custom override falls back to the built-in,
        // while the per-profile override still wins.
        config.discord.app_id = None;
        assert_eq!(
            config.discord_app_id_for("vscode").as_deref(),
            Some(DEFAULT_DISCORD_APPLICATION_ID)
        );
        assert_eq!(
            config.discord_app_id_for("opencode").as_deref(),
            Some("222222222222222222")
        );
    }

    #[test]
    fn v210_config_without_icon_url_deserializes_cleanly() {
        let v210_json = r#"{
            "version": 2,
            "profileOverrides": {
                "opencode": {
                    "enabled": true,
                    "priority": 100,
                    "artwork": { "largeImage": "app_opencode" },
                    "bridgeEnabled": false
                }
            },
            "customProfiles": [
                {
                    "id": "my-cad",
                    "displayName": "AutoCAD 2025",
                    "processNames": ["acad.exe"],
                    "category": "creative",
                    "activityLabel": "CAD drafting",
                    "enabled": true,
                    "priority": 50,
                    "showSessionTimer": true,
                    "artwork": {}
                }
            ],
            "universalApps": [
                {
                    "key": "exe:cursor.exe#anysphere",
                    "displayName": "Cursor",
                    "exeNames": ["cursor.exe"],
                    "company": "Anysphere",
                    "category": "development",
                    "activityLabel": "Code editor",
                    "enabled": true,
                    "priority": 60,
                    "showSessionTimer": true,
                    "artwork": {},
                    "addedAtMs": 1760000000000
                }
            ]
        }"#;
        let parsed: Config = serde_json::from_str(v210_json).expect("v2.1.0 config should deserialize");
        assert!(parsed.profile_overrides["opencode"].icon_url.is_none());
        assert!(parsed.profile_overrides["opencode"].buttons.is_empty());
        assert!(parsed.custom_profiles[0].icon_url.is_none());
        assert!(parsed.custom_profiles[0].buttons.is_empty());
        assert!(parsed.universal_apps[0].icon_url.is_none());
        assert!(parsed.universal_apps[0].buttons.is_empty());
        assert!(parsed.check_for_updates);
        assert!(validate_config(&parsed).is_empty());
    }

    #[test]
    fn presence_customization_flattens_without_wire_change() {
        let mut config = Config::default();
        let mut over = ProfileOverride {
            customization: PresenceCustomization {
                details: Some("Override details".into()),
                show_session_timer: Some(false),
                icon_url: Some("https://example.com/icon.png".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        over.artwork.large_image = Some("app_opencode".into());
        over.buttons.push(PresenceButton {
            label: "Docs".into(),
            url: "https://example.com/docs".into(),
        });
        config.profile_overrides.insert("opencode".into(), over);

        let mut custom = CustomProfile {
            id: "custom-one".into(),
            display_name: "Custom One".into(),
            process_names: vec!["custom.exe".into()],
            ..Default::default()
        };
        custom.details = Some("Custom details".into());
        custom.show_session_timer = false;
        custom.artwork.small_image = Some("signal_neutral".into());
        config.custom_profiles.push(custom);

        let mut app = UniversalApp {
            key: "exe:app.exe#acme".into(),
            display_name: "App".into(),
            exe_names: vec!["app.exe".into()],
            enabled: true,
            ..Default::default()
        };
        app.details = Some("App details".into());
        app.state = Some("Idle".into());
        app.discord_app_id = Some("123456789012345678".into());
        config.universal_apps.push(app);

        let wire = serde_json::to_value(&config).unwrap();
        for section in [
            &wire["profileOverrides"]["opencode"],
            &wire["customProfiles"][0],
            &wire["universalApps"][0],
        ] {
            assert!(section.get("customization").is_none());
            assert!(section.get("showSessionTimer").is_some());
        }
        assert_eq!(
            wire["profileOverrides"]["opencode"]["details"],
            "Override details"
        );
        assert_eq!(
            wire["profileOverrides"]["opencode"]["showSessionTimer"],
            false
        );
        assert_eq!(
            wire["profileOverrides"]["opencode"]["artwork"]["largeImage"],
            "app_opencode"
        );
        assert_eq!(
            wire["profileOverrides"]["opencode"]["buttons"][0]["label"],
            "Docs"
        );
        assert_eq!(wire["customProfiles"][0]["details"], "Custom details");
        assert_eq!(wire["customProfiles"][0]["showSessionTimer"], false);
        assert_eq!(
            wire["customProfiles"][0]["artwork"]["smallImage"],
            "signal_neutral"
        );
        assert_eq!(wire["universalApps"][0]["details"], "App details");
        assert_eq!(wire["universalApps"][0]["state"], "Idle");
        assert_eq!(wire["universalApps"][0]["showSessionTimer"], true);
        assert_eq!(
            wire["universalApps"][0]["discordAppId"],
            "123456789012345678"
        );

        let parsed: Config = serde_json::from_value(wire).unwrap();
        assert_eq!(parsed, config);
        assert!(validate_config(&parsed).is_empty());
    }

    #[test]
    fn presence_buttons_validate_constraints_and_sanitize_invalid_entries() {
        let mut config = Config::default();
        config.custom_profiles.push(CustomProfile {
            id: "btn-test".into(),
            display_name: "Button Test".into(),
            process_names: vec!["btn.exe".into()],
            customization: PresenceCustomization {
                buttons: vec![
                    PresenceButton {
                        label: "Valid 1".into(),
                        url: "https://example.com/1".into(),
                    },
                    PresenceButton {
                        label: "   ".into(),
                        url: "https://example.com/empty-label".into(),
                    },
                    PresenceButton {
                        label: "a".repeat(33),
                        url: "https://example.com/long-label".into(),
                    },
                    PresenceButton {
                        label: "Bad URL".into(),
                        url: "http://insecure.example.com".into(),
                    },
                    PresenceButton {
                        label: "Valid 2".into(),
                        url: "https://example.com/2".into(),
                    },
                    PresenceButton {
                        label: "Valid 3 Overflow".into(),
                        url: "https://example.com/3".into(),
                    },
                ],
                ..Default::default()
            },
            ..Default::default()
        });

        let issues = validate_config(&config);
        assert!(issues.iter().any(|i| i.field == "customProfiles[0].buttons"));
        assert!(issues
            .iter()
            .any(|i| i.field == "customProfiles[0].buttons[1].label"));
        assert!(issues
            .iter()
            .any(|i| i.field == "customProfiles[0].buttons[2].label"));
        assert!(issues
            .iter()
            .any(|i| i.field == "customProfiles[0].buttons[3].url"));

        let (sanitized, warn_issues) = sanitize_config(config);
        assert!(warn_issues
            .iter()
            .any(|i| i.field == "customProfiles.btn-test.buttons"));
        assert_eq!(sanitized.custom_profiles[0].buttons.len(), 2);
        assert_eq!(sanitized.custom_profiles[0].buttons[0].label, "Valid 1");
        assert_eq!(sanitized.custom_profiles[0].buttons[1].label, "Valid 2");
        assert!(validate_config(&sanitized).is_empty());
    }

    #[test]
    fn custom_profile_icon_url_rejects_non_https_and_sanitizes_on_load() {
        let mut config = Config::default();
        config.custom_profiles.push(CustomProfile {
            id: "bad-icon".into(),
            display_name: "Bad Icon App".into(),
            process_names: vec!["bad.exe".into()],
            customization: PresenceCustomization {
                icon_url: Some("http://insecure.example.com/icon.png".into()),
                ..Default::default()
            },
            ..Default::default()
        });
        assert!(validate_config(&config)
            .iter()
            .any(|issue| issue.field == "customProfiles[0].iconUrl"));

        let (sanitized, issues) = sanitize_config(config);
        assert!(sanitized.custom_profiles[0].icon_url.is_none());
        assert!(issues
            .iter()
            .any(|issue| issue.field == "customProfiles.bad-icon.iconUrl"));
        assert!(validate_config(&sanitized).is_empty());
    }

    #[test]
    fn v230_config_without_auto_show_fields_migrates_to_manual() {
        // A v2.3.0 file has no Smart Auto keys; it must load as Manual with
        // browsers excluded and every existing value preserved.
        let v230 = r#"{
            "version": 2,
            "discord": {"mode": "mock", "appId": "123456789012345678"},
            "selection": {"mode": "foreground", "pinnedProfileId": null, "switchDebounceMs": 1200, "fallbackToPriority": true},
            "profileOverrides": {"opencode": {"enabled": true, "priority": 100}},
            "universalApps": [
                {
                    "key": "exe:notepad.exe#microsoft-corporation",
                    "displayName": "Notepad",
                    "exeNames": ["notepad.exe"],
                    "company": "Microsoft Corporation",
                    "category": "other",
                    "activityLabel": "Writing",
                    "enabled": true,
                    "priority": 10,
                    "showSessionTimer": true,
                    "artwork": {},
                    "addedAtMs": 1760000000000
                }
            ],
            "mutedApps": ["exe:terminal.exe"]
        }"#;
        let parsed: Config = serde_json::from_str(v230).expect("v2.3.0 config should deserialize");
        assert_eq!(parsed.auto_show_mode, AutoShowMode::Manual);
        assert!(!parsed.smart_auto_include_browsers);
        assert!(parsed.auto_show_overrides.is_empty());
        assert_eq!(parsed.profile_overrides["opencode"].enabled, Some(true));
        assert!(parsed.universal_apps[0].enabled);
        assert_eq!(parsed.muted_apps, vec!["exe:terminal.exe".to_string()]);
        assert!(validate_config(&parsed).is_empty());

        let (migrated, _) = sanitize_config(parsed);
        assert_eq!(migrated.auto_show_mode, AutoShowMode::Manual);
        assert!(validate_config(&migrated).is_empty());

        // The rewritten wire always carries the new keys explicitly.
        let wire = serde_json::to_string(&migrated).unwrap();
        assert!(wire.contains("\"autoShowMode\":\"manual\""), "wire: {wire}");
        assert!(
            wire.contains("\"smartAutoIncludeBrowsers\":false"),
            "wire: {wire}"
        );
        assert!(wire.contains("\"autoShowOverrides\":{}"), "wire: {wire}");
        let reparsed: Config = serde_json::from_str(&wire).unwrap();
        assert_eq!(reparsed, migrated);
    }

    #[test]
    fn auto_show_overrides_round_trip_and_validate() {
        let mut config = Config::default();
        assert!(config
            .set_auto_show_override("exe:notepad.exe", Some(AutoShowVisibility::Mute))
            .unwrap());
        assert!(!config
            .set_auto_show_override("exe:notepad.exe", Some(AutoShowVisibility::Mute))
            .unwrap());
        assert!(config
            .set_auto_show_override("comet", Some(AutoShowVisibility::Allow))
            .unwrap());
        assert_eq!(
            config.auto_show_override("exe:notepad.exe"),
            Some(AutoShowVisibility::Mute)
        );
        assert_eq!(
            config.auto_show_override("comet"),
            Some(AutoShowVisibility::Allow)
        );
        assert!(validate_config(&config).is_empty());

        // Clearing removes the decision; invalid keys are rejected.
        assert!(config
            .set_auto_show_override("exe:notepad.exe", None)
            .unwrap());
        assert!(!config
            .set_auto_show_override("exe:notepad.exe", None)
            .unwrap());
        assert!(config
            .set_auto_show_override(r"exe:C:\apps\app.exe", Some(AutoShowVisibility::Allow))
            .is_err());

        // Serialized round-trip keeps decisions that were recorded.
        config
            .set_auto_show_override("exe:chrome.exe", Some(AutoShowVisibility::Allow))
            .unwrap();
        let wire = serde_json::to_string(&config).unwrap();
        let parsed: Config = serde_json::from_str(&wire).unwrap();
        assert_eq!(
            parsed.auto_show_override("exe:chrome.exe"),
            Some(AutoShowVisibility::Allow)
        );
        assert!(validate_config(&parsed).is_empty());
    }

    #[test]
    fn auto_show_overrides_are_validated_and_sanitized_on_load() {
        let mut config = Config::default();
        config.auto_show_overrides.insert(
            "exe:good.exe".to_string(),
            AutoShowVisibility::Mute,
        );
        config.auto_show_overrides.insert(
            "bad key".to_string(),
            AutoShowVisibility::Allow,
        );
        config.auto_show_overrides.insert(
            r"exe:C:\path\app.exe".to_string(),
            AutoShowVisibility::Allow,
        );
        let issues = validate_config(&config);
        assert!(issues
            .iter()
            .any(|issue| issue.field.starts_with("autoShowOverrides")));

        let (sanitized, warnings) = sanitize_config(config);
        assert_eq!(sanitized.auto_show_overrides.len(), 1);
        assert_eq!(
            sanitized.auto_show_override("exe:good.exe"),
            Some(AutoShowVisibility::Mute)
        );
        assert!(warnings
            .iter()
            .any(|issue| issue.field == "autoShowOverrides"));
        assert!(validate_config(&sanitized).is_empty());
    }

    #[test]
    fn sanitize_filters_custom_process_names_with_is_valid_process_name() {
        let mut config = Config::default();
        config.custom_profiles.push(CustomProfile {
            id: "mixed-names".into(),
            display_name: "Mixed".into(),
            process_names: vec![
                "good.exe".into(),
                r"C:\bad\evil.exe".into(),
                "*.exe".into(),
                "bad\0name.exe".into(),
                "TOOL".into(),
                " ".into(),
            ],
            ..Default::default()
        });
        assert!(!validate_config(&config).is_empty());
        let (sanitized, _) = sanitize_config(config);
        assert_eq!(
            sanitized.custom_profiles[0].process_names,
            vec!["good.exe".to_string(), "tool".to_string()],
            "only validate-clean names survive, lowercased"
        );
        assert!(validate_config(&sanitized).is_empty());
    }

    #[test]
    fn sanitize_enforces_length_and_nul_checks_on_custom_path_fragments() {
        let mut config = Config::default();
        config.custom_profiles.push(CustomProfile {
            id: "path-frags".into(),
            display_name: "Paths".into(),
            process_names: vec!["paths.exe".into()],
            path_contains: vec![
                r"\custom\ok".into(),
                "x".repeat(261),
                "bad\0fragment".into(),
            ],
            exclude_path_contains: vec![
                "y".repeat(261),
                "nul\0here".into(),
                r"\exclude\ok".into(),
            ],
            ..Default::default()
        });
        let (sanitized, _) = sanitize_config(config);
        let profile = &sanitized.custom_profiles[0];
        assert_eq!(profile.path_contains, vec![r"\custom\ok".to_string()]);
        assert_eq!(
            profile.exclude_path_contains,
            vec![r"\exclude\ok".to_string()]
        );
        assert!(validate_config(&sanitized).is_empty());
    }

    #[test]
    fn sanitize_enforces_exe_suffix_and_dedupes_universal_exe_names() {
        let mut config = Config::default();
        config.universal_apps.push(UniversalApp {
            key: "exe:studio.exe#acme".into(),
            display_name: "Studio".into(),
            exe_names: vec![
                "Studio.EXE".into(),
                "studio.exe".into(),
                "no-extension".into(),
                r"bad\path.exe".into(),
                "tool.exe".into(),
            ],
            enabled: true,
            ..Default::default()
        });
        assert!(!validate_config(&config).is_empty());
        let (sanitized, _) = sanitize_config(config);
        assert_eq!(
            sanitized.universal_apps[0].exe_names,
            vec!["studio.exe".to_string(), "tool.exe".to_string()]
        );
        assert!(validate_config(&sanitized).is_empty());
    }

    #[test]
    fn pinned_to_a_dropped_custom_profile_resets_after_sanitization() {
        let mut config = Config::default();
        // Every process name is invalid, so the profile itself is dropped
        // during sanitization and the pin must not survive it.
        config.custom_profiles.push(CustomProfile {
            id: "doomed".into(),
            display_name: "Doomed".into(),
            process_names: vec![r"C:\bad\only.exe".into()],
            ..Default::default()
        });
        config.selection.mode = SelectionMode::Pinned;
        config.selection.pinned_profile_id = Some("doomed".into());
        let (sanitized, issues) = sanitize_config(config);
        assert!(sanitized.custom_profiles.is_empty());
        assert_eq!(sanitized.selection.mode, SelectionMode::Foreground);
        assert!(sanitized.selection.pinned_profile_id.is_none());
        assert!(issues.iter().any(|issue| issue.field == "selection"));
        assert!(validate_config(&sanitized).is_empty());
    }

    #[test]
    fn pinned_beyond_the_universal_cap_resets_after_truncation() {
        let mut config = Config::default();
        for index in 0..=MAX_UNIVERSAL_APPS {
            config.universal_apps.push(UniversalApp {
                key: format!("exe:app{index}.exe"),
                display_name: format!("App {index}"),
                exe_names: vec![format!("app{index}.exe")],
                enabled: true,
                ..Default::default()
            });
        }
        // The last entry sits past MAX_UNIVERSAL_APPS and is truncated away.
        let overflow_id = config.universal_apps.last().unwrap().profile_id();
        config.selection.mode = SelectionMode::Pinned;
        config.selection.pinned_profile_id = Some(overflow_id);
        let (sanitized, _) = sanitize_config(config);
        assert_eq!(sanitized.universal_apps.len(), MAX_UNIVERSAL_APPS);
        assert_eq!(sanitized.selection.mode, SelectionMode::Foreground);
        assert!(sanitized.selection.pinned_profile_id.is_none());
        assert!(validate_config(&sanitized).is_empty());
    }

    #[test]
    fn legacy_privacy_config_defaults_rich_context_off_and_fail_closed() {
        let legacy_json = r#"{
            "showModelNames": true,
            "showReasoning": false,
            "showTaskState": true,
            "allowBridgeMetadata": true
        }"#;
        let privacy: PrivacyConfig = serde_json::from_str(legacy_json).expect("legacy privacy JSON");
        assert!(!privacy.rich_context_enabled);
        assert!(!privacy.show_project_name);
        assert!(!privacy.show_file_name);
        assert!(!privacy.show_activity_detail);
        assert_eq!(
            privacy.to_context_privacy(),
            crate::context::ContextPrivacy::strict()
        );

        let gated = PrivacyConfig {
            rich_context_enabled: false,
            show_project_name: true,
            show_file_name: true,
            show_activity_detail: true,
            ..Default::default()
        };
        assert_eq!(
            gated.to_context_privacy(),
            crate::context::ContextPrivacy::strict(),
            "master switch off must override granular flags"
        );

        let enabled = PrivacyConfig {
            rich_context_enabled: true,
            show_project_name: true,
            show_file_name: false,
            show_activity_detail: true,
            ..Default::default()
        };
        let derived = enabled.to_context_privacy();
        assert!(derived.any_enabled());
        assert!(derived.show_project_name);
        assert!(!derived.show_file_name);
        assert!(derived.show_activity_detail);
    }
}
