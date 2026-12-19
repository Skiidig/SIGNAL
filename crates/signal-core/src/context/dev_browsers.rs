//! Developer browsers rich context classifier (Chrome, Zen, Edge, Firefox, Brave, Arc).
//!
//! Strict allowlist-only, fail-closed classification of browser tab titles:
//! only GitHub repositories (validated `owner/repo` slugs), localhost dev
//! servers (host + valid port, port only), and known public developer
//! documentation sites produce context. Everything else — banking, mail,
//! social, search, chat, new-tab, and random pages — returns `None` so the
//! caller stays at the generic L1 "Web browsing" label. Private / Incognito /
//! InPrivate / Tor windows always return `None`, regardless of privacy flags.
//! PR/issue titles, search queries, URL paths, and tokens are never emitted.

use crate::context::{
    finalize_context, normalize_title, sanitize_repo_slug, ContextExtractor, ContextInput,
    RichContext,
};
use crate::model::CapabilityLevel;

#[derive(Clone, Copy, Debug, Default)]
pub struct DevBrowsersExtractor;

/// Browser window-title phrases stripped from the end of a tab title.
const BROWSER_PHRASES: &[&str] = &[
    "google chrome",
    "zen browser",
    "microsoft edge",
    "mozilla firefox",
    "brave",
    "arc",
];

/// Separators browsers place before their window-title suffix.
const TITLE_SEPARATORS: &[&str] = &[" - ", " — ", " – "];

impl ContextExtractor for DevBrowsersExtractor {
    fn id(&self) -> &'static str {
        "dev-browsers"
    }

    fn matches(&self, profile_id: &str, exe_name: &str) -> bool {
        is_browser_identifier(profile_id) || is_browser_identifier(exe_name)
    }

    fn extract(&self, input: &ContextInput<'_>) -> Option<RichContext> {
        if !self.matches(input.profile_id, input.exe_name) {
            return None;
        }
        // Strict (fail-closed) privacy: no rich context at all.
        if !input.privacy.any_enabled() {
            return None;
        }

        let normalized = normalize_title(input.window_title);
        if normalized.is_empty() || is_private_or_tor_window(&normalized) {
            return None;
        }

        let core = strip_browser_suffixes(&normalized);
        if core.is_empty() {
            return None;
        }

        // GitHub repositories: base activity/tag always (when not strict);
        // the validated owner/repo slug only with show_project_name.
        if let Some(slug) = extract_github_slug(&core) {
            let project = if input.privacy.show_project_name {
                Some(slug)
            } else {
                None
            };
            return finalize_context(RichContext {
                details: None,
                state: None,
                project,
                file: None,
                activity: Some("Browsing GitHub".to_string()),
                language_or_tag: Some("github".to_string()),
                is_dirty: false,
                capability: CapabilityLevel::L2,
            });
        }

        // Localhost dev servers: base activity/tag always (when not strict);
        // the port detail only with show_activity_detail. Paths, queries and
        // tokens after the port are never copied anywhere.
        if let Some(port) = extract_localhost_port(&core) {
            let details = if input.privacy.show_activity_detail {
                Some(format!("Localhost :{port}"))
            } else {
                None
            };
            return finalize_context(RichContext {
                details,
                state: None,
                project: None,
                file: None,
                activity: Some("Local development".to_string()),
                language_or_tag: Some("localhost".to_string()),
                is_dirty: false,
                capability: CapabilityLevel::L2,
            });
        }

        // Known public developer documentation: only a generic category
        // label is emitted, and only with show_activity_detail. The specific
        // page/question/search title is never emitted.
        if input.privacy.show_activity_detail {
            if let Some(label) = docs_label(&core) {
                return finalize_context(RichContext {
                    details: None,
                    state: None,
                    project: None,
                    file: None,
                    activity: Some(label.to_string()),
                    language_or_tag: Some("docs".to_string()),
                    is_dirty: false,
                    capability: CapabilityLevel::L2,
                });
            }
        }

        None
    }
}

/// Case-insensitive match for the six supported browsers, accepting either
/// the profile identifier (`microsoft-edge`) or the executable name
/// (`msedge.exe`, also bare stems such as `zen` / `msedge`) in either slot.
fn is_browser_identifier(value: &str) -> bool {
    let lowered = value.trim().to_ascii_lowercase();
    let stem = lowered.strip_suffix(".exe").unwrap_or(&lowered);
    matches!(
        stem,
        "chrome"
            | "zen-browser"
            | "zen"
            | "microsoft-edge"
            | "msedge"
            | "firefox"
            | "brave"
            | "arc"
    )
}

/// Strip a suffix from `title` comparing ASCII-case-insensitively.
fn strip_suffix_ci<'a>(title: &'a str, suffix: &str) -> Option<&'a str> {
    let lower_title = title.to_ascii_lowercase();
    let lower_suffix = suffix.to_ascii_lowercase();
    lower_title
        .ends_with(&lower_suffix)
        .then(|| &title[..title.len() - suffix.len()])
}

/// Split off the last ` - ` / ` — ` / ` – ` segment, if any.
fn split_last_dash_segment(title: &str) -> Option<(&str, &str)> {
    let mut best: Option<(usize, usize)> = None;
    for sep in TITLE_SEPARATORS {
        if let Some(index) = title.rfind(sep) {
            let replace = match best {
                Some((best_index, _)) => index > best_index,
                None => true,
            };
            if replace {
                best = Some((index, sep.len()));
            }
        }
    }
    best.map(|(index, len)| (&title[..index], &title[index + len..]))
}

/// Strip ` and <n> more pages` (Edge multi-tab summary) from the very end.
fn strip_more_pages_suffix(title: &str) -> Option<String> {
    let lower = title.to_ascii_lowercase();
    let mut search = 0usize;
    while let Some(rel) = lower[search..].find(" and ") {
        let start = search + rel;
        let rest = &lower[start + " and ".len()..];
        let digits_len = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits_len > 0 {
            let tail = &rest[digits_len..];
            if tail == " more pages" || tail == " more page" {
                let prefix = &title[..start];
                if !prefix.trim().is_empty() {
                    return Some(prefix.trim_end().to_string());
                }
            }
        }
        search = start + " and ".len();
    }
    None
}

/// Strip Edge's ` and <n> more pages - <profile>` composite from the end,
/// where `<profile>` is an arbitrary (user-named) profile segment.
fn strip_edge_more_pages_profile(title: &str) -> Option<String> {
    let lower = title.to_ascii_lowercase();
    let mut search = 0usize;
    while let Some(rel) = lower[search..].find(" and ") {
        let start = search + rel;
        let rest = &lower[start + " and ".len()..];
        let digits_len = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits_len > 0 {
            let tail = &rest[digits_len..];
            let after_pages = tail
                .strip_prefix(" more pages")
                .or_else(|| tail.strip_prefix(" more page"));
            if let Some(after_pages) = after_pages {
                for sep in TITLE_SEPARATORS {
                    if let Some(profile) = after_pages.strip_prefix(sep) {
                        let profile = profile.trim();
                        let has_further_segment = TITLE_SEPARATORS
                            .iter()
                            .any(|further| profile.contains(further));
                        if !profile.is_empty() && !has_further_segment {
                            let prefix = &title[..start];
                            if !prefix.trim().is_empty() {
                                return Some(prefix.trim_end().to_string());
                            }
                        }
                    }
                }
            }
        }
        search = start + " and ".len();
    }
    None
}

/// Strip a trailing profile segment (` - Profile 1`, ` - Work`, ` - Personal`).
fn strip_profile_suffix(title: &str) -> Option<String> {
    let (prefix, segment) = split_last_dash_segment(title)?;
    if prefix.trim().is_empty() {
        return None;
    }
    let segment = segment.trim().to_ascii_lowercase();
    let is_numbered_profile = segment
        .strip_prefix("profile ")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()));
    if segment == "profile" || segment == "personal" || segment == "work" || is_numbered_profile {
        Some(prefix.trim_end().to_string())
    } else {
        None
    }
}

/// Remove browser window suffixes (and Edge profile / multi-tab suffixes)
/// from a normalized tab title, repeatedly, in either nesting order.
fn strip_browser_suffixes(title: &str) -> String {
    let mut current = title.trim_end().to_string();
    loop {
        if BROWSER_PHRASES.contains(&current.to_ascii_lowercase().as_str()) {
            return String::new();
        }

        let mut stripped_browser: Option<String> = None;
        'outer: for phrase in BROWSER_PHRASES {
            for sep in TITLE_SEPARATORS {
                let suffix = format!("{sep}{phrase}");
                if let Some(prefix) = strip_suffix_ci(&current, &suffix) {
                    stripped_browser = Some(prefix.trim_end().to_string());
                    break 'outer;
                }
            }
        }
        if let Some(stripped) = stripped_browser {
            current = stripped;
            continue;
        }
        if let Some(stripped) = strip_edge_more_pages_profile(&current) {
            current = stripped;
            continue;
        }
        if let Some(stripped) = strip_profile_suffix(&current) {
            current = stripped;
            continue;
        }
        if let Some(stripped) = strip_more_pages_suffix(&current) {
            current = stripped;
            continue;
        }
        break;
    }
    current.trim().to_string()
}

/// Private / Incognito / InPrivate / Tor windows always yield no context.
/// Matching is token-aware for `private` / `tor` so ordinary words such as
/// "editor" or "History" do not trigger a rejection on their own.
fn is_private_or_tor_window(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    if lower.contains("incognito")
        || lower.contains("inprivate")
        || lower.contains("in-private")
        || lower.contains("private browsing")
        || lower.contains("private window")
        || lower.contains("private tab")
    {
        return true;
    }
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| token == "private" || token == "tor")
}

/// Split a title into segments on the separators used by web page titles.
fn title_segments(core: &str) -> Vec<&str> {
    let mut segments: Vec<&str> = vec![core];
    for sep in [" | ", " - ", " — ", " – ", " · "] {
        let mut next: Vec<&str> = Vec::new();
        for segment in segments {
            next.extend(segment.split(sep));
        }
        segments = next;
    }
    segments
        .into_iter()
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .collect()
}

/// Validate a GitHub slug on top of [`sanitize_repo_slug`]: GitHub owner
/// names never contain a dot, so a dotted "owner" (e.g. the hostname in a
/// `doc.rust-lang.org/std` URL-as-title) is a host/path, not a repository.
fn sanitize_github_slug(raw: &str) -> Option<String> {
    let slug = sanitize_repo_slug(raw)?;
    let owner = slug.split('/').next()?;
    if owner.contains('.') {
        None
    } else {
        Some(slug)
    }
}

/// Extract a validated slug from a segment of the form `owner/repo: ...`.
fn slug_before_colon(segment: &str) -> Option<String> {
    let (before, _after) = segment.trim().split_once(':')?;
    let before = before.trim();
    if before.is_empty() || before.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    sanitize_github_slug(before)
}

/// Extract a validated `owner/repo` slug from a `github.com/owner/repo` URL
/// appearing in the title (the no-page-title URL case).
fn slug_after_github_domain(core: &str) -> Option<String> {
    let lower = core.to_ascii_lowercase();
    let start = lower.find("github.com/")? + "github.com/".len();
    let rest = &core[start..];
    let mut parts = rest.split('/');
    let owner = parts.next()?.trim();
    let repo_raw = parts.next()?;
    let repo = repo_raw
        .split(|c: char| c.is_whitespace() || c == '?' || c == '#')
        .next()?
        .trim()
        .trim_matches(['"', '\'', '(', ')', '[', ']', '<', '>', ',', ';']);
    let candidate = format!("{owner}/{repo}");
    sanitize_github_slug(&candidate)
}

/// Recognize a GitHub repository title and return its validated slug.
///
/// Recognized shapes: a bare `owner/repo`, a leading `owner/repo: ...`,
/// a `·`-separated segment that is exactly a slug (GitHub's
/// `<page> · owner/repo · GitHub` format, which covers PR/issue titles
/// without ever emitting them), `GitHub - owner/repo`, and — when the word
/// GitHub is present — dash segments / whitespace tokens / a
/// `github.com/owner/repo` URL in the title.
fn extract_github_slug(core: &str) -> Option<String> {
    let trimmed = core.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(slug) = sanitize_github_slug(trimmed) {
        return Some(slug);
    }
    if let Some(slug) = slug_before_colon(trimmed) {
        return Some(slug);
    }

    let lower = trimmed.to_ascii_lowercase();
    let has_github = lower.contains("github");

    let dot_segments: Vec<&str> = trimmed.split(['·', '•']).map(str::trim).collect();
    if dot_segments.len() > 1 {
        for (index, segment) in dot_segments.iter().enumerate() {
            if index == 0 && !has_github {
                continue;
            }
            if let Some(slug) = sanitize_github_slug(segment) {
                return Some(slug);
            }
            if let Some(slug) = slug_before_colon(segment) {
                return Some(slug);
            }
        }
    }

    if !has_github {
        return None;
    }
    if let Some(slug) = slug_after_github_domain(trimmed) {
        return Some(slug);
    }
    for segment in title_segments(trimmed) {
        if let Some(slug) = sanitize_github_slug(segment) {
            return Some(slug);
        }
    }
    for token in trimmed.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '(' | ')' | '[' | ']' | '<' | '>' | ',' | ';' | ':'
            )
        });
        if let Some(slug) = sanitize_github_slug(cleaned) {
            return Some(slug);
        }
        if let Some(slug) = slug_before_colon(cleaned) {
            return Some(slug);
        }
    }
    None
}

/// Extract a valid localhost port from the title, if one is present.
///
/// Only the numeric port is returned; anything after it (path, query string,
/// auth token) is never copied. The host must start at a token boundary so
/// lookalikes such as `evilocalhost:3000` or `my.localhost:3000` do not match.
fn extract_localhost_port(core: &str) -> Option<u16> {
    const HOSTS: &[&str] = &["localhost:", "127.0.0.1:", "[::1]:", "::1:"];
    let lower = core.to_ascii_lowercase();
    let mut best: Option<(usize, u16)> = None;

    for host in HOSTS {
        let mut search = 0usize;
        while let Some(rel) = lower[search..].find(host) {
            let start = search + rel;
            let boundary_ok = start == 0
                || !core[..start]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
            if boundary_ok {
                let port_start = start + host.len();
                let digits_len: usize = lower[port_start..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .map(char::len_utf8)
                    .sum();
                if digits_len > 0 {
                    let after_index = port_start + digits_len;
                    let after_ok = after_index >= core.len()
                        || !core[after_index..]
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
                    if after_ok {
                        if let Ok(value) = core[port_start..after_index].parse::<u32>() {
                            if (1..=65535).contains(&value) {
                                let replace = match best {
                                    Some((best_start, _)) => start < best_start,
                                    None => true,
                                };
                                if replace {
                                    best = Some((start, value as u16));
                                }
                            }
                        }
                    }
                }
            }
            search = start + host.len();
            if search >= lower.len() {
                break;
            }
        }
    }
    best.map(|(_, port)| port)
}

/// Map a title to a safe generic documentation label, or `None` when the
/// title is not on the strict developer-documentation allowlist. Only the
/// site identity is used; page-specific titles are never returned.
fn docs_label(core: &str) -> Option<&'static str> {
    let lower = core.to_ascii_lowercase();
    let segments = title_segments(core);
    let seg_lowers: Vec<String> = segments
        .iter()
        .map(|segment| segment.to_ascii_lowercase())
        .collect();
    let first = seg_lowers.first().map(String::as_str).unwrap_or("");
    let last = seg_lowers.last().map(String::as_str).unwrap_or("");
    let edge_segment_is = |name: &str| first == name || last == name;

    // MDN Web Docs
    if lower.contains("developer.mozilla.org")
        || seg_lowers
            .iter()
            .any(|s| s == "mdn" || s == "mdn web docs" || s.contains("mdn web docs"))
    {
        return Some("Reading MDN docs");
    }
    // Rust documentation: docs.rs, doc.rust-lang.org, The Rust Programming Language
    if lower.contains("docs.rs")
        || lower.contains("doc.rust-lang.org")
        || seg_lowers
            .iter()
            .any(|s| s.contains("the rust programming language") || s.contains("rust docs"))
    {
        return Some("Reading Rust docs");
    }
    // Stack Overflow (generic label only; question titles never emitted)
    if seg_lowers.iter().any(|s| s == "stack overflow") {
        return Some("Reading developer docs");
    }
    // crates.io
    if lower.contains("crates.io") {
        return Some("Reading developer docs");
    }
    // npmjs
    if lower.contains("npmjs") || seg_lowers.iter().any(|s| s == "npm") {
        return Some("Reading developer docs");
    }
    // Python Docs
    if lower.contains("docs.python.org")
        || seg_lowers
            .iter()
            .any(|s| s.contains("python") && (s.contains("documentation") || s.contains("docs")))
    {
        return Some("Reading Python docs");
    }
    // TypeScript Docs
    if lower.contains("typescriptlang.org")
        || seg_lowers.iter().any(|s| {
            s.contains("typescript docs")
                || s.contains("typescript documentation")
                || s.contains("typescript handbook")
        })
        || edge_segment_is("typescript")
    {
        return Some("Reading TypeScript docs");
    }
    // React Docs
    if lower.contains("react.dev")
        || seg_lowers.iter().any(|s| s.contains("react docs"))
        || edge_segment_is("react")
    {
        return Some("Reading React docs");
    }
    // Tauri Docs
    if lower.contains("tauri.app")
        || seg_lowers
            .iter()
            .any(|s| s.contains("tauri docs") || s.contains("tauri documentation"))
        || edge_segment_is("tauri")
    {
        return Some("Reading Tauri docs");
    }
    // Rustdoc pages are titled `<item> - Rust` (docs.rs / std docs suffix).
    if last == "rust" {
        return Some("Reading Rust docs");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::ContextPrivacy;

    fn extract(
        profile_id: &str,
        exe_name: &str,
        window_title: &str,
        privacy: ContextPrivacy,
    ) -> Option<RichContext> {
        DevBrowsersExtractor.extract(&ContextInput {
            profile_id,
            exe_name,
            window_title,
            privacy,
        })
    }

    fn full(profile_id: &str, exe_name: &str, window_title: &str) -> Option<RichContext> {
        extract(profile_id, exe_name, window_title, ContextPrivacy::full())
    }

    fn privacy_from_mask(mask: u8) -> ContextPrivacy {
        ContextPrivacy {
            show_project_name: mask & 0b001 != 0,
            show_file_name: mask & 0b010 != 0,
            show_activity_detail: mask & 0b100 != 0,
        }
    }

    fn debug_of(ctx: &RichContext) -> String {
        format!("{ctx:?}")
    }

    #[test]
    fn id_and_matches_cover_all_six_browsers_case_insensitively() {
        let extractor = DevBrowsersExtractor;
        assert_eq!(extractor.id(), "dev-browsers");

        let pairs: [(&str, &str); 6] = [
            ("chrome", "chrome.exe"),
            ("zen-browser", "zen.exe"),
            ("microsoft-edge", "msedge.exe"),
            ("firefox", "firefox.exe"),
            ("brave", "brave.exe"),
            ("arc", "arc.exe"),
        ];
        for (profile_id, exe_name) in pairs {
            assert!(
                extractor.matches(profile_id, exe_name),
                "should match {profile_id} / {exe_name}"
            );
            assert!(
                extractor.matches(profile_id, ""),
                "profile alone should match {profile_id}"
            );
            assert!(
                extractor.matches("", exe_name),
                "exe alone should match {exe_name}"
            );
            assert!(
                extractor.matches(
                    &profile_id.to_ascii_uppercase(),
                    &exe_name.to_ascii_uppercase()
                ),
                "uppercase should match {profile_id} / {exe_name}"
            );
        }

        for (profile_id, exe_name) in [
            ("vscode", "Code.exe"),
            ("blender", "blender.exe"),
            ("unknown", "unknown.exe"),
            ("", ""),
            ("firefox2", "firefox.exe2"),
        ] {
            assert!(
                !extractor.matches(profile_id, exe_name),
                "should not match {profile_id} / {exe_name}"
            );
        }
    }

    #[test]
    fn strips_every_browser_suffix_and_edge_profile_and_more_pages() {
        let cases: [(&str, &str); 12] = [
            ("Tab - Google Chrome", "Tab"),
            ("Tab — Zen Browser", "Tab"),
            ("Tab - Zen Browser", "Tab"),
            ("Tab - Microsoft Edge", "Tab"),
            ("Tab — Mozilla Firefox", "Tab"),
            ("Tab - Mozilla Firefox", "Tab"),
            ("Tab - Brave", "Tab"),
            ("Tab - Arc", "Tab"),
            ("Tab and 4 more pages - Personal - Microsoft Edge", "Tab"),
            ("Tab - Profile 1 - Google Chrome", "Tab"),
            ("Tab - Google Chrome - Profile 1", "Tab"),
            ("Tab - Work - Microsoft Edge", "Tab"),
        ];
        for (raw, expected) in cases {
            assert_eq!(
                strip_browser_suffixes(&normalize_title(raw)),
                expected,
                "raw title: {raw}"
            );
        }

        // `normalize_title` removes Edge's zero-width space, after which the
        // plain `Microsoft Edge` suffix must strip cleanly too.
        let edge_zwsp = "Tab and 4 more pages - Personal - Microsoft\u{200B} Edge";
        assert_eq!(strip_browser_suffixes(&normalize_title(edge_zwsp)), "Tab");
    }

    #[test]
    fn github_titles_extract_slug_for_all_six_browsers() {
        let cases: [(&str, &str, &str); 8] = [
            ("chrome", "chrome.exe", "rust-lang/rust - Google Chrome"),
            ("zen-browser", "zen.exe", "rust-lang/rust — Zen Browser"),
            ("zen-browser", "zen.exe", "rust-lang/rust - Zen Browser"),
            (
                "microsoft-edge",
                "msedge.exe",
                "rust-lang/rust - Microsoft Edge",
            ),
            (
                "microsoft-edge",
                "msedge.exe",
                "rust-lang/rust - Microsoft\u{200B} Edge",
            ),
            (
                "microsoft-edge",
                "msedge.exe",
                "rust-lang/rust and 4 more pages - Personal - Microsoft\u{200B} Edge",
            ),
            ("firefox", "firefox.exe", "rust-lang/rust — Mozilla Firefox"),
            ("brave", "brave.exe", "rust-lang/rust - Brave"),
        ];
        for (profile_id, exe_name, title) in cases {
            let ctx = full(profile_id, exe_name, title)
                .unwrap_or_else(|| panic!("expected GitHub context for {title}"));
            assert_eq!(ctx.activity.as_deref(), Some("Browsing GitHub"), "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("github"), "{title}");
            assert_eq!(ctx.project.as_deref(), Some("rust-lang/rust"), "{title}");
            assert_eq!(ctx.details, None, "{title}");
            assert_eq!(ctx.state, None, "{title}");
            assert_eq!(ctx.file, None, "{title}");
            assert!(!ctx.is_dirty, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
        }

        let arc = full("arc", "arc.exe", "rust-lang/rust - Arc")
            .expect("Arc GitHub title should classify");
        assert_eq!(arc.project.as_deref(), Some("rust-lang/rust"));
    }

    #[test]
    fn github_patterns_extract_slug_without_leaking_titles() {
        let cases: [(&str, &str); 7] = [
            // GitHub - owner/repo
            ("GitHub - rust-lang/rust - Google Chrome", "rust-lang/rust"),
            // <tab> · owner/repo (PR-style title, no GitHub word)
            ("Fix parser bug · rust-lang/rust - Google Chrome", "rust-lang/rust"),
            // PR title · owner/repo · GitHub
            (
                "Fix parser: handle empty input · rust-lang/rust · GitHub - Google Chrome",
                "rust-lang/rust",
            ),
            // Pull requests / Issues list pages
            (
                "Pull requests · rust-lang/rust · GitHub - Google Chrome",
                "rust-lang/rust",
            ),
            (
                "Issues · rust-lang/rust · GitHub - Brave",
                "rust-lang/rust",
            ),
            // Issue page title must not leak either
            (
                "Parser crashes on empty input · rust-lang/rust · GitHub — Mozilla Firefox",
                "rust-lang/rust",
            ),
            // owner/repo: description
            (
                "rust-lang/rust: Empowering everyone to build reliable software · GitHub - Google Chrome",
                "rust-lang/rust",
            ),
        ];
        for (title, expected_slug) in cases {
            let ctx = full("chrome", "chrome.exe", title)
                .unwrap_or_else(|| panic!("expected GitHub context for {title}"));
            assert_eq!(ctx.activity.as_deref(), Some("Browsing GitHub"), "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("github"), "{title}");
            assert_eq!(ctx.project.as_deref(), Some(expected_slug), "{title}");
            assert_eq!(ctx.details, None, "{title}");
            assert_eq!(ctx.state, None, "{title}");
            assert_eq!(ctx.file, None, "{title}");
            let rendered = debug_of(&ctx);
            for leaked in [
                "Fix parser",
                "handle empty input",
                "Parser crashes",
                "Empowering everyone",
                "build reliable software",
            ] {
                assert!(
                    !rendered.contains(leaked),
                    "title fragment {leaked:?} leaked from {title}: {rendered}"
                );
            }
        }
    }

    #[test]
    fn github_invalid_or_unsafe_slugs_return_none_and_counts_never_leak() {
        for title in [
            // No slug at all (notifications page): count must not be emitted.
            "(4) Notifications · GitHub - Google Chrome",
            "GitHub - Google Chrome",
            // Malformed slugs rejected by sanitize_repo_slug.
            "not-a-repo · GitHub - Google Chrome",
            "a/b/c · GitHub - Google Chrome",
            "../evil · GitHub - Google Chrome",
            "rust-lang/ · GitHub - Google Chrome",
            "/rust · GitHub - Google Chrome",
            // Sensitive slug component rejected.
            "someowner/secret-thing · GitHub - Google Chrome",
            // Email-shaped owner rejected.
            "alice@example.com/repo · GitHub - Google Chrome",
        ] {
            assert_eq!(
                full("chrome", "chrome.exe", title),
                None,
                "expected None for {title}"
            );
        }
    }

    #[test]
    fn private_incognito_inprivate_and_tor_windows_always_return_none() {
        let cases: [(&str, &str, &str); 10] = [
            (
                "chrome",
                "chrome.exe",
                "rust-lang/rust: cool project - Incognito - Google Chrome",
            ),
            (
                "chrome",
                "chrome.exe",
                "Incognito - rust-lang/rust - Google Chrome",
            ),
            (
                "microsoft-edge",
                "msedge.exe",
                "rust-lang/rust - InPrivate - Microsoft Edge",
            ),
            (
                "microsoft-edge",
                "msedge.exe",
                "[InPrivate] rust-lang/rust - Microsoft Edge",
            ),
            (
                "firefox",
                "firefox.exe",
                "rust-lang/rust — Mozilla Firefox — Private Browsing",
            ),
            (
                "firefox",
                "firefox.exe",
                "Private Browsing - rust-lang/rust — Mozilla Firefox",
            ),
            ("brave", "brave.exe", "localhost:3000 - Incognito - Brave"),
            (
                "zen-browser",
                "zen.exe",
                "rust-lang/rust — Zen Browser — Private Window",
            ),
            (
                "brave",
                "brave.exe",
                "rust-lang/rust · GitHub - Tor Browser - Brave",
            ),
            (
                "firefox",
                "firefox.exe",
                "Tor Window - localhost:5173 — Mozilla Firefox",
            ),
        ];
        for (profile_id, exe_name, title) in cases {
            for mask in 0..8u8 {
                assert_eq!(
                    extract(profile_id, exe_name, title, privacy_from_mask(mask)),
                    None,
                    "private title must return None for every privacy combo: {title} mask={mask}"
                );
            }
        }

        // Token-aware matching: ordinary words containing "tor" as a
        // substring must not be rejected.
        let editor = full(
            "chrome",
            "chrome.exe",
            "rust-lang/rust: Editor guide · GitHub - Google Chrome",
        )
        .expect("non-private title containing 'Editor' should still classify");
        assert_eq!(editor.project.as_deref(), Some("rust-lang/rust"));
    }

    #[test]
    fn github_context_respects_every_privacy_combination() {
        let title = "Fix parser bug · rust-lang/rust · GitHub - Google Chrome";
        for mask in 0..8u8 {
            let privacy = privacy_from_mask(mask);
            let result = extract("chrome", "chrome.exe", title, privacy);
            if mask == 0 {
                assert_eq!(result, None, "strict privacy must return None");
                continue;
            }
            let ctx = result.unwrap_or_else(|| panic!("mask={mask} should classify"));
            assert_eq!(
                ctx.activity.as_deref(),
                Some("Browsing GitHub"),
                "mask={mask}"
            );
            assert_eq!(
                ctx.language_or_tag.as_deref(),
                Some("github"),
                "mask={mask}"
            );
            if privacy.show_project_name {
                assert_eq!(
                    ctx.project.as_deref(),
                    Some("rust-lang/rust"),
                    "mask={mask}"
                );
            } else {
                assert_eq!(ctx.project, None, "mask={mask}");
            }
            assert_eq!(ctx.details, None, "mask={mask}");
            assert_eq!(ctx.state, None, "{mask}");
            assert_eq!(ctx.file, None, "mask={mask}");
            assert!(
                !debug_of(&ctx).contains("Fix parser bug"),
                "PR title leaked for mask={mask}"
            );
        }
        assert_eq!(
            extract("chrome", "chrome.exe", title, ContextPrivacy::strict()),
            None
        );
    }

    #[test]
    fn localhost_titles_emit_port_only_and_never_paths_or_tokens() {
        let cases: [(&str, &str, &str, u16); 7] = [
            (
                "chrome",
                "chrome.exe",
                "localhost:3000 - Google Chrome",
                3000,
            ),
            (
                "chrome",
                "chrome.exe",
                "127.0.0.1:5173/dashboard?token=supersecrettokenvalue - Google Chrome",
                5173,
            ),
            ("brave", "brave.exe", "[::1]:8080 - Brave", 8080),
            (
                "firefox",
                "firefox.exe",
                "My App - localhost:3000 — Mozilla Firefox",
                3000,
            ),
            (
                "microsoft-edge",
                "msedge.exe",
                "https://localhost:4200/some/path?next=home - Microsoft Edge",
                4200,
            ),
            ("arc", "arc.exe", "localhost:1 - Arc", 1),
            (
                "zen-browser",
                "zen.exe",
                "localhost:65535 — Zen Browser",
                65535,
            ),
        ];
        for (profile_id, exe_name, title, port) in cases {
            let ctx = full(profile_id, exe_name, title)
                .unwrap_or_else(|| panic!("expected localhost context for {title}"));
            assert_eq!(
                ctx.activity.as_deref(),
                Some("Local development"),
                "{title}"
            );
            assert_eq!(ctx.language_or_tag.as_deref(), Some("localhost"), "{title}");
            assert_eq!(
                ctx.details.as_deref(),
                Some(format!("Localhost :{port}").as_str()),
                "{title}"
            );
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.state, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
            let rendered = debug_of(&ctx);
            for leaked in ["dashboard", "token", "supersecrettokenvalue", "some/path"] {
                assert!(
                    !rendered.contains(leaked),
                    "fragment {leaked:?} leaked from {title}: {rendered}"
                );
            }
        }
    }

    #[test]
    fn localhost_invalid_ports_and_lookalike_hosts_return_none() {
        for title in [
            "localhost:0 - Google Chrome",
            "localhost:65536 - Google Chrome",
            "localhost:99999 - Google Chrome",
            "localhost:abc - Google Chrome",
            "localhost: - Google Chrome",
            "localhost - Google Chrome",
            "evilocalhost:3000 - Google Chrome",
            "my.localhost:3000 - Google Chrome",
            "127.0.0.1 - Google Chrome",
            "[::1] - Google Chrome",
        ] {
            assert_eq!(
                full("chrome", "chrome.exe", title),
                None,
                "expected None for {title}"
            );
        }
    }

    #[test]
    fn localhost_context_respects_every_privacy_combination() {
        let title = "localhost:3000/admin?token=supersecrettokenvalue - Google Chrome";
        for mask in 0..8u8 {
            let privacy = privacy_from_mask(mask);
            let result = extract("chrome", "chrome.exe", title, privacy);
            if mask == 0 {
                assert_eq!(result, None, "strict privacy must return None");
                continue;
            }
            let ctx = result.unwrap_or_else(|| panic!("mask={mask} should classify"));
            assert_eq!(
                ctx.activity.as_deref(),
                Some("Local development"),
                "mask={mask}"
            );
            assert_eq!(
                ctx.language_or_tag.as_deref(),
                Some("localhost"),
                "mask={mask}"
            );
            if privacy.show_activity_detail {
                assert_eq!(
                    ctx.details.as_deref(),
                    Some("Localhost :3000"),
                    "mask={mask}"
                );
            } else {
                assert_eq!(ctx.details, None, "mask={mask}");
            }
            assert_eq!(ctx.project, None, "mask={mask}");
            assert_eq!(ctx.file, None, "mask={mask}");
            let rendered = debug_of(&ctx);
            assert!(
                !rendered.contains("admin"),
                "path leaked mask={mask}: {rendered}"
            );
            assert!(
                !rendered.contains("supersecrettokenvalue"),
                "token leaked mask={mask}: {rendered}"
            );
        }
    }

    #[test]
    fn docs_allowlist_emits_generic_labels_without_page_title_leakage() {
        let cases: [(&str, &str, &str, &str); 12] = [
            (
                "chrome",
                "chrome.exe",
                "Array.prototype.map() - JavaScript | MDN - Google Chrome",
                "Reading MDN docs",
            ),
            (
                "brave",
                "brave.exe",
                "MDN Web Docs - Array - Brave",
                "Reading MDN docs",
            ),
            (
                "chrome",
                "chrome.exe",
                "serde - docs.rs - Google Chrome",
                "Reading Rust docs",
            ),
            (
                "firefox",
                "firefox.exe",
                "Introduction - The Rust Programming Language — Mozilla Firefox",
                "Reading Rust docs",
            ),
            (
                "chrome",
                "chrome.exe",
                "doc.rust-lang.org/std - Google Chrome",
                "Reading Rust docs",
            ),
            (
                "microsoft-edge",
                "msedge.exe",
                "Basic Types - TypeScript - Microsoft Edge",
                "Reading TypeScript docs",
            ),
            (
                "firefox",
                "firefox.exe",
                "Quick Start - React — Mozilla Firefox",
                "Reading React docs",
            ),
            (
                "arc",
                "arc.exe",
                "Introduction - Tauri - Arc",
                "Reading Tauri docs",
            ),
            (
                "chrome",
                "chrome.exe",
                "serde - crates.io - Google Chrome",
                "Reading developer docs",
            ),
            (
                "brave",
                "brave.exe",
                "react - npm - Brave",
                "Reading developer docs",
            ),
            (
                "zen-browser",
                "zen.exe",
                "Tutorial - Python Docs — Zen Browser",
                "Reading Python docs",
            ),
            (
                "chrome",
                "chrome.exe",
                "How do I fix a borrow checker error? - Stack Overflow - Google Chrome",
                "Reading developer docs",
            ),
        ];
        for (profile_id, exe_name, title, expected_label) in cases {
            let ctx = full(profile_id, exe_name, title)
                .unwrap_or_else(|| panic!("expected docs context for {title}"));
            assert_eq!(ctx.activity.as_deref(), Some(expected_label), "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("docs"), "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
            // Even with full privacy, docs pages never emit a project, file,
            // detail, or state taken from the page title.
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.details, None, "{title}");
            assert_eq!(ctx.state, None, "{title}");
            let rendered = debug_of(&ctx);
            for leaked in [
                "Array.prototype.map",
                "borrow checker error",
                "Basic Types",
                "Quick Start",
                "Tutorial",
            ] {
                assert!(
                    !rendered.contains(leaked),
                    "page fragment {leaked:?} leaked from {title}: {rendered}"
                );
            }
        }
    }

    #[test]
    fn docs_label_requires_show_activity_detail_in_every_combination() {
        let title = "Array.prototype.map() - JavaScript | MDN - Google Chrome";
        for mask in 0..8u8 {
            let privacy = privacy_from_mask(mask);
            let result = extract("chrome", "chrome.exe", title, privacy);
            if privacy.show_activity_detail {
                let ctx = result.unwrap_or_else(|| panic!("mask={mask} should classify"));
                assert_eq!(
                    ctx.activity.as_deref(),
                    Some("Reading MDN docs"),
                    "mask={mask}"
                );
                assert_eq!(ctx.language_or_tag.as_deref(), Some("docs"), "mask={mask}");
                assert_eq!(ctx.project, None, "mask={mask}");
            } else {
                assert_eq!(
                    result, None,
                    "docs without activity detail must return None, mask={mask}"
                );
            }
        }
    }

    #[test]
    fn generic_personal_and_unknown_tabs_return_none() {
        let cases: [(&str, &str, &str); 17] = [
            (
                "chrome",
                "chrome.exe",
                "Sign in - Chase Bank - Google Chrome",
            ),
            (
                "microsoft-edge",
                "msedge.exe",
                "Account Overview - Wells Fargo - Microsoft Edge",
            ),
            ("chrome", "chrome.exe", "Inbox (2) - Gmail - Google Chrome"),
            (
                "microsoft-edge",
                "msedge.exe",
                "Mail - Outlook - Microsoft Edge",
            ),
            (
                "chrome",
                "chrome.exe",
                "Never gonna give you up - YouTube - Google Chrome",
            ),
            (
                "firefox",
                "firefox.exe",
                "r/rust discussion - Reddit — Mozilla Firefox",
            ),
            ("chrome", "chrome.exe", "Home - X - Google Chrome"),
            ("chrome", "chrome.exe", "Discord - Web - Google Chrome"),
            ("chrome", "chrome.exe", "New chat - ChatGPT - Google Chrome"),
            ("brave", "brave.exe", "My Notes - Notion - Brave"),
            (
                "chrome",
                "chrome.exe",
                "rust borrow checker - Google Search - Google Chrome",
            ),
            ("chrome", "chrome.exe", "New Tab - Google Chrome"),
            ("firefox", "firefox.exe", "New tab — Mozilla Firefox"),
            (
                "brave",
                "brave.exe",
                "Interesting article about cooking - Brave",
            ),
            ("arc", "arc.exe", "Travel guide to Kyoto - Arc"),
            ("zen-browser", "zen.exe", "Untitled — Zen Browser"),
            // A hostname/path URL-as-title is not a GitHub owner/repo slug.
            (
                "chrome",
                "chrome.exe",
                "example.com/some-article - Google Chrome",
            ),
        ];
        for (profile_id, exe_name, title) in cases {
            assert_eq!(
                full(profile_id, exe_name, title),
                None,
                "generic tab must return None (caller stays L1): {title}"
            );
        }

        for title in ["", "   ", "Google Chrome"] {
            assert_eq!(
                full("chrome", "chrome.exe", title),
                None,
                "empty/bare title must return None: {title:?}"
            );
        }
    }

    #[test]
    fn non_browser_profiles_return_none_even_for_allowlisted_titles() {
        for (profile_id, exe_name) in [("vscode", "Code.exe"), ("blender", "blender.exe")] {
            assert_eq!(
                full(profile_id, exe_name, "rust-lang/rust - Google Chrome"),
                None,
                "{profile_id} must not be handled by dev browsers"
            );
            assert_eq!(
                full(profile_id, exe_name, "localhost:3000 - Google Chrome"),
                None,
                "{profile_id} must not be handled by dev browsers"
            );
        }
    }

    #[test]
    fn strict_privacy_returns_none_for_every_allowlisted_category() {
        for title in [
            "rust-lang/rust · GitHub - Google Chrome",
            "localhost:3000 - Google Chrome",
            "Array() - JavaScript | MDN - Google Chrome",
        ] {
            assert_eq!(
                extract("chrome", "chrome.exe", title, ContextPrivacy::strict()),
                None,
                "strict must return None: {title}"
            );
            assert_eq!(
                extract("chrome", "chrome.exe", title, ContextPrivacy::default()),
                None,
                "default (strict) must return None: {title}"
            );
        }
    }
}
