//! AI coding agents rich context extractor (T3 Code, Claude Desktop, OpenCode, Codex).
//!
//! Privacy is the primary constraint here: window titles of chat/agent
//! clients routinely embed the user's own prompt (Claude Desktop and
//! ChatGPT/Codex desktop show the conversation title). Those titles are
//! never published. The only title-derived value this extractor may emit
//! is a workspace identifier from a clean structured `Brand - <workspace>`
//! (or `<workspace> - Brand`) title, and only after strict validation.
//! Everything else degrades to a fixed generic L1 label.

use crate::context::{
    finalize_context, is_sensitive_filename, is_sensitive_segment, looks_like_email,
    normalize_title, sanitize_project_name, ContextExtractor, ContextInput, RichContext,
};
use crate::model::CapabilityLevel;
use crate::privacy::redact_sensitive;

/// Maximum length of a structured workspace candidate. Longer titles are
/// treated as prompt/chat text and rejected outright.
const MAX_WORKSPACE_CHARS: usize = 48;
/// Maximum whitespace-separated words in a structured workspace candidate.
const MAX_WORKSPACE_WORDS: usize = 3;

#[derive(Clone, Copy, Debug, Default)]
pub struct AiAgentsExtractor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AgentKind {
    T3Code,
    ClaudeDesktop,
    OpenCode,
    CodexDesktop,
    CodexCli,
}

impl AgentKind {
    fn generic_label(self) -> &'static str {
        match self {
            AgentKind::ClaudeDesktop => "AI chat session",
            AgentKind::T3Code
            | AgentKind::OpenCode
            | AgentKind::CodexDesktop
            | AgentKind::CodexCli => "AI coding session",
        }
    }

    /// Brand strings (lowercase, longest first) recognized in structured
    /// `Brand - <workspace>` / `<workspace> - Brand` window titles.
    fn brands(self) -> &'static [&'static str] {
        match self {
            AgentKind::T3Code => &["t3 code (beta)", "t3 code"],
            AgentKind::ClaudeDesktop => &["claude"],
            AgentKind::OpenCode => &["opencode"],
            AgentKind::CodexDesktop | AgentKind::CodexCli => &["codex"],
        }
    }
}

fn kind_from_profile(profile_id: &str) -> Option<AgentKind> {
    match profile_id.trim().to_ascii_lowercase().as_str() {
        "t3-code" => Some(AgentKind::T3Code),
        "claude-desktop" => Some(AgentKind::ClaudeDesktop),
        "opencode" => Some(AgentKind::OpenCode),
        "codex-desktop" => Some(AgentKind::CodexDesktop),
        "codex-cli" => Some(AgentKind::CodexCli),
        _ => None,
    }
}

fn kind_from_exe(exe_name: &str) -> Option<AgentKind> {
    match exe_name.trim().to_ascii_lowercase().as_str() {
        "t3 code.exe" | "t3 code (beta).exe" => Some(AgentKind::T3Code),
        "claude.exe" => Some(AgentKind::ClaudeDesktop),
        "opencode.exe" | "opencode-desktop.exe" => Some(AgentKind::OpenCode),
        "chatgpt.exe" => Some(AgentKind::CodexDesktop),
        "codex.exe" => Some(AgentKind::CodexCli),
        _ => None,
    }
}

/// Resolve the agent kind for a profile/executable pair. The `claude-code`
/// profile shares `claude.exe` with Claude Desktop (disambiguated by install
/// path in the registry, which this extractor does not see), so it must
/// never be misclassified here as `claude-desktop`.
fn resolved_kind(profile_id: &str, exe_name: &str) -> Option<AgentKind> {
    if profile_id.trim().eq_ignore_ascii_case("claude-code") {
        return None;
    }
    kind_from_profile(profile_id).or_else(|| kind_from_exe(exe_name))
}

/// Separators accepted between brand and workspace. A bare `-` requires
/// surrounding spaces so hyphenated workspace names (`SIGNAL-private`) are
/// never split; em/en dashes are separators in their own right.
const SEPARATORS: &[&str] = &[" - ", " \u{2014} ", " \u{2013} ", "\u{2014}", "\u{2013}"];

/// Extract the raw workspace candidate from a structured
/// `Brand <sep> <workspace>` or `<workspace> <sep> Brand` title. Returns
/// `None` for bare brand titles, unstructured titles, and titles where the
/// brand is glued to other words. The candidate is unvalidated; callers
/// must pass it through [`clean_workspace_identifier`].
fn structured_workspace(title: &str, kind: AgentKind) -> Option<String> {
    let lower = title.to_ascii_lowercase();
    for brand in kind.brands() {
        if lower == *brand {
            return None;
        }
        if let Some(rest) = lower.strip_prefix(brand) {
            for sep in SEPARATORS {
                if rest.starts_with(sep) {
                    let candidate = title[brand.len() + sep.len()..].trim();
                    return Some(candidate.to_string());
                }
            }
        }
        if let Some(prefix) = lower.strip_suffix(brand) {
            for sep in SEPARATORS {
                if prefix.ends_with(sep) {
                    let candidate = title[..title.len() - brand.len() - sep.len()].trim();
                    return Some(candidate.to_string());
                }
            }
        }
    }
    None
}

/// Strict workspace-identifier validation. Rejects anything that could be a
/// prompt sentence, chat title, token, email, URL, or filesystem path, then
/// applies [`sanitize_project_name`] as the final gate.
fn clean_workspace_identifier(raw: &str) -> Option<String> {
    let candidate = normalize_title(raw);
    let candidate = candidate.trim();
    if candidate.is_empty()
        || candidate.chars().count() > MAX_WORKSPACE_CHARS
        || candidate.split_whitespace().count() > MAX_WORKSPACE_WORDS
    {
        return None;
    }
    // A separator inside the candidate means ambiguous nested structure
    // (e.g. `signal - OpenCode - signal`), never a plain workspace name.
    if candidate.contains(" - ")
        || candidate.contains('\u{2014}')
        || candidate.contains('\u{2013}')
    {
        return None;
    }
    // Prompt/chat punctuation, quotes, colons, path separators, email and
    // URL characters can never appear in a clean workspace identifier.
    if candidate.chars().any(|ch| {
        matches!(
            ch,
            '?' | '!'
                | '"'
                | '\''
                | '`'
                | ':'
                | ';'
                | ','
                | '<'
                | '>'
                | '|'
                | '\\'
                | '/'
                | '@'
                | '='
                | '&'
                | '*'
                | '%'
                | '#'
                | '$'
                | '^'
                | '~'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
        )
    }) {
        return None;
    }
    if candidate.contains("..")
        || candidate.starts_with('.')
        || candidate.ends_with('.')
        || candidate.starts_with('-')
    {
        return None;
    }
    let lower = candidate.to_ascii_lowercase();
    if lower.contains("http") || lower.contains("www.") {
        return None;
    }
    // Allowlist: letters/digits plus internal space, `-`, `_`, `.`, `+`.
    if !candidate
        .chars()
        .all(|ch| ch.is_alphanumeric() || matches!(ch, ' ' | '-' | '_' | '.' | '+'))
    {
        return None;
    }
    if looks_like_email(candidate)
        || is_sensitive_segment(candidate)
        || is_sensitive_filename(candidate)
        || redact_sensitive(candidate) != candidate
        || looks_like_secret_token(candidate)
    {
        return None;
    }
    let sanitized = sanitize_project_name(candidate)?;
    if sanitized.chars().count() > MAX_WORKSPACE_CHARS {
        return None;
    }
    Some(sanitized)
}

/// Detect credential-shaped tokens that `redact_sensitive` does not cover:
/// provider key prefixes (`sk-`, `ghp_`, ...), AWS/Google key shapes,
/// `mfa.` tokens, and three-part JWT/Discord-shaped strings.
fn looks_like_secret_token(candidate: &str) -> bool {
    let lower = candidate.to_ascii_lowercase();
    if lower.contains("-----begin") {
        return true;
    }
    const DISTINCTIVE_SUBSTRINGS: &[&str] = &[
        "sk-ant-",
        "sk-proj-",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "xoxr-",
        "xoxs-",
    ];
    if DISTINCTIVE_SUBSTRINGS
        .iter()
        .any(|needle| lower.contains(needle))
    {
        return true;
    }
    for token in candidate.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| {
            matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']')
        });
        if cleaned.is_empty() {
            continue;
        }
        let cleaned_lower = cleaned.to_ascii_lowercase();
        const TOKEN_PREFIXES: &[&str] = &["sk-", "sk_", "mfa."];
        if TOKEN_PREFIXES
            .iter()
            .any(|prefix| cleaned_lower.starts_with(prefix))
        {
            // `mfa.` alone is not a secret; the long-token check below and
            // the length requirements in the tests keep short words safe.
            if !cleaned_lower.starts_with("mfa.") || cleaned.len() >= 24 {
                return true;
            }
        }
        // AWS access-key id (`AKIA...`) and Google API key (`AIza...`)
        // shapes: distinctive prefix plus a long alphanumeric body.
        if ((cleaned.starts_with("AKIA") || cleaned.starts_with("AIza"))
            && cleaned.len() >= 20
            && cleaned.chars().all(|c| c.is_ascii_alphanumeric()))
            || (cleaned_lower.starts_with("aiza") && cleaned.len() >= 20)
        {
            return true;
        }
        // Three-part JWT/Discord-shaped token: three base64url segments.
        let parts: Vec<&str> = cleaned.split('.').collect();
        if parts.len() == 3
            && parts[0].len() >= 10
            && parts[1].len() >= 6
            && parts[2].len() >= 10
            && parts.iter().all(|part| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            })
        {
            return true;
        }
        // Long unseparated alphanumeric run mixing letters and digits
        // (hash/secret-like); hyphenated workspace names are unaffected.
        if cleaned.len() >= 24
            && !cleaned.contains(['-', '_', '.'])
            && cleaned.chars().all(|c| c.is_ascii_alphanumeric())
            && cleaned.chars().any(|c| c.is_ascii_digit())
            && cleaned.chars().any(|c| c.is_ascii_alphabetic())
        {
            return true;
        }
    }
    false
}

fn build_context(
    kind: AgentKind,
    project: Option<String>,
    privacy: crate::context::ContextPrivacy,
) -> Option<RichContext> {
    let capability = if project.is_some() {
        CapabilityLevel::L2
    } else {
        CapabilityLevel::L1
    };
    let (details, activity) = if privacy.show_activity_detail {
        let label = kind.generic_label();
        (Some(label.to_string()), Some(label.to_string()))
    } else {
        (None, None)
    };
    finalize_context(RichContext {
        details,
        state: None,
        project,
        file: None,
        activity,
        language_or_tag: None,
        is_dirty: false,
        capability,
    })
}

impl ContextExtractor for AiAgentsExtractor {
    fn id(&self) -> &'static str {
        "ai-agents"
    }

    fn matches(&self, profile_id: &str, exe_name: &str) -> bool {
        resolved_kind(profile_id, exe_name).is_some()
    }

    fn extract(&self, input: &ContextInput<'_>) -> Option<RichContext> {
        let kind = resolved_kind(input.profile_id, input.exe_name)?;
        if !input.privacy.any_enabled() {
            return None;
        }
        // Claude Desktop titles are chat conversation titles (summaries of
        // the user's prompt). They are suppressed unconditionally: never a
        // project, file, detail, or state — only the generic L1 label when
        // activity detail is explicitly allowed.
        if kind == AgentKind::ClaudeDesktop {
            return build_context(kind, None, input.privacy);
        }
        let title = normalize_title(input.window_title);
        let project = if input.privacy.show_project_name {
            structured_workspace(&title, kind).and_then(|candidate| {
                clean_workspace_identifier(&candidate)
            })
        } else {
            None
        };
        build_context(kind, project, input.privacy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::ContextPrivacy;

    const T3: (&str, &str) = ("t3-code", "T3 Code.exe");
    const T3_BETA: (&str, &str) = ("t3-code", "T3 Code (Beta).exe");
    const CLAUDE: (&str, &str) = ("claude-desktop", "claude.exe");
    const OPENCODE: (&str, &str) = ("opencode", "opencode.exe");
    const OPENCODE_DESKTOP: (&str, &str) = ("opencode", "opencode-desktop.exe");
    const CODEX_DESKTOP: (&str, &str) = ("codex-desktop", "ChatGPT.exe");
    const CODEX_CLI: (&str, &str) = ("codex-cli", "codex.exe");
    const ALL_AGENTS: [(&str, &str); 5] = [T3, CLAUDE, OPENCODE, CODEX_DESKTOP, CODEX_CLI];

    fn input<'a>(pair: (&'a str, &'a str), title: &'a str, privacy: ContextPrivacy) -> ContextInput<'a> {
        ContextInput {
            profile_id: pair.0,
            exe_name: pair.1,
            window_title: title,
            privacy,
        }
    }

    fn extract(pair: (&str, &str), title: &str, privacy: ContextPrivacy) -> Option<RichContext> {
        AiAgentsExtractor.extract(&input(pair, title, privacy))
    }

    fn project_only() -> ContextPrivacy {
        ContextPrivacy {
            show_project_name: true,
            show_file_name: false,
            show_activity_detail: false,
        }
    }

    fn detail_only() -> ContextPrivacy {
        ContextPrivacy {
            show_project_name: false,
            show_file_name: false,
            show_activity_detail: true,
        }
    }

    /// All emitted text fields concatenated, for leak assertions.
    fn emitted(ctx: &RichContext) -> String {
        [
            ctx.details.as_deref(),
            ctx.state.as_deref(),
            ctx.project.as_deref(),
            ctx.file.as_deref(),
            ctx.activity.as_deref(),
            ctx.language_or_tag.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" | ")
    }

    fn assert_no_leak(ctx: &RichContext, forbidden: &[&str]) {
        let text = emitted(ctx).to_ascii_lowercase();
        for needle in forbidden {
            if needle.is_empty() {
                continue;
            }
            assert!(
                !text.contains(&needle.to_ascii_lowercase()),
                "leaked {needle:?} into {text:?}"
            );
        }
    }

    #[test]
    fn extractor_id_is_ai_agents() {
        assert_eq!(AiAgentsExtractor.id(), "ai-agents");
    }

    #[test]
    fn matches_profiles_and_executables_case_insensitively() {
        let ex = AiAgentsExtractor;
        for (profile, exe) in [
            ("t3-code", "T3 Code.exe"),
            ("T3-Code", "t3 code.exe"),
            ("t3-code", "T3 Code (Beta).exe"),
            ("t3-code", "T3 CODE (BETA).EXE"),
            ("claude-desktop", "claude.exe"),
            ("Claude-Desktop", "CLAUDE.EXE"),
            ("opencode", "opencode.exe"),
            ("OpenCode", "OPENCODE.EXE"),
            ("opencode", "opencode-desktop.exe"),
            ("opencode", "OpenCode-Desktop.exe"),
            ("codex-desktop", "ChatGPT.exe"),
            ("Codex-Desktop", "chatgpt.exe"),
            ("codex-cli", "codex.exe"),
            ("CODEX-CLI", "CODEX.EXE"),
            // Profile-only and exe-only identification.
            ("t3-code", ""),
            ("", "T3 Code.exe"),
            ("", "opencode-desktop.exe"),
            ("", "ChatGPT.exe"),
        ] {
            assert!(ex.matches(profile, exe), "should match {profile}/{exe}");
        }
        for (profile, exe) in [
            ("vscode", "Code.exe"),
            ("blender", "blender.exe"),
            ("antigravity", "Antigravity.exe"),
            ("", ""),
            ("unknown-app", "unknown.exe"),
        ] {
            assert!(!ex.matches(profile, exe), "should not match {profile}/{exe}");
        }
    }

    #[test]
    fn claude_code_profile_is_never_misclassified_as_claude_desktop() {
        let ex = AiAgentsExtractor;
        assert!(!ex.matches("claude-code", "claude.exe"));
        assert!(!ex.matches("Claude-Code", "Claude.EXE"));
        assert!(!ex.matches("CLAUDE-CODE", "claude.exe"));
        for privacy in [ContextPrivacy::full(), ContextPrivacy::strict(), detail_only()] {
            assert_eq!(
                extract(("claude-code", "claude.exe"), "Claude - signal", privacy),
                None
            );
            assert_eq!(
                extract(("claude-code", "claude.exe"), "How do I fix my AWS secret key?", privacy),
                None
            );
        }
    }

    #[test]
    fn strict_privacy_always_returns_none() {
        let titles = [
            "",
            "T3 Code - signal",
            "OpenCode - signal",
            "Codex - backend-api",
            "SIGNAL-private \u{2014} T3 Code",
            "How do I fix my AWS secret key?",
            "Claude",
        ];
        for pair in ALL_AGENTS {
            for title in titles {
                assert_eq!(extract(pair, title, ContextPrivacy::strict()), None, "{pair:?} {title}");
                assert_eq!(extract(pair, title, ContextPrivacy::default()), None, "{pair:?} {title}");
            }
        }
        // File-name-only permission yields nothing for these agents.
        let file_only = ContextPrivacy {
            show_project_name: false,
            show_file_name: true,
            show_activity_detail: false,
        };
        for pair in ALL_AGENTS {
            assert_eq!(extract(pair, "OpenCode - signal", file_only), None, "{pair:?}");
        }
    }

    #[test]
    fn claude_desktop_chat_titles_are_always_stripped_even_when_full() {
        let titles = [
            "How do I fix my AWS secret key?",
            "Refactor auth middleware for alice@corp.com",
            "Fix the failing production test in the payment module",
            "Claude - backend-api",
            "backend-api \u{2014} Claude",
            "Claude",
            "",
            "SIGNAL-private \u{2014} Claude",
            r"C:\Users\alice\Projects\signal",
            "Explain quantum computing like I am five years old please",
        ];
        for title in titles {
            let ctx = extract(CLAUDE, title, ContextPrivacy::full())
                .unwrap_or_else(|| panic!("expected generic context for {title:?}"));
            assert_eq!(ctx.project, None, "title {title:?}");
            assert_eq!(ctx.file, None, "title {title:?}");
            assert_eq!(ctx.state, None, "title {title:?}");
            assert_eq!(ctx.language_or_tag, None, "title {title:?}");
            assert_eq!(ctx.details.as_deref(), Some("AI chat session"), "title {title:?}");
            assert_eq!(ctx.activity.as_deref(), Some("AI chat session"), "title {title:?}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "title {title:?}");
            assert_no_leak(&ctx, &[title, "alice@corp.com", "alice", "AWS secret", "backend-api"]);
        }
        // Detail-only permission still yields the generic label.
        let ctx = extract(CLAUDE, "How do I fix my AWS secret key?", detail_only()).unwrap();
        assert_eq!(ctx.activity.as_deref(), Some("AI chat session"));
        // Project-only permission yields nothing: Claude never emits a project.
        assert_eq!(extract(CLAUDE, "Claude - backend-api", project_only()), None);
        assert_eq!(extract(CLAUDE, "backend-api \u{2014} Claude", project_only()), None);
    }

    #[test]
    fn prompt_like_titles_are_rejected_across_all_agents() {
        let titles = [
            "How do I fix my AWS secret key?",
            "Refactor auth middleware for alice@corp.com",
            "Please help me debug the production crash and write tests for the payment module",
            "Fix bug in foo.py and refactor bar.rs; also explain alice@example.com",
            "T3 Code - How do I fix my AWS secret key?",
            "OpenCode - Refactor auth middleware for alice@corp.com",
            "Codex - Please refactor the authentication middleware for production",
            "codex - fix the payment bug! also check https://example.com/secret",
            "Multi sentence title. Another sentence here! And a third question?",
            "\"How do I deploy this?\" she asked in the chat window today",
            "T3 Code - why is my build failing?: errors everywhere",
        ];
        for pair in ALL_AGENTS {
            for title in titles {
                // Project-only: a prompt title must never become a project.
                assert_eq!(
                    extract(pair, title, project_only()),
                    None,
                    "{pair:?} project-only leaked {title:?}"
                );
                // Full: only the generic label may remain, with no leak.
                let ctx = extract(pair, title, ContextPrivacy::full())
                    .unwrap_or_else(|| panic!("{pair:?} {title} should fall back to generic"));
                assert_eq!(ctx.project, None, "{pair:?} {title}");
                assert_eq!(ctx.file, None, "{pair:?} {title}");
                assert_eq!(ctx.state, None, "{pair:?} {title}");
                assert_eq!(ctx.capability, CapabilityLevel::L1, "{pair:?} {title}");
                let expected = if pair == CLAUDE {
                    "AI chat session"
                } else {
                    "AI coding session"
                };
                assert_eq!(ctx.activity.as_deref(), Some(expected), "{pair:?} {title}");
                assert_no_leak(
                    &ctx,
                    &[
                        "How do I fix",
                        "AWS secret",
                        "alice@corp.com",
                        "alice@example.com",
                        "Refactor auth",
                        "payment module",
                        "foo.py",
                        "example.com",
                        "secret key",
                    ],
                );
                let _ = title;
            }
        }
    }

    #[test]
    fn embedded_tokens_emails_and_paths_are_never_leaked() {
        let secrets = [
            "sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "sk-proj-1234567890abcdef1234567890abcdef1234567890",
            "sk-1234567890abcdef1234",
            "ghp_1234567890abcdefghijklmnopqrstuv",
            "github_pat_11ABCDEFG0aBcDeFgHiJkL_mNoPqRsTuVwXyZ0123456789abcd",
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c",
            "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123456",
            "alice@corp.com",
            "bob.smith+dev@example.co.uk",
            r"C:\Users\alice\Projects\signal\main.rs",
            r"C:\Users\alice\secret.rs",
            "/home/alice/work/signal/project",
            "/Users/alice/work/signal/project/file.txt",
            "https://example.com/callback?token=supersecrettokenvalue123456",
            "AKIAIOSFODNN7EXAMPLE",
        ];
        let forbidden: Vec<&str> = secrets
            .iter()
            .copied()
            .chain(["alice", "Users", "sk-ant", "sk-proj", "sk-1234", "ghp_", "eyJhbGci", "AKIAIOSFODNN7"])
            .collect();
        for pair in ALL_AGENTS {
            for secret in secrets {
                let titles = [
                    secret.to_string(),
                    format!("T3 Code - {secret}"),
                    format!("OpenCode - {secret}"),
                    format!("Codex - {secret}"),
                    format!("{secret} \u{2014} T3 Code"),
                    format!("{secret} - OpenCode"),
                    format!("{secret} - Codex"),
                    format!("Working on {secret} in the editor window today"),
                ];
                for title in &titles {
                    // Project-only must never surface any of these.
                    assert_eq!(
                        extract(pair, title, project_only()),
                        None,
                        "{pair:?} leaked project from {title:?}"
                    );
                    let ctx = extract(pair, title, ContextPrivacy::full())
                        .unwrap_or_else(|| panic!("{pair:?} {title} should fall back to generic"));
                    assert_eq!(ctx.project, None, "{pair:?} {title}");
                    assert_eq!(ctx.file, None, "{pair:?} {title}");
                    assert_no_leak(&ctx, &forbidden);
                }
            }
        }
    }

    #[test]
    fn valid_structured_workspace_names_extract_cleanly() {
        let cases: [( (&str, &str), &str, &str); 14] = [
            (T3, "SIGNAL-private \u{2014} T3 Code", "SIGNAL-private"),
            (T3_BETA, "my-workspace - T3 Code (Beta)", "my-workspace"),
            (T3, "T3 Code - signal", "signal"),
            (T3_BETA, "T3 Code (Beta) - backend-api", "backend-api"),
            (T3, "my_project \u{2013} T3 Code", "my_project"),
            (T3, "T3 Code - My Project", "My Project"),
            (OPENCODE, "OpenCode - signal", "signal"),
            (OPENCODE_DESKTOP, "signal \u{2014} OpenCode", "signal"),
            (OPENCODE, "my_project - OpenCode", "my_project"),
            (OPENCODE, "OpenCode - my project", "my project"),
            (CODEX_DESKTOP, "Codex - backend-api", "backend-api"),
            (CODEX_CLI, "backend-api - Codex", "backend-api"),
            (CODEX_CLI, "Codex - signal.private", "signal.private"),
            (OPENCODE, "OpenCode \u{2014} backend-api", "backend-api"),
        ];
        for (pair, title, expected) in cases {
            // Project-only permission: clean L2 extraction, nothing else.
            let ctx = extract(pair, title, project_only())
                .unwrap_or_else(|| panic!("{pair:?} {title} should extract"));
            assert_eq!(ctx.project.as_deref(), Some(expected), "{pair:?} {title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{pair:?} {title}");
            assert_eq!(ctx.details, None, "{pair:?} {title}");
            assert_eq!(ctx.activity, None, "{pair:?} {title}");
            assert_eq!(ctx.file, None, "{pair:?} {title}");
            assert_eq!(ctx.state, None, "{pair:?} {title}");
            assert_eq!(ctx.language_or_tag, None, "{pair:?} {title}");
            // Full permission: same project, plus the generic label.
            let ctx = extract(pair, title, ContextPrivacy::full()).unwrap();
            assert_eq!(ctx.project.as_deref(), Some(expected), "{pair:?} {title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{pair:?} {title}");
            assert_eq!(ctx.activity.as_deref(), Some("AI coding session"), "{pair:?} {title}");
        }
    }

    #[test]
    fn valid_workspaces_are_suppressed_when_show_project_name_is_false() {
        let suppressed = ContextPrivacy {
            show_project_name: false,
            show_file_name: true,
            show_activity_detail: true,
        };
        let cases: [((&str, &str), &str); 6] = [
            (T3, "SIGNAL-private \u{2014} T3 Code"),
            (OPENCODE, "OpenCode - signal"),
            (CODEX_DESKTOP, "Codex - backend-api"),
            (CODEX_CLI, "backend-api - Codex"),
            (T3_BETA, "my-workspace - T3 Code (Beta)"),
            (OPENCODE_DESKTOP, "signal \u{2014} OpenCode"),
        ];
        for (pair, title) in cases {
            let ctx = extract(pair, title, suppressed)
                .unwrap_or_else(|| panic!("{pair:?} {title} should fall back to generic"));
            assert_eq!(ctx.project, None, "{pair:?} {title}");
            assert_eq!(ctx.file, None, "{pair:?} {title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{pair:?} {title}");
            assert_eq!(ctx.activity.as_deref(), Some("AI coding session"), "{pair:?} {title}");
            assert_no_leak(&ctx, &["SIGNAL-private", "backend-api", "my-workspace"]);
        }
        // Without project or detail permission there is nothing to emit.
        let neither = ContextPrivacy {
            show_project_name: false,
            show_file_name: true,
            show_activity_detail: false,
        };
        for (pair, title) in cases {
            assert_eq!(extract(pair, title, neither), None, "{pair:?} {title}");
        }
    }

    #[test]
    fn invalid_structured_candidates_fall_back_to_generic_or_none() {
        let invalid_titles = [
            "OpenCode - fix the auth bug now please",
            "OpenCode - How do I fix this?",
            "Codex - backend-api: fix the login bug",
            "T3 Code - \"quoted workspace name here\"",
            "T3 Code - it's broken badly today",
            "OpenCode - C:\\Users\\alice\\signal",
            "OpenCode - /home/alice/signal",
            "Codex - https://example.com/repo",
            "Codex - www.example.com/repo",
            "T3 Code - signal - OpenCode",
            "OpenCode - signal - backend-api",
        ];
        let long_candidate = format!("OpenCode - {}", "a".repeat(49));
        let long_title = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let forbidden = ["alice", "example.com", "fix the", "How do I", "backend-api: fix"];
        for pair in [T3, OPENCODE, CODEX_DESKTOP, CODEX_CLI] {
            for title in invalid_titles {
                assert_eq!(extract(pair, title, project_only()), None, "{pair:?} {title}");
                let ctx = extract(pair, title, ContextPrivacy::full()).unwrap();
                assert_eq!(ctx.project, None, "{pair:?} {title}");
                assert_eq!(ctx.capability, CapabilityLevel::L1, "{pair:?} {title}");
                assert_no_leak(&ctx, &forbidden);
            }
            assert_eq!(extract(pair, &long_candidate, project_only()), None, "{pair:?}");
            let ctx = extract(pair, &long_candidate, ContextPrivacy::full()).unwrap();
            assert_eq!(ctx.project, None, "{pair:?}");
            assert_no_leak(&ctx, &[long_title]);
        }
    }

    #[test]
    fn bare_brand_empty_and_unstructured_titles_do_not_yield_projects() {
        let titles = ["", "T3 Code", "OpenCode", "Codex", "ChatGPT", "Claude", "signal", "backend-api", "T3 Code (Beta)"];
        for pair in ALL_AGENTS {
            for title in titles {
                assert_eq!(extract(pair, title, project_only()), None, "{pair:?} {title:?}");
                if let Some(ctx) = extract(pair, title, ContextPrivacy::full()) {
                    assert_eq!(ctx.project, None, "{pair:?} {title:?}");
                    assert_eq!(ctx.capability, CapabilityLevel::L1, "{pair:?} {title:?}");
                    assert_no_leak(&ctx, &["signal", "backend-api"]);
                }
            }
        }
    }

    #[test]
    fn brand_matching_in_titles_is_case_insensitive() {
        let cases: [((&str, &str), &str, &str); 4] = [
            (T3, "t3 code - SIGNAL", "SIGNAL"),
            (OPENCODE, "OPENCODE - Signal", "Signal"),
            (CODEX_CLI, "codex - Backend-API", "Backend-API"),
            (CODEX_DESKTOP, "BACKEND-API \u{2014} CODEX", "BACKEND-API"),
        ];
        for (pair, title, expected) in cases {
            let ctx = extract(pair, title, project_only()).unwrap();
            assert_eq!(ctx.project.as_deref(), Some(expected), "{pair:?} {title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{pair:?} {title}");
        }
    }

    #[test]
    fn model_reasoning_and_task_state_are_never_invented() {
        let titles = [
            "OpenCode - signal",
            "Codex - backend-api",
            "T3 Code - signal",
            "How do I fix my AWS secret key?",
            "Claude",
            "",
        ];
        for pair in ALL_AGENTS {
            for title in titles {
                if let Some(ctx) = extract(pair, title, ContextPrivacy::full()) {
                    assert_eq!(ctx.language_or_tag, None, "{pair:?} {title}");
                    assert!(!ctx.is_dirty, "{pair:?} {title}");
                    assert_no_leak(
                        &ctx,
                        &[
                            "gpt-",
                            "claude-sonnet",
                            "opus",
                            "reasoning",
                            "thinking",
                            "tokens used",
                            "in progress",
                        ],
                    );
                }
            }
        }
    }

    #[test]
    fn secret_shaped_structured_candidates_are_rejected_directly() {
        // Direct guard checks for token shapes that survive word-count and
        // punctuation rules when they occupy the whole workspace slot.
        for candidate in [
            "sk-1234567890abcdef1234",
            "ghp_1234567890abcdefghij",
            "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123456",
            "a1b2c3d4e5f6a7b8c9d0e1f2", // 24-char mixed alphanumeric run
            ".env",
            "secrets.yaml",
            "alice@corp.com",
            "C:\\Users\\alice\\signal",
            "/home/alice/signal",
        ] {
            assert_eq!(clean_workspace_identifier(candidate), None, "{candidate}");
        }
        for candidate in ["signal", "SIGNAL-private", "backend-api", "my_project", "My Project"] {
            assert_eq!(
                clean_workspace_identifier(candidate).as_deref(),
                Some(candidate),
                "{candidate}"
            );
        }
    }

    #[test]
    fn non_matching_apps_return_none() {
        let ex = AiAgentsExtractor;
        for (profile, exe) in [("vscode", "Code.exe"), ("blender", "blender.exe"), ("", "")] {
            let ctx = ex.extract(&ContextInput {
                profile_id: profile,
                exe_name: exe,
                window_title: "OpenCode - signal",
                privacy: ContextPrivacy::full(),
            });
            assert_eq!(ctx, None, "{profile}/{exe}");
        }
    }
}
