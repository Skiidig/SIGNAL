//! Privacy-safe rich context extraction from window titles and process metadata.
//!
//! Extractors are pure, stateless, side-effect-free parsers: they never perform
//! I/O, never inspect files or command lines, and never publish directly to
//! Discord. Wiring into the live runtime (`engine.rs`) happens in Wave 2 behind
//! explicit opt-in privacy controls.

use serde::{Deserialize, Serialize};

use crate::model::CapabilityLevel;
use crate::privacy::{redact_sensitive, sanitize_single_line, MAX_ACTIVITY_TEXT_CHARS};

pub mod ai_agents;
pub mod blender;
pub mod creative_suites;
pub mod dev_browsers;
pub mod jetbrains;
pub mod vscode_family;

/// Defensive character cap applied to raw window titles before parsing.
pub const MAX_TITLE_CHARS: usize = 512;
/// Maximum character length for an extracted project or workspace name.
pub const MAX_PROJECT_CHARS: usize = 64;
/// Maximum character length for an extracted file or document basename.
pub const MAX_FILE_CHARS: usize = 64;

/// Granular privacy flags governing rich context extraction.
///
/// Defaults are strictly fail-closed (`false`) so nothing beyond generic
/// activity labels is emitted unless the owner explicitly opts in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPrivacy {
    /// Allow emitting workspace, project, or repository names.
    pub show_project_name: bool,
    /// Allow emitting active document or file basenames (never full paths).
    pub show_file_name: bool,
    /// Allow emitting non-sensitive activity/sub-state details (e.g.
    /// "Rendering", "Localhost :3000", "Reading docs", unsaved indicators).
    pub show_activity_detail: bool,
}

impl ContextPrivacy {
    /// Fail-closed policy with every rich context flag disabled.
    pub const fn strict() -> Self {
        Self {
            show_project_name: false,
            show_file_name: false,
            show_activity_detail: false,
        }
    }

    /// Fully enabled rich context policy (still subject to path, secret, and
    /// PII redaction).
    pub const fn full() -> Self {
        Self {
            show_project_name: true,
            show_file_name: true,
            show_activity_detail: true,
        }
    }

    /// True when at least one rich context flag is enabled.
    pub const fn any_enabled(self) -> bool {
        self.show_project_name || self.show_file_name || self.show_activity_detail
    }
}

/// Borrowed input supplied to a [`ContextExtractor`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextInput<'a> {
    /// Matched built-in or custom profile identifier (e.g. `"vscode"`).
    pub profile_id: &'a str,
    /// Executable basename (e.g. `"Code.exe"`), matched case-insensitively.
    pub exe_name: &'a str,
    /// Raw foreground window title string (untrusted, may be empty or contain
    /// paths, secrets, control characters, or PII).
    pub window_title: &'a str,
    /// Privacy policy governing which rich fields may be emitted.
    pub privacy: ContextPrivacy,
}

/// Structured, privacy-redacted activity context extracted from a window title.
///
/// Every populated text field must be single-line, scrubbed of filesystem paths,
/// credentials, and PII, and within Discord's 128-character field limit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichContext {
    /// Primary Discord `details` suggestion (2..=128 chars).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// Secondary Discord `state` suggestion (2..=128 chars).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Extracted project, workspace, or repository name (if permitted).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Extracted active file or document basename (if permitted; never a path).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Optional sub-activity status (e.g. `"Rendering"`, `"Local development"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    /// Optional lowercase hint slug (e.g. `"rust"`, `"typescript"`, `"github"`)
    /// for Wave-2 artwork/icon mapping.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language_or_tag: Option<String>,
    /// True when the document has unsaved/dirty edits.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_dirty: bool,
    /// Achieved capability level of this extraction (`L1` generic vs `L2`
    /// verified workspace/document context).
    pub capability: CapabilityLevel,
}

impl Default for RichContext {
    fn default() -> Self {
        Self {
            details: None,
            state: None,
            project: None,
            file: None,
            activity: None,
            language_or_tag: None,
            is_dirty: false,
            capability: CapabilityLevel::L1,
        }
    }
}

/// Pure, stateless context extractor for an application family.
pub trait ContextExtractor: Send + Sync {
    /// Stable extractor identifier (e.g. `"vscode-family"`, `"jetbrains"`).
    fn id(&self) -> &'static str;

    /// Returns true when this extractor handles the given profile or executable.
    fn matches(&self, profile_id: &str, exe_name: &str) -> bool;

    /// Extract privacy-safe context from the input. Returns `None` when the
    /// extractor does not match or the title yields no safe/useful context.
    fn extract(&self, input: &ContextInput<'_>) -> Option<RichContext>;
}

/// Strip zero-width, BiDi override, and control characters from a raw window
/// title, collapse whitespace runs to single spaces, and bound length.
pub fn normalize_title(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_TITLE_CHARS));
    let mut last_was_space = false;
    let mut count = 0usize;

    for ch in raw.chars() {
        if count >= MAX_TITLE_CHARS {
            break;
        }
        if is_invisible_format_char(ch) {
            continue;
        }
        if ch.is_control() || ch.is_whitespace() {
            if !last_was_space && !out.is_empty() {
                out.push(' ');
                count += 1;
                last_was_space = true;
            }
            continue;
        }
        out.push(ch);
        count += 1;
        last_was_space = false;
    }

    out.trim_end().to_string()
}

fn is_invisible_format_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// Returns true when a filename looks like a secret, credential, key, or
/// environment file that must never be published even when `show_file_name` is
/// enabled.
pub fn is_sensitive_filename(name: &str) -> bool {
    let base = name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(name)
        .trim()
        .trim_matches(['"', '\''])
        .to_ascii_lowercase();

    if base.is_empty() {
        return true;
    }

    if base == ".env" || base.starts_with(".env.") || base.ends_with(".env") {
        return true;
    }

    const EXACT_NAMES: &[&str] = &[
        ".npmrc",
        ".pypirc",
        ".netrc",
        ".git-credentials",
        ".htpasswd",
        ".pgpass",
        ".dockercfg",
        "shadow",
        "passwd",
        "wallet.dat",
        "auth.json",
        "token.json",
        "tokens.json",
        "credentials",
        "credentials.json",
        "secrets.json",
        "secrets.yaml",
        "secrets.yml",
        "kubeconfig",
    ];
    if EXACT_NAMES.contains(&base.as_str()) {
        return true;
    }

    const SSH_KEY_PREFIXES: &[&str] = &["id_rsa", "id_ed25519", "id_ecdsa", "id_dsa"];
    if SSH_KEY_PREFIXES.iter().any(|prefix| {
        base == *prefix
            || base
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('_') || rest.starts_with('-'))
    }) {
        return true;
    }

    const SENSITIVE_EXTS: &[&str] = &[
        ".pem",
        ".key",
        ".p12",
        ".pfx",
        ".jks",
        ".keystore",
        ".kdbx",
        ".ppk",
        ".gpg",
        ".asc",
        ".ovpn",
    ];
    if SENSITIVE_EXTS.iter().any(|ext| base.ends_with(ext)) {
        return true;
    }

    const SENSITIVE_SUBSTRINGS: &[&str] = &[
        "secret",
        "password",
        "passwd",
        "credential",
        "private_key",
        "private-key",
        "apikey",
        "api_key",
        "api-key",
        "access_token",
        "auth_token",
        "service-account",
        "service_account",
    ];
    SENSITIVE_SUBSTRINGS.iter().any(|needle| base.contains(needle))
}

/// Returns true when a text segment contains an email-shaped token.
pub fn looks_like_email(segment: &str) -> bool {
    for token in segment.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| {
            matches!(c, '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | ',' | ';' | ':')
        });
        let Some((local, domain)) = cleaned.split_once('@') else {
            continue;
        };
        if local.is_empty() || domain.is_empty() || domain.contains('@') {
            continue;
        }
        let valid_local = local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'));
        let valid_domain = domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
            && !domain.contains("..")
            && domain
                .split('.')
                .all(|label| !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        if valid_local && valid_domain {
            return true;
        }
    }
    false
}

/// Returns true when a title segment contains a filesystem path, credential
/// token, email address, or private-browsing/secret indicator.
pub fn is_sensitive_segment(segment: &str) -> bool {
    let trimmed = segment.trim();
    if trimmed.is_empty() {
        return true;
    }
    if redact_sensitive(trimmed) != trimmed {
        return true;
    }
    if looks_like_email(trimmed) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    const BLOCKED_TERMS: &[&str] = &[
        "password",
        "passwd",
        "secret",
        "private key",
        "private_key",
        "credential",
        "api_key",
        "apikey",
        "access_token",
        "incognito",
        "inprivate",
        "private browsing",
    ];
    BLOCKED_TERMS.iter().any(|term| lower.contains(term))
}

/// Extract a privacy-safe file/document basename from a raw title token.
///
/// Strips any leading directory components (`\` or `/`), rejects traversal
/// segments, sensitive filenames, paths, tokens (including token-shaped stems
/// with file extensions like `<token>.psd`), and email addresses before
/// bounding the result to [`MAX_FILE_CHARS`].
pub fn safe_basename(raw: &str) -> Option<String> {
    let normalized = normalize_title(raw);
    let trimmed = normalized.trim().trim_matches(['"', '\'']);
    if trimmed.is_empty() {
        return None;
    }
    let candidate = trimmed
        .rsplit(['\\', '/'])
        .find(|part| !part.is_empty())?
        .trim();
    if candidate.is_empty()
        || candidate == "."
        || candidate == ".."
        || candidate.contains("..")
        || candidate.contains(':')
    {
        return None;
    }
    if is_sensitive_filename(candidate) || is_sensitive_segment(candidate) {
        return None;
    }
    // Check the extension-stripped stem before truncation so a `<token>.ext`
    // filename cannot bypass `redact_sensitive`'s 3-segment token detector or
    // leak a truncated prefix.
    if let Some((stem, _ext)) = candidate.rsplit_once('.') {
        if !stem.is_empty() && redact_sensitive(stem) != stem {
            return None;
        }
    }
    sanitize_single_line(candidate, MAX_FILE_CHARS)
}

/// Sanitize a local workspace/project name. Rejects path separators, traversal,
/// drive prefixes, tokens, emails, and sensitive keywords.
pub fn sanitize_project_name(raw: &str) -> Option<String> {
    let normalized = normalize_title(raw);
    let trimmed = normalized.trim().trim_matches(['"', '\'']);
    if trimmed.is_empty()
        || trimmed.contains('\\')
        || trimmed.contains('/')
        || trimmed.contains("..")
        || is_sensitive_segment(trimmed)
    {
        return None;
    }
    sanitize_single_line(trimmed, MAX_PROJECT_CHARS)
}

/// Sanitize a `owner/repo` repository slug (e.g. GitHub). Both segments must be
/// non-empty, safe ASCII slug characters with no path traversal or secrets.
pub fn sanitize_repo_slug(raw: &str) -> Option<String> {
    let normalized = normalize_title(raw);
    let trimmed = normalized.trim().trim_matches('/');
    let (owner, repo) = trimmed.split_once('/')?;
    if repo.contains('/') {
        return None;
    }
    let is_valid_part = |part: &str| {
        !part.is_empty()
            && part.len() <= 64
            && part != "."
            && part != ".."
            && !part.contains("..")
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if !is_valid_part(owner) || !is_valid_part(repo) {
        return None;
    }
    let slug = format!("{owner}/{repo}");
    if is_sensitive_segment(&slug) {
        return None;
    }
    sanitize_single_line(&slug, MAX_PROJECT_CHARS)
}

/// Sanitize a Discord `details` or `state` field, enforcing `2..=128` chars and
/// dropping values that contain redacted paths, tokens, or emails.
pub fn sanitize_discord_text(raw: &str) -> Option<String> {
    let normalized = normalize_title(raw);
    if normalized.is_empty() || looks_like_email(&normalized) {
        return None;
    }
    let redacted = redact_sensitive(&normalized);
    if redacted != normalized
        || redacted.contains("[path hidden]")
        || redacted.contains("[redacted]")
    {
        return None;
    }
    let cleaned = sanitize_single_line(&redacted, MAX_ACTIVITY_TEXT_CHARS)?;
    if cleaned.chars().count() < 2 {
        return None;
    }
    Some(cleaned)
}

fn sanitize_tag(raw: &str) -> Option<String> {
    let tag = raw.trim().to_ascii_lowercase();
    if tag.is_empty() || tag.len() > 32 {
        return None;
    }
    if tag
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
    {
        Some(tag)
    } else {
        None
    }
}

/// Final defense-in-depth gate every extractor should pass its output through.
///
/// Scrubs and validates all fields, drops any field that violates privacy or
/// Discord constraints, and returns `None` if no informative field remains.
pub fn finalize_context(mut ctx: RichContext) -> Option<RichContext> {
    ctx.details = ctx.details.as_deref().and_then(sanitize_discord_text);
    ctx.state = ctx.state.as_deref().and_then(sanitize_discord_text);
    ctx.project = ctx.project.as_deref().and_then(|raw| {
        let normalized = normalize_title(raw);
        if is_sensitive_segment(&normalized) || normalized.contains('\\') || normalized.contains("..") {
            return None;
        }
        sanitize_single_line(&normalized, MAX_PROJECT_CHARS)
    });
    ctx.file = ctx.file.as_deref().and_then(safe_basename);
    ctx.activity = ctx.activity.as_deref().and_then(sanitize_discord_text);
    ctx.language_or_tag = ctx.language_or_tag.as_deref().and_then(sanitize_tag);

    let has_content = ctx.details.is_some()
        || ctx.state.is_some()
        || ctx.project.is_some()
        || ctx.file.is_some()
        || ctx.activity.is_some();

    if has_content {
        Some(ctx)
    } else {
        None
    }
}

/// Ordered dispatcher over all built-in rich context extractors.
///
/// Pure and stateless: never performs I/O and returns `None` immediately when
/// `!input.privacy.any_enabled()`.
pub struct ContextRegistry {
    extractors: Vec<Box<dyn ContextExtractor>>,
}

impl Default for ContextRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ContextRegistry {
    /// Construct the default registry covering all 6 built-in extractor families.
    pub fn new() -> Self {
        Self {
            extractors: vec![
                Box::new(vscode_family::VsCodeFamilyExtractor),
                Box::new(jetbrains::JetBrainsExtractor),
                Box::new(blender::BlenderExtractor),
                Box::new(creative_suites::CreativeSuitesExtractor),
                Box::new(ai_agents::AiAgentsExtractor),
                Box::new(dev_browsers::DevBrowsersExtractor),
            ],
        }
    }

    /// Dispatch `input` to the first matching extractor and return its
    /// privacy-redacted [`RichContext`], or `None` when disabled or unmatched.
    pub fn extract(&self, input: &ContextInput<'_>) -> Option<RichContext> {
        if !input.privacy.any_enabled() {
            return None;
        }
        for extractor in &self.extractors {
            if extractor.matches(input.profile_id, input.exe_name) {
                return extractor.extract(input);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_default_is_fail_closed() {
        let privacy = ContextPrivacy::default();
        assert_eq!(privacy, ContextPrivacy::strict());
        assert!(!privacy.any_enabled());
        assert!(ContextPrivacy::full().any_enabled());
    }

    #[test]
    fn normalize_title_strips_bidi_zero_width_and_bounds_length() {
        let raw = "  main.rs\u{200B} — \u{202E}signal\n\tEditor  ";
        assert_eq!(normalize_title(raw), "main.rs — signal Editor");
        let huge = "a".repeat(MAX_TITLE_CHARS + 100);
        assert_eq!(normalize_title(&huge).chars().count(), MAX_TITLE_CHARS);
    }

    #[test]
    fn sensitive_filenames_are_blocked() {
        for name in [
            ".env",
            ".env.local",
            ".env.production",
            "server.pem",
            "tls.key",
            "id_rsa",
            "id_ed25519.pub",
            "secrets.yaml",
            "my_password_notes.txt",
            "api_key_backup.json",
            "service-account-prod.json",
            "kubeconfig",
            "vault.kdbx",
            r"C:\Users\alice\.env",
        ] {
            assert!(is_sensitive_filename(name), "should block {name}");
        }
        for safe in ["main.rs", "App.tsx", "Cargo.toml", "config.json", "scene.blend"] {
            assert!(!is_sensitive_filename(safe), "should allow {safe}");
        }
    }

    #[test]
    fn safe_basename_extracts_clean_name_and_blocks_secrets() {
        assert_eq!(
            safe_basename(r"C:\Users\alice\Projects\signal\main.rs").as_deref(),
            Some("main.rs")
        );
        assert_eq!(safe_basename("/home/alice/work/scene.blend").as_deref(), Some("scene.blend"));
        assert_eq!(safe_basename(r"C:\Users\alice\.env.local"), None);
        assert_eq!(safe_basename("../secret.key"), None);
        assert_eq!(safe_basename(".."), None);
    }

    #[test]
    fn sanitize_project_and_repo_slug_reject_paths_and_pii() {
        assert_eq!(sanitize_project_name("SIGNAL-private").as_deref(), Some("SIGNAL-private"));
        assert_eq!(sanitize_project_name(r"C:\Users\alice\SIGNAL"), None);
        assert_eq!(sanitize_project_name("/home/alice/SIGNAL"), None);
        assert_eq!(sanitize_project_name("alice@example.com"), None);

        assert_eq!(sanitize_repo_slug("rust-lang/rust").as_deref(), Some("rust-lang/rust"));
        assert_eq!(sanitize_repo_slug("a/b/c"), None);
        assert_eq!(sanitize_repo_slug("../evil"), None);
    }

    #[test]
    fn finalize_context_drops_leaked_paths_tokens_and_short_fields() {
        let token = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        let ctx = RichContext {
            details: Some(r"Editing C:\Users\alice\secret.rs".into()),
            state: Some(format!("token={token}")),
            project: Some("alice@example.com".into()),
            file: Some(".env.production".into()),
            activity: Some("x".into()),
            language_or_tag: Some("Rust".into()),
            is_dirty: false,
            capability: CapabilityLevel::L2,
        };
        assert_eq!(finalize_context(ctx), None);

        let clean = RichContext {
            details: Some("Editing main.rs".into()),
            state: Some("Workspace: signal".into()),
            project: Some("signal".into()),
            file: Some("main.rs".into()),
            activity: Some("Editing".into()),
            language_or_tag: Some("Rust".into()),
            is_dirty: true,
            capability: CapabilityLevel::L2,
        };
        let finalized = finalize_context(clean).expect("clean context should pass");
        assert_eq!(finalized.language_or_tag.as_deref(), Some("rust"));
        assert!(finalized.is_dirty);
    }

    #[test]
    fn safe_basename_blocks_token_shaped_stems_with_extensions() {
        let jwt_like = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        let mfa_like = format!("mfa.{}", "a".repeat(84));
        assert_eq!(safe_basename(&format!("{jwt_like}.psd")), None);
        assert_eq!(safe_basename(&format!("{jwt_like}.prproj")), None);
        assert_eq!(safe_basename(&format!("{mfa_like}.blend")), None);
    }

    #[test]
    fn context_registry_dispatches_and_respects_strict_privacy() {
        let registry = ContextRegistry::default();
        let strict = ContextInput {
            profile_id: "vscode",
            exe_name: "Code.exe",
            window_title: "main.rs - signal - Visual Studio Code",
            privacy: ContextPrivacy::strict(),
        };
        assert_eq!(registry.extract(&strict), None);

        let full = ContextInput {
            privacy: ContextPrivacy::full(),
            ..strict
        };
        let extracted = registry.extract(&full).expect("vscode context");
        assert_eq!(extracted.file.as_deref(), Some("main.rs"));
        assert_eq!(extracted.project.as_deref(), Some("signal"));
    }
}
