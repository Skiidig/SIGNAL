//! Discord activity payload model, validation, and the normalized selection
//! snapshot the frontend renders.

use serde::{Deserialize, Serialize};

use crate::model::{CapabilityLevel, Category, SelectionSource};
use crate::privacy::{redact_sensitive, sanitize_single_line, MAX_ACTIVITY_TEXT_CHARS};

pub const MAX_ASSET_KEY_CHARS: usize = 128;
pub const MAX_BUTTON_LABEL_CHARS: usize = 32;
pub const MAX_BUTTON_URL_CHARS: usize = 512;
pub const MAX_SERIALIZED_ACTIVITY_BYTES: usize = 4096;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    /// Dynamic activity title. Raw local RPC honours this field on the tested
    /// Discord client, but it is not part of the documented RPC activity object.
    /// It is therefore emitted only for the current privacy policy and falls
    /// back to the registered application name when omitted or rejected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamps: Option<ActivityTimestamps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets: Option<ActivityAssets>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buttons: Option<Vec<ActivityButton>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub instance: bool,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub activity_type: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityTimestamps {
    /// Unix epoch seconds. Discord's RPC example uses seconds; gateway docs use
    /// milliseconds. SIGNAL sends seconds and verifies visually with the owner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityAssets {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityButton {
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActivityError {
    TooLong(&'static str),
    TooShort(&'static str),
    InvalidCharacters(&'static str),
    InvalidAssetKey,
    InvalidTimestamp,
    InvalidButtonCount,
    InvalidButtonLabel,
    InvalidButtonUrl,
    TooLarge,
    InvalidType,
}

impl std::fmt::Display for ActivityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ActivityError::TooLong(field) => write!(f, "{field} is too long for Discord"),
            ActivityError::TooShort(field) => write!(f, "{field} is shorter than Discord accepts"),
            ActivityError::InvalidCharacters(field) => {
                write!(f, "{field} contains characters Discord will not render")
            }
            ActivityError::InvalidAssetKey => write!(f, "artwork key is invalid"),
            ActivityError::InvalidTimestamp => write!(f, "timestamp is outside the accepted range"),
            ActivityError::InvalidButtonCount => write!(f, "Discord allows at most two buttons"),
            ActivityError::InvalidButtonLabel => write!(f, "button label is invalid"),
            ActivityError::InvalidButtonUrl => write!(f, "button URL must be an https URL"),
            ActivityError::TooLarge => write!(f, "activity payload is too large"),
            ActivityError::InvalidType => write!(f, "activity type is not supported"),
        }
    }
}

impl std::error::Error for ActivityError {}

impl Activity {
    /// Validate a payload immediately before it is framed. This is the last
    /// gate before data leaves the process.
    pub fn validate(&self, now_ms: i64) -> Result<(), ActivityError> {
        validate_optional_text("name", self.name.as_deref())?;
        validate_optional_text("details", self.details.as_deref())?;
        validate_optional_text("state", self.state.as_deref())?;

        if let Some(ts) = &self.timestamps {
            let now_seconds = now_ms / 1_000;
            if let Some(start) = ts.start {
                // 2000-01-01 .. now + 60s, in Unix seconds.
                if !(946_684_800..=now_seconds.saturating_add(60)).contains(&start) {
                    return Err(ActivityError::InvalidTimestamp);
                }
            }
            if let Some(end) = ts.end {
                if end < 0 {
                    return Err(ActivityError::InvalidTimestamp);
                }
            }
        }

        if let Some(assets) = &self.assets {
            for (name, value) in [
                ("largeImage", assets.large_image.as_deref()),
                ("smallImage", assets.small_image.as_deref()),
            ] {
                if let Some(value) = value {
                    if let Err(err) = validate_asset_key(value) {
                        let _ = name;
                        return Err(err);
                    }
                }
            }
            validate_optional_text("largeText", assets.large_text.as_deref())?;
            validate_optional_text("smallText", assets.small_text.as_deref())?;
        }

        if let Some(buttons) = &self.buttons {
            if buttons.len() > 2 {
                return Err(ActivityError::InvalidButtonCount);
            }
            for button in buttons {
                if button.label.trim().is_empty()
                    || button.label.chars().count() > MAX_BUTTON_LABEL_CHARS
                {
                    return Err(ActivityError::InvalidButtonLabel);
                }
                if button.url.len() > MAX_BUTTON_URL_CHARS
                    || !button.url.starts_with("https://")
                    || button.url.contains(char::is_whitespace)
                {
                    return Err(ActivityError::InvalidButtonUrl);
                }
            }
        }

        if let Some(kind) = self.activity_type {
            // RPC accepts Playing, Listening, Watching, and Competing.
            if !matches!(kind, 0 | 2 | 3 | 5) {
                return Err(ActivityError::InvalidType);
            }
        }

        let serialized = serde_json::to_vec(self).map_err(|_| ActivityError::TooLarge)?;
        if serialized.len() > MAX_SERIALIZED_ACTIVITY_BYTES {
            return Err(ActivityError::TooLarge);
        }
        Ok(())
    }

    /// Scrub user-controlled text fields. Called after building and before
    /// validation. Asset keys are configuration, not free text.
    pub fn redact_text_fields(&mut self) {
        for slot in [&mut self.name, &mut self.details, &mut self.state] {
            if let Some(value) = slot.take() {
                let cleaned = redact_sensitive(&value);
                *slot = sanitize_single_line(&cleaned, MAX_ACTIVITY_TEXT_CHARS);
            }
        }
        if let Some(assets) = &mut self.assets {
            for slot in [&mut assets.large_text, &mut assets.small_text] {
                if let Some(value) = slot.take() {
                    let cleaned = redact_sensitive(&value);
                    *slot = sanitize_single_line(&cleaned, MAX_ACTIVITY_TEXT_CHARS);
                }
            }
        }
    }
}

fn validate_optional_text(field: &'static str, value: Option<&str>) -> Result<(), ActivityError> {
    if let Some(text) = value {
        let count = text.chars().count();
        if count > MAX_ACTIVITY_TEXT_CHARS {
            return Err(ActivityError::TooLong(field));
        }
        if count < 2 {
            return Err(ActivityError::TooShort(field));
        }
        if text.chars().any(|c| c.is_control()) {
            return Err(ActivityError::InvalidCharacters(field));
        }
        if text.trim().is_empty() {
            return Err(ActivityError::InvalidCharacters(field));
        }
    }
    Ok(())
}

/// Public form used by configuration validation.
pub fn valid_asset_key(key: &str) -> bool {
    validate_asset_key(key).is_ok()
}

fn validate_asset_key(key: &str) -> Result<(), ActivityError> {
    if key.is_empty() || key.chars().count() > MAX_ASSET_KEY_CHARS {
        return Err(ActivityError::InvalidAssetKey);
    }
    if !key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.'))
    {
        return Err(ActivityError::InvalidAssetKey);
    }
    Ok(())
}

/// Everything the UI and transport need for the current authoritative selection.
/// This type is serialized to the frontend; keep field names stable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceSnapshot {
    pub profile_id: String,
    pub display_name: String,
    pub category: Category,
    pub capability: CapabilityLevel,
    pub activity: Activity,
    pub discord_app_id: Option<String>,
    pub source: SelectionSource,
    pub session_start_ms: i64,
    pub updated_at_ms: i64,
    pub model: Option<String>,
    pub reasoning: Option<String>,
}

impl PresenceSnapshot {
    pub fn with_activity(mut self, activity: Activity) -> Self {
        self.activity = activity;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid() -> Activity {
        Activity {
            name: None,
            details: Some("OpenCode".into()),
            state: Some("Agent session".into()),
            timestamps: Some(ActivityTimestamps {
                start: Some(1_760_000_000),
                end: None,
            }),
            assets: None,
            buttons: None,
            instance: false,
            activity_type: None,
        }
    }

    #[test]
    fn accepts_valid_activity() {
        assert!(valid().validate(1_800_000_000_000).is_ok());
    }

    #[test]
    fn rejects_single_character_text() {
        let mut activity = valid();
        activity.details = Some("x".into());
        assert_eq!(
            activity.validate(1_800_000_000_000),
            Err(ActivityError::TooShort("details"))
        );
    }

    #[test]
    fn rejects_streaming_activity_type() {
        let mut activity = valid();
        activity.activity_type = Some(1);
        assert_eq!(
            activity.validate(1_800_000_000_000),
            Err(ActivityError::InvalidType)
        );
    }

    #[test]
    fn rejects_long_details() {
        let mut activity = valid();
        activity.details = Some("x".repeat(MAX_ACTIVITY_TEXT_CHARS + 1));
        assert_eq!(
            activity.validate(1_800_000_000_000),
            Err(ActivityError::TooLong("details"))
        );
    }

    #[test]
    fn rejects_future_session_start() {
        let mut activity = valid();
        activity.timestamps = Some(ActivityTimestamps {
            start: Some(1_900_000_000),
            end: None,
        });
        assert_eq!(
            activity.validate(1_800_000_000_000),
            Err(ActivityError::InvalidTimestamp)
        );
    }

    #[test]
    fn rejects_unsafe_asset_key() {
        let mut activity = valid();
        activity.assets = Some(ActivityAssets {
            large_image: Some("../secret".into()),
            ..Default::default()
        });
        assert_eq!(
            activity.validate(1_800_000_000_000),
            Err(ActivityError::InvalidAssetKey)
        );
    }

    #[test]
    fn redacts_paths_in_text() {
        let mut activity = valid();
        activity.details = Some(r"Editing C:\Users\alice\secret".into());
        activity.redact_text_fields();
        let details = activity.details.unwrap();
        assert!(!details.contains("alice"));
        assert!(details.contains("[path hidden]"));
    }

    #[test]
    fn rejects_non_https_button() {
        let mut activity = valid();
        activity.buttons = Some(vec![ActivityButton {
            label: "Open".into(),
            url: "http://example.com".into(),
        }]);
        assert_eq!(
            activity.validate(1_800_000_000_000),
            Err(ActivityError::InvalidButtonUrl)
        );
    }

    #[test]
    fn serializes_discord_field_names() {
        let json = serde_json::to_value(valid()).unwrap();
        assert_eq!(json["details"], "OpenCode");
        assert!(json.get("activity_type").is_none());
        assert!(json.get("instance").is_none());
        assert!(
            json.get("name").is_none(),
            "an omitted dynamic title must not serialize a null field"
        );
    }

    #[test]
    fn serializes_the_validated_dynamic_activity_name() {
        let mut activity = valid();
        activity.name = Some("OpenCode".into());
        let json = serde_json::to_value(&activity).unwrap();
        assert_eq!(json["name"], "OpenCode");
        assert!(activity.validate(1_800_000_000_000).is_ok());
    }

    #[test]
    fn rejects_a_multi_line_dynamic_name() {
        let mut activity = valid();
        activity.name = Some("Open\nCode".into());
        assert_eq!(
            activity.validate(1_800_000_000_000),
            Err(ActivityError::InvalidCharacters("name"))
        );
    }
}
