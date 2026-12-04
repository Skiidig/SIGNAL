//! Optional local metadata bridge for documented agent integrations.
//!
//! A bridge is a small JSON file written by a user-installed plugin or hook.
//! SIGNAL never installs hooks itself. The schema deliberately has no field for
//! prompts, transcripts, project names, paths, or terminal output, and reports
//! containing such keys are rejected rather than partially parsed.

use serde::{Deserialize, Serialize};

use crate::model::CapabilityLevel;
use crate::privacy::{redact_sensitive, sanitize_single_line};

pub const BRIDGE_SCHEMA_VERSION: u32 = 1;
pub const MAX_BRIDGE_BYTES: usize = 4096;
pub const MAX_BRIDGE_AGE_MS: i64 = 15 * 60 * 1000;

/// Keys that must never appear in a bridge report. If a plugin sends them, the
/// report is rejected outright so sensitive content cannot linger in memory.
const FORBIDDEN_KEYS: &[&str] = &[
    "prompt",
    "prompts",
    "messages",
    "transcript",
    "transcriptPath",
    "conversation",
    "response",
    "completion",
    "project",
    "projectName",
    "repo",
    "repository",
    "workspace",
    "workspacePath",
    "cwd",
    "path",
    "file",
    "filename",
    "title",
    "windowTitle",
    "command",
    "argv",
    "output",
    "stdout",
    "stderr",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentState {
    Idle,
    Working,
    Waiting,
    Unknown,
}

impl AgentState {
    pub fn label(self) -> Option<&'static str> {
        match self {
            AgentState::Idle => Some("Idle"),
            AgentState::Working => Some("Working"),
            AgentState::Waiting => Some("Waiting for input"),
            AgentState::Unknown => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningLevel {
    Low,
    Medium,
    High,
    #[serde(rename = "extra-high", alias = "xhigh", alias = "extraHigh")]
    ExtraHigh,
    Unknown,
}

impl ReasoningLevel {
    pub fn label(self) -> Option<&'static str> {
        match self {
            ReasoningLevel::Low => Some("Low reasoning"),
            ReasoningLevel::Medium => Some("Medium reasoning"),
            ReasoningLevel::High => Some("High reasoning"),
            ReasoningLevel::ExtraHigh => Some("Extra-high reasoning"),
            ReasoningLevel::Unknown => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeReport {
    pub v: u32,
    pub adapter: String,
    #[serde(rename = "updatedAt", alias = "updatedAtMs")]
    pub updated_at_ms: i64,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning: Option<ReasoningLevel>,
    #[serde(default)]
    pub state: Option<AgentState>,
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeMetadata {
    pub adapter: String,
    pub updated_at_ms: i64,
    pub model: Option<String>,
    pub reasoning: Option<ReasoningLevel>,
    pub state: Option<AgentState>,
    pub session_id: Option<String>,
}

impl BridgeMetadata {
    pub fn is_fresh(&self, now_ms: i64) -> bool {
        let age = now_ms.saturating_sub(self.updated_at_ms);
        (0..=MAX_BRIDGE_AGE_MS).contains(&age)
    }

    /// Only fresh, verified fields count. The declared profile capability is a
    /// ceiling; this value is what is actually available right now.
    pub fn available_capability(&self) -> CapabilityLevel {
        if self.model.is_some() || self.reasoning.is_some() {
            CapabilityLevel::L3
        } else if self.state.is_some() {
            CapabilityLevel::L2
        } else {
            CapabilityLevel::L1
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeError {
    TooLarge,
    InvalidJson,
    UnsupportedVersion,
    AdapterMismatch,
    ForbiddenField(String),
    InvalidTimestamp,
    Stale,
    InvalidField(&'static str),
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BridgeError::TooLarge => write!(f, "bridge report is too large"),
            BridgeError::InvalidJson => write!(f, "bridge report is not valid JSON"),
            BridgeError::UnsupportedVersion => write!(f, "bridge report version is unsupported"),
            BridgeError::AdapterMismatch => write!(f, "bridge report is for a different adapter"),
            BridgeError::ForbiddenField(field) => {
                write!(f, "bridge report contains a forbidden field: {field}")
            }
            BridgeError::InvalidTimestamp => write!(f, "bridge report timestamp is invalid"),
            BridgeError::Stale => write!(f, "bridge report is stale"),
            BridgeError::InvalidField(field) => write!(f, "bridge field is invalid: {field}"),
        }
    }
}

impl std::error::Error for BridgeError {}

/// Parse and validate bridge bytes. `expected_adapter` is the profile's bridge
/// id; `now_ms` makes freshness deterministic in tests.
pub fn parse_bridge_report(
    bytes: &[u8],
    expected_adapter: &str,
    now_ms: i64,
) -> Result<BridgeMetadata, BridgeError> {
    if bytes.len() > MAX_BRIDGE_BYTES {
        return Err(BridgeError::TooLarge);
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| BridgeError::InvalidJson)?;
    let object = value.as_object().ok_or(BridgeError::InvalidJson)?;

    for key in FORBIDDEN_KEYS {
        if object.contains_key(*key) {
            return Err(BridgeError::ForbiddenField((*key).to_string()));
        }
    }

    let report: BridgeReport =
        serde_json::from_value(value).map_err(|_| BridgeError::InvalidJson)?;

    if report.v != BRIDGE_SCHEMA_VERSION {
        return Err(BridgeError::UnsupportedVersion);
    }
    if report.adapter != expected_adapter {
        return Err(BridgeError::AdapterMismatch);
    }
    if report.updated_at_ms <= 0 || report.updated_at_ms > now_ms + 60_000 {
        return Err(BridgeError::InvalidTimestamp);
    }
    if now_ms.saturating_sub(report.updated_at_ms) > MAX_BRIDGE_AGE_MS {
        return Err(BridgeError::Stale);
    }

    let model = report.model.map(|raw| {
        let cleaned = redact_sensitive(&raw);
        sanitize_single_line(&cleaned, 64).ok_or(BridgeError::InvalidField("model"))
    });
    let model = match model {
        Some(Ok(value)) => Some(value),
        Some(Err(err)) => return Err(err),
        None => None,
    };

    let session_id = match report.session_id {
        Some(raw) => {
            let cleaned =
                sanitize_single_line(&raw, 128).ok_or(BridgeError::InvalidField("sessionId"))?;
            if !cleaned
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
            {
                return Err(BridgeError::InvalidField("sessionId"));
            }
            Some(cleaned)
        }
        None => None,
    };

    Ok(BridgeMetadata {
        adapter: report.adapter,
        updated_at_ms: report.updated_at_ms,
        model,
        reasoning: report
            .reasoning
            .filter(|level| *level != ReasoningLevel::Unknown),
        state: report.state.filter(|state| *state != AgentState::Unknown),
        session_id,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BridgeStatus {
    Disabled,
    NotConfigured,
    Missing,
    Stale,
    Invalid,
    Fresh,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(adapter: &str, updated: i64) -> String {
        format!(
            r#"{{"v":1,"adapter":"{adapter}","updatedAt":{updated},"model":"GPT-5.2","reasoning":"high","state":"working","sessionId":"abc-123"}}"#
        )
    }

    #[test]
    fn parses_valid_report() {
        let bytes = report("opencode", 1_000).into_bytes();
        let meta = parse_bridge_report(&bytes, "opencode", 2_000).unwrap();
        assert_eq!(meta.model.as_deref(), Some("GPT-5.2"));
        assert_eq!(meta.reasoning, Some(ReasoningLevel::High));
        assert_eq!(meta.state, Some(AgentState::Working));
        assert_eq!(meta.available_capability(), CapabilityLevel::L3);
    }

    #[test]
    fn rejects_transcript_fields() {
        let bytes =
            br#"{"v":1,"adapter":"opencode","updatedAt":1000,"model":"m","prompt":"secret"}"#;
        assert_eq!(
            parse_bridge_report(bytes, "opencode", 2_000),
            Err(BridgeError::ForbiddenField("prompt".into()))
        );
    }

    #[test]
    fn rejects_path_fields() {
        let bytes =
            br#"{"v":1,"adapter":"opencode","updatedAt":1000,"model":"m","cwd":"C:\\secret"}"#;
        assert!(matches!(
            parse_bridge_report(bytes, "opencode", 2_000),
            Err(BridgeError::ForbiddenField(_))
        ));
    }

    #[test]
    fn rejects_stale_report() {
        let bytes = report("opencode", 1_000).into_bytes();
        assert_eq!(
            parse_bridge_report(&bytes, "opencode", 1_000 + MAX_BRIDGE_AGE_MS + 1),
            Err(BridgeError::Stale)
        );
    }

    #[test]
    fn rejects_wrong_adapter() {
        let bytes = report("claude-code", 1_000).into_bytes();
        assert_eq!(
            parse_bridge_report(&bytes, "opencode", 2_000),
            Err(BridgeError::AdapterMismatch)
        );
    }

    #[test]
    fn rejects_future_timestamp() {
        let bytes = report("opencode", 100_000).into_bytes();
        assert_eq!(
            parse_bridge_report(&bytes, "opencode", 2_000),
            Err(BridgeError::InvalidTimestamp)
        );
    }

    #[test]
    fn rejects_oversize() {
        let bytes = vec![b' '; MAX_BRIDGE_BYTES + 1];
        assert_eq!(
            parse_bridge_report(&bytes, "opencode", 1_000),
            Err(BridgeError::TooLarge)
        );
    }

    #[test]
    fn state_only_is_l2() {
        let bytes = br#"{"v":1,"adapter":"opencode","updatedAt":1000,"state":"idle"}"#;
        let meta = parse_bridge_report(bytes, "opencode", 2_000).unwrap();
        assert_eq!(meta.available_capability(), CapabilityLevel::L2);
    }

    #[test]
    fn unknown_reasoning_is_unavailable() {
        let bytes = br#"{"v":1,"adapter":"opencode","updatedAt":1000,"reasoning":"unknown"}"#;
        let meta = parse_bridge_report(bytes, "opencode", 2_000).unwrap();
        assert_eq!(meta.reasoning, None);
    }
}
