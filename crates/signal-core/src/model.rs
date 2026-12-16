//! Shared domain vocabulary. These enums cross the Rust/TypeScript boundary and
//! are serialized as camelCase (or explicit short names for capability levels).

use serde::{Deserialize, Serialize};

use crate::identity::AppSource;

/// Built-in profile identifiers. Custom profiles may not reuse these.
pub const BUILTIN_PROFILE_IDS: &[&str] = &[
    "opencode",
    "codex-desktop",
    "codex-cli",
    "antigravity",
    "commandcode",
    "hermes",
    "deepseek-harness",
    "claude-code",
    "orca",
    "vscode",
    "blender",
    "figma",
    "github-desktop",
    "comet",
];

/// How much verified information SIGNAL has for an application.
///
/// L1: process presence only. L2: verified workspace/activity metadata from a
/// documented local surface. L3: verified model/reasoning/session metadata.
/// Levels are capabilities, never claims about a specific session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CapabilityLevel {
    #[serde(rename = "L1")]
    L1,
    #[serde(rename = "L2")]
    L2,
    #[serde(rename = "L3")]
    L3,
}

impl CapabilityLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            CapabilityLevel::L1 => "L1",
            CapabilityLevel::L2 => "L2",
            CapabilityLevel::L3 => "L3",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Agent,
    Development,
    Creative,
    Browser,
    Other,
}

impl Category {
    pub fn is_agent(self) -> bool {
        matches!(self, Category::Agent)
    }
}

/// Which local integration (if any) can supply L2/L3 metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AdapterKind {
    ProcessOnly,
    OpenCode,
    ClaudeCode,
    Codex,
    GenericBridge,
}

impl AdapterKind {
    pub fn supports_bridge(self) -> bool {
        !matches!(self, AdapterKind::ProcessOnly)
    }

    pub fn bridge_id(self) -> Option<&'static str> {
        match self {
            AdapterKind::ProcessOnly => None,
            AdapterKind::OpenCode => Some("opencode"),
            AdapterKind::ClaudeCode => Some("claude-code"),
            AdapterKind::Codex => Some("codex"),
            AdapterKind::GenericBridge => Some("generic"),
        }
    }
}

/// Arbitration policy. `Paused` is the emergency stop: detection continues,
/// nothing is published.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SelectionMode {
    #[default]
    Foreground,
    ActiveAgent,
    Priority,
    Pinned,
    Paused,
}

/// Why the current activity was selected. Shown in the UI so the decision is
/// never mysterious.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SelectionSource {
    Foreground,
    ActiveAgent,
    Priority,
    Pinned,
    Paused,
}

impl SelectionSource {
    pub fn label(self) -> &'static str {
        match self {
            SelectionSource::Foreground => "Foreground application",
            SelectionSource::ActiveAgent => "Active coding agent",
            SelectionSource::Priority => "Priority order",
            SelectionSource::Pinned => "Pinned by you",
            SelectionSource::Paused => "Paused",
        }
    }
}

/// A running application aggregated from one or more processes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedApp {
    pub profile_id: String,
    pub display_name: String,
    pub category: Category,
    pub activity_label: String,
    pub capability: CapabilityLevel,
    pub bridge_supported: bool,
    pub bridge_enabled: bool,
    pub enabled: bool,
    pub priority: i32,
    pub running: bool,
    pub process_count: u32,
    pub session_start_ms: Option<i64>,
    pub foreground: bool,
    pub bridged: bool,
    pub bridge_status: String,
    pub integration: String,
    pub integration_configured: bool,
    /// Suggested asset key for the owner-uploaded icon. Not sent automatically.
    pub recommended_artwork_key: Option<String>,
    /// Canonical local key for a user-approved universal application.
    pub app_key: Option<String>,
    /// Where the profile came from. Built-in and custom profiles are unchanged.
    pub source: AppSource,
}

/// Whether Discord has acknowledged the undocumented dynamic activity title.
///
/// `Unknown` is honest for simulated mode and before the first live
/// acknowledgement. `Acknowledged` means Discord accepted a frame containing
/// `activity.name`; it does not guarantee every client renders it.
/// `Unsupported` means a named frame was rejected and SIGNAL fell back to the
/// registered application identity for the rest of the process lifetime.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DynamicNameStatus {
    #[default]
    Unknown,
    Acknowledged,
    Unsupported,
}

/// Runtime health of the transport, surfaced to the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Handshaking,
    Ready,
    Backoff,
    MockReady,
    Error,
}

impl ConnectionState {
    pub fn is_ready(self) -> bool {
        matches!(self, ConnectionState::Ready | ConnectionState::MockReady)
    }
}
