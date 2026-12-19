//! Passive, read-only GitHub release update checker.
//!
//! Zero telemetry: never sends user or machine identifiers, never auto-downloads
//! or auto-executes binaries, and strictly validates any returned release URL.

use serde::{Deserialize, Serialize};

pub const GITHUB_LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/Skiidig/SIGNAL/releases/latest";
pub const GITHUB_RELEASES_PREFIX: &str = "https://github.com/Skiidig/SIGNAL/releases/";
pub const UPDATE_CHECK_CACHE_TTL_MS: i64 = 6 * 60 * 60 * 1000;
pub const MAX_RELEASE_URL_CHARS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStatus {
    UpToDate,
    UpdateAvailable,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub available: bool,
    pub status: UpdateStatus,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_url: Option<String>,
    pub checked_at: Option<i64>,
}

impl UpdateCheckResult {
    pub fn unavailable(current_version: impl Into<String>, checked_at: Option<i64>) -> Self {
        Self {
            available: false,
            status: UpdateStatus::Unavailable,
            current_version: current_version.into(),
            latest_version: None,
            release_url: None,
            checked_at,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Parses a strict `major.minor.patch` version (with optional leading `v`/`V`).
/// Rejects prerelease (`-alpha`, `-rc.1`) and build (`+...`) suffixes.
pub fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    if stripped.is_empty() || stripped.contains('-') || stripped.contains('+') {
        return None;
    }
    let mut parts = stripped.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
    })
}

/// Strictly validates that `url` is a GitHub release-tag page:
/// `https://github.com/Skiidig/SIGNAL/releases/tag/<tag>` where `<tag>` is a
/// single non-empty segment matching `[A-Za-z0-9._-]+` (and not `.` or `..`).
/// This implicitly rejects `/`, `\`, `%`, `?`, `#`, and `@` in the tag, so no
/// extra path, query, fragment, percent-encoding, or authority trickery can
/// be smuggled past the prefix check.
pub fn is_trusted_release_url(url: &str) -> bool {
    if url.len() > MAX_RELEASE_URL_CHARS || url.chars().count() > MAX_RELEASE_URL_CHARS {
        return false;
    }
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\'' | '\\'))
    {
        return false;
    }
    let Some(tag) = url.strip_prefix("https://github.com/Skiidig/SIGNAL/releases/tag/") else {
        return false;
    };
    !tag.is_empty()
        && tag != "."
        && tag != ".."
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

#[derive(Deserialize)]
struct GitHubLatestRelease {
    tag_name: Option<String>,
    html_url: Option<String>,
    draft: Option<bool>,
    prerelease: Option<bool>,
}

/// Evaluates a GitHub `/releases/latest` JSON payload against `current_version`.
pub fn evaluate_release_json(
    current_version: &str,
    body: &str,
    checked_at_ms: i64,
) -> UpdateCheckResult {
    let Some(current) = parse_semver(current_version) else {
        return UpdateCheckResult::unavailable(current_version, Some(checked_at_ms));
    };
    let Ok(release) = serde_json::from_str::<GitHubLatestRelease>(body) else {
        return UpdateCheckResult::unavailable(current.to_string(), Some(checked_at_ms));
    };
    if release.draft.unwrap_or(false) || release.prerelease.unwrap_or(false) {
        return UpdateCheckResult::unavailable(current.to_string(), Some(checked_at_ms));
    }
    let Some(tag_name) = release.tag_name.as_deref() else {
        return UpdateCheckResult::unavailable(current.to_string(), Some(checked_at_ms));
    };
    let Some(latest) = parse_semver(tag_name) else {
        return UpdateCheckResult::unavailable(current.to_string(), Some(checked_at_ms));
    };

    let trusted_url = release
        .html_url
        .as_deref()
        .map(str::trim)
        .filter(|url| is_trusted_release_url(url))
        .map(str::to_string);

    if latest > current {
        let Some(release_url) = trusted_url else {
            return UpdateCheckResult::unavailable(current.to_string(), Some(checked_at_ms));
        };
        UpdateCheckResult {
            available: true,
            status: UpdateStatus::UpdateAvailable,
            current_version: current.to_string(),
            latest_version: Some(latest.to_string()),
            release_url: Some(release_url),
            checked_at: Some(checked_at_ms),
        }
    } else {
        UpdateCheckResult {
            available: false,
            status: UpdateStatus::UpToDate,
            current_version: current.to_string(),
            latest_version: Some(latest.to_string()),
            release_url: trusted_url,
            checked_at: Some(checked_at_ms),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_newer_version_from_github_release_json() {
        let body = r#"{
            "tag_name": "v2.3.0",
            "html_url": "https://github.com/Skiidig/SIGNAL/releases/tag/v2.3.0",
            "draft": false,
            "prerelease": false
        }"#;
        let result = evaluate_release_json("2.2.1", body, 1_800_000_000_000);
        assert_eq!(result.status, UpdateStatus::UpdateAvailable);
        assert!(result.available);
        assert_eq!(result.current_version, "2.2.1");
        assert_eq!(result.latest_version.as_deref(), Some("2.3.0"));
        assert_eq!(
            result.release_url.as_deref(),
            Some("https://github.com/Skiidig/SIGNAL/releases/tag/v2.3.0")
        );
        assert_eq!(result.checked_at, Some(1_800_000_000_000));

        let serialized = serde_json::to_value(&result).unwrap();
        assert_eq!(serialized["available"], true);
        assert_eq!(serialized["latestVersion"], "2.3.0");
        assert_eq!(
            serialized["releaseUrl"],
            "https://github.com/Skiidig/SIGNAL/releases/tag/v2.3.0"
        );
        assert_eq!(serialized["checkedAt"], 1_800_000_000_000_i64);
    }

    #[test]
    fn reports_up_to_date_for_same_or_older_version() {
        let same = r#"{
            "tag_name": "v2.2.1",
            "html_url": "https://github.com/Skiidig/SIGNAL/releases/tag/v2.2.1",
            "draft": false,
            "prerelease": false
        }"#;
        let r_same = evaluate_release_json("2.2.1", same, 1_800_000_000_000);
        assert_eq!(r_same.status, UpdateStatus::UpToDate);
        assert!(!r_same.available);
        assert_eq!(r_same.latest_version.as_deref(), Some("2.2.1"));

        let older = r#"{
            "tag_name": "v2.1.0",
            "html_url": "https://github.com/Skiidig/SIGNAL/releases/tag/v2.1.0",
            "draft": false,
            "prerelease": false
        }"#;
        let r_older = evaluate_release_json("2.2.1", older, 1_800_000_000_000);
        assert_eq!(r_older.status, UpdateStatus::UpToDate);
        assert!(!r_older.available);
        assert_eq!(r_older.latest_version.as_deref(), Some("2.1.0"));
    }

    #[test]
    fn semver_parsing_and_ordering_follow_major_minor_patch() {
        assert_eq!(
            parse_semver("v2.4.1"),
            Some(SemVer {
                major: 2,
                minor: 4,
                patch: 1
            })
        );
        assert_eq!(parse_semver(" V10.0.0 ").unwrap().major, 10);
        for bad in [
            "",
            "2.4",
            "2.4.1.0",
            "2.4.1-rc.1",
            "2.4.1+build.5",
            "two.4.1",
        ] {
            assert!(parse_semver(bad).is_none(), "expected invalid: {bad}");
        }

        let patch = parse_semver("2.4.1").unwrap();
        let older_patch = parse_semver("2.4.0").unwrap();
        let newer_patch = parse_semver("2.4.2").unwrap();
        let newer_minor = parse_semver("2.5.0").unwrap();
        let newer_major = parse_semver("3.0.0").unwrap();
        assert!(patch > older_patch);
        assert!(newer_patch > patch);
        assert!(newer_minor > newer_patch);
        assert!(newer_major > newer_minor);
    }

    #[test]
    fn malformed_missing_or_rate_limited_payloads_are_unavailable() {
        let checked_at = 42;
        for body in [
            "",
            "not json",
            r#"{"message":"API rate limit exceeded for 203.0.113.1."}"#,
            r#"{"tag_name":null,"html_url":null}"#,
            r#"{"tag_name":"v2.5.0"}"#,
            r#"{"tag_name":"not-semver","html_url":"https://github.com/Skiidig/SIGNAL/releases/tag/v2.5.0"}"#,
        ] {
            let result = evaluate_release_json("2.4.1", body, checked_at);
            assert_eq!(result.status, UpdateStatus::Unavailable, "body: {body}");
            assert!(!result.available, "body: {body}");
            assert_eq!(result.checked_at, Some(checked_at));
            assert!(result.latest_version.is_none());
            assert!(result.release_url.is_none());
        }

        let invalid_current = evaluate_release_json(
            "dev",
            r#"{"tag_name":"v2.5.0","html_url":"https://github.com/Skiidig/SIGNAL/releases/tag/v2.5.0"}"#,
            checked_at,
        );
        assert_eq!(invalid_current.status, UpdateStatus::Unavailable);
        assert!(!invalid_current.available);
    }

    #[test]
    fn ignores_prereleases_and_drafts() {
        let prerelease_flag = r#"{
            "tag_name": "v2.3.0",
            "html_url": "https://github.com/Skiidig/SIGNAL/releases/tag/v2.3.0",
            "draft": false,
            "prerelease": true
        }"#;
        assert_eq!(
            evaluate_release_json("2.2.1", prerelease_flag, 100).status,
            UpdateStatus::Unavailable
        );

        let prerelease_tag = r#"{
            "tag_name": "v2.3.0-rc.1",
            "html_url": "https://github.com/Skiidig/SIGNAL/releases/tag/v2.3.0-rc.1",
            "draft": false,
            "prerelease": false
        }"#;
        assert_eq!(
            evaluate_release_json("2.2.1", prerelease_tag, 100).status,
            UpdateStatus::Unavailable
        );

        let draft = r#"{
            "tag_name": "v2.3.0",
            "html_url": "https://github.com/Skiidig/SIGNAL/releases/tag/v2.3.0",
            "draft": true,
            "prerelease": false
        }"#;
        assert_eq!(
            evaluate_release_json("2.2.1", draft, 100).status,
            UpdateStatus::Unavailable
        );
    }

    #[test]
    fn rejects_untrusted_release_html_urls() {
        for bad_url in [
            "https://evil.example.com/SIGNAL/releases/tag/v2.3.0",
            "http://github.com/Skiidig/SIGNAL/releases/tag/v2.3.0",
            "https://github.com/OtherUser/SIGNAL/releases/tag/v2.3.0",
            "javascript:alert(1)",
            "https://github.com/Skiidig/SIGNAL/releases/",
        ] {
            let body = format!(
                r#"{{"tag_name":"v2.3.0","html_url":"{bad_url}","draft":false,"prerelease":false}}"#
            );
            let res = evaluate_release_json("2.2.1", &body, 100);
            assert_eq!(
                res.status,
                UpdateStatus::Unavailable,
                "expected Unavailable for untrusted url {bad_url}"
            );
            assert!(!res.available);
            assert!(res.release_url.is_none());
        }
    }

    #[test]
    fn release_url_validation_rejects_unsafe_or_foreign_urls() {
        assert!(is_trusted_release_url(
            "https://github.com/Skiidig/SIGNAL/releases/tag/v2.5.0"
        ));
        for bad in [
            "https://github.com/Skiidig/SIGNAL/releases/",
            "https://github.com/Skiidig/SIGNAL/releases/tag/v2.5.0 ",
            "https://github.com/Skiidig/SIGNAL/releases/tag/v2.5.0\n",
            "https://github.com/Skiidig/SIGNAL/releases/tag/v2.5.0\"",
            "https://github.com/Skiidig/SIGNAL/releases/tag/v2.5.0\\evil",
            "https://evil.example/Skiidig/SIGNAL/releases/tag/v2.5.0",
        ] {
            assert!(!is_trusted_release_url(bad), "expected rejection: {bad}");
        }
    }

    #[test]
    fn trusted_release_url_requires_single_tag_segment() {
        for good in [
            "https://github.com/Skiidig/SIGNAL/releases/tag/v1.2.3",
            "https://github.com/Skiidig/SIGNAL/releases/tag/release_2024-01",
            "https://github.com/Skiidig/SIGNAL/releases/tag/V10.0.0",
        ] {
            assert!(is_trusted_release_url(good), "expected acceptance: {good}");
        }
        for bad in [
            // Missing or wrong middle segment.
            "https://github.com/Skiidig/SIGNAL/releases/v1.2.3",
            "https://github.com/Skiidig/SIGNAL/releases/download/v1.2.3",
            "https://github.com/Skiidig/SIGNAL/releases/tag",
            "https://github.com/Skiidig/SIGNAL/releases/tag/",
            // Dot segments.
            "https://github.com/Skiidig/SIGNAL/releases/tag/.",
            "https://github.com/Skiidig/SIGNAL/releases/tag/..",
            // Extra path segments / separators.
            "https://github.com/Skiidig/SIGNAL/releases/tag/v1.2.3/extra",
            "https://github.com/Skiidig/SIGNAL/releases/tag/v1.2.3\\extra",
            "https://github.com/Skiidig/SIGNAL/releases/tag//v1.2.3",
            // Percent-encoding, query, fragment, authority markers.
            "https://github.com/Skiidig/SIGNAL/releases/tag/v1.2.3%2Fevil",
            "https://github.com/Skiidig/SIGNAL/releases/tag/%2e%2e",
            "https://github.com/Skiidig/SIGNAL/releases/tag/v1.2.3?plain=1",
            "https://github.com/Skiidig/SIGNAL/releases/tag/v1.2.3#fragment",
            "https://github.com/Skiidig/SIGNAL/releases/tag/v1.2.3@evil.example",
            // Other disallowed characters in tag.
            "https://github.com/Skiidig/SIGNAL/releases/tag/v1.2.3+build",
            "https://github.com/Skiidig/SIGNAL/releases/tag/v1.2.3:443",
        ] {
            assert!(!is_trusted_release_url(bad), "expected rejection: {bad}");
        }
        // evaluate_release_json surfaces the same rejection.
        let body = r#"{"tag_name":"v2.3.0","html_url":"https://github.com/Skiidig/SIGNAL/releases/tag/v2.3.0/extra","draft":false,"prerelease":false}"#;
        let res = evaluate_release_json("2.2.1", body, 100);
        assert_eq!(res.status, UpdateStatus::Unavailable);
        assert!(res.release_url.is_none());
    }
}
