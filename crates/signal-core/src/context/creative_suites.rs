//! Creative suites rich context extractor (Figma, Photoshop, Illustrator,
//! Premiere Pro, After Effects, DaVinci Resolve).
//!
//! Pure title parsers: they recognize only the documented Windows title
//! formats for each application, strip zoom/version/path metadata, and emit
//! at most a sanitized document basename or project stem. Full paths,
//! sensitive filenames, emails, and token-shaped names never reach a
//! [`RichContext`](super::RichContext); a title that cannot be sanitized
//! falls back to a generic, profile-derived activity label (or `None`).

use crate::context::{
    finalize_context, normalize_title, safe_basename, sanitize_project_name, ContextExtractor,
    ContextInput, ContextPrivacy, RichContext,
};
use crate::model::CapabilityLevel;

#[derive(Clone, Copy, Debug, Default)]
pub struct CreativeSuitesExtractor;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CreativeApp {
    Figma,
    Photoshop,
    Illustrator,
    PremierePro,
    AfterEffects,
    DavinciResolve,
}

const ALL_APPS: &[CreativeApp] = &[
    CreativeApp::Figma,
    CreativeApp::Photoshop,
    CreativeApp::Illustrator,
    CreativeApp::PremierePro,
    CreativeApp::AfterEffects,
    CreativeApp::DavinciResolve,
];

impl CreativeApp {
    const fn slug(self) -> &'static str {
        match self {
            CreativeApp::Figma => "figma",
            CreativeApp::Photoshop => "photoshop",
            CreativeApp::Illustrator => "illustrator",
            CreativeApp::PremierePro => "premiere-pro",
            CreativeApp::AfterEffects => "after-effects",
            CreativeApp::DavinciResolve => "davinci-resolve",
        }
    }

    /// Full executable basenames plus bare stems (no `.exe`), matched
    /// case-insensitively.
    const fn exe_names(self) -> &'static [&'static str] {
        match self {
            CreativeApp::Figma => &["Figma.exe", "Figma"],
            CreativeApp::Photoshop => &["Photoshop.exe", "Photoshop"],
            CreativeApp::Illustrator => &["Illustrator.exe", "Illustrator"],
            CreativeApp::PremierePro => &["Adobe Premiere Pro.exe", "Adobe Premiere Pro"],
            CreativeApp::AfterEffects => &["AfterFX.exe", "AfterFX"],
            CreativeApp::DavinciResolve => &["Resolve.exe", "Resolve"],
        }
    }

    const fn generic_activity(self) -> &'static str {
        match self {
            CreativeApp::Figma => "Designing in Figma",
            CreativeApp::Photoshop => "Editing images",
            CreativeApp::Illustrator => "Designing in Illustrator",
            CreativeApp::PremierePro => "Video editing in Premiere Pro",
            CreativeApp::AfterEffects => "Motion graphics in After Effects",
            CreativeApp::DavinciResolve => "Video editing in DaVinci Resolve",
        }
    }
}

/// Identify the creative application for an input, preferring the profile id
/// and falling back to the executable name. Matching is case-insensitive.
fn app_for_input(profile_id: &str, exe_name: &str) -> Option<CreativeApp> {
    let profile_id = profile_id.trim();
    if !profile_id.is_empty() {
        for app in ALL_APPS {
            if profile_id.eq_ignore_ascii_case(app.slug()) {
                return Some(*app);
            }
        }
    }
    let exe_name = exe_name.trim();
    if !exe_name.is_empty() {
        for app in ALL_APPS {
            if app
                .exe_names()
                .iter()
                .any(|name| exe_name.eq_ignore_ascii_case(name))
            {
                return Some(*app);
            }
        }
    }
    None
}

/// Parsed title parts before privacy gating. `project`/`file` are already
/// sanitized (or `None` when the raw candidate was unsafe).
struct Parsed {
    project: Option<String>,
    file: Option<String>,
    dirty: bool,
    activity: &'static str,
}

fn generic(app: CreativeApp) -> Parsed {
    Parsed {
        project: None,
        file: None,
        dirty: false,
        activity: app.generic_activity(),
    }
}

fn document(app: CreativeApp, dirty: bool) -> Parsed {
    let mut parsed = generic(app);
    parsed.dirty = dirty;
    parsed
}

impl ContextExtractor for CreativeSuitesExtractor {
    fn id(&self) -> &'static str {
        "creative-suites"
    }

    fn matches(&self, profile_id: &str, exe_name: &str) -> bool {
        app_for_input(profile_id, exe_name).is_some()
    }

    fn extract(&self, input: &ContextInput<'_>) -> Option<RichContext> {
        if input.privacy == ContextPrivacy::strict() {
            return None;
        }
        let app = app_for_input(input.profile_id, input.exe_name)?;
        let title = normalize_title(input.window_title);
        if title.is_empty() {
            return None;
        }
        let parsed = match app {
            CreativeApp::Figma => parse_figma(&title),
            CreativeApp::Photoshop => parse_zoom_document(&title, CreativeApp::Photoshop),
            CreativeApp::Illustrator => parse_zoom_document(&title, CreativeApp::Illustrator),
            CreativeApp::PremierePro => parse_adobe_video(
                &title,
                CreativeApp::PremierePro,
                &["adobe premiere pro", "premiere pro"],
                ".prproj",
            ),
            CreativeApp::AfterEffects => parse_adobe_video(
                &title,
                CreativeApp::AfterEffects,
                &["adobe after effects", "after effects"],
                ".aep",
            ),
            CreativeApp::DavinciResolve => parse_resolve(&title),
        };
        build_context(app, input.privacy, parsed)
    }
}

/// Apply `ContextPrivacy` gating and the final defense-in-depth pass.
///
/// `project` is governed by `show_project_name`, `file` by
/// `show_file_name`, and the generic activity label, neutral states such as
/// DaVinci's Project Manager, and the dirty flag by `show_activity_detail`.
/// Capability is `L2` only when a document/project is actually emitted.
fn build_context(app: CreativeApp, privacy: ContextPrivacy, parsed: Parsed) -> Option<RichContext> {
    let project = if privacy.show_project_name {
        parsed.project
    } else {
        None
    };
    let file = if privacy.show_file_name {
        parsed.file
    } else {
        None
    };
    let has_document = project.is_some() || file.is_some();

    let details = match (&file, &project) {
        (Some(file), _) => Some(format!("Editing {file}")),
        (None, Some(project)) => Some(format!("Working on {project}")),
        (None, None) => None,
    };
    let state = match (&project, &file) {
        (Some(project), Some(_)) => Some(format!("Project: {project}")),
        _ => None,
    };
    let activity = if privacy.show_activity_detail {
        Some(parsed.activity.to_string())
    } else {
        None
    };

    finalize_context(RichContext {
        details,
        state,
        project,
        file,
        activity,
        language_or_tag: Some(app.slug().to_string()),
        is_dirty: parsed.dirty && privacy.show_activity_detail,
        capability: if has_document {
            CapabilityLevel::L2
        } else {
            CapabilityLevel::L1
        },
    })
}

// ---------------------------------------------------------------------------
// Small ASCII-safe helpers (all prefixes/suffixes tested here are ASCII, so
// slicing via `get` can never panic on a non-boundary).
// ---------------------------------------------------------------------------

fn strip_prefix_ci<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let head = value.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &value[prefix.len()..])
}

fn ends_with_ci(value: &str, suffix: &str) -> bool {
    value.len() >= suffix.len()
        && value
            .get(value.len() - suffix.len()..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix))
}

fn strip_trailing_star(value: &str) -> (&str, bool) {
    let trimmed = value.trim_end();
    match trimmed.strip_suffix('*') {
        Some(rest) => (rest.trim_end(), true),
        None => (trimmed, false),
    }
}

const DASH_SEPARATORS: &[&str] = &[" - ", " \u{2013} ", " \u{2014} "];

/// Byte range `(start, end)` of the earliest `" <dash> "` separator.
fn find_dash_separator(value: &str) -> Option<(usize, usize)> {
    DASH_SEPARATORS
        .iter()
        .filter_map(|sep| value.find(sep).map(|start| (start, start + sep.len())))
        .min_by_key(|&(start, _)| start)
}

fn strip_leading_dash(value: &str) -> Option<&str> {
    let trimmed = value.trim_start();
    let first = trimmed.chars().next()?;
    matches!(first, '-' | '\u{2013}' | '\u{2014}').then(|| trimmed[first.len_utf8()..].trim_start())
}

fn token_shaped_piece(piece: &str) -> bool {
    if piece.starts_with("mfa.") && piece.len() >= 80 {
        return true;
    }
    let parts: Vec<&str> = piece.split('.').collect();
    parts.len() == 3
        && parts[0].chars().count() >= 20
        && parts[1].chars().count() >= 6
        && parts[2].chars().count() >= 20
        && parts.iter().all(|part| {
            part.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
}

/// Detect a Discord-token-shaped value even when a file extension follows it
/// (`<token>.psd`): `safe_basename` truncates to 64 chars, which would
/// otherwise cut a long token down to a still-sensitive 64-char prefix
/// before the shared helpers' exact-shape checks can see it.
fn looks_token_shaped(value: &str) -> bool {
    let value = value
        .trim()
        .trim_matches(['"', '\'', ',', ';', '(', ')', '[', ']']);
    if token_shaped_piece(value) {
        return true;
    }
    value
        .rfind('.')
        .is_some_and(|dot| dot > 0 && token_shaped_piece(&value[..dot]))
}

fn raw_basename(value: &str) -> &str {
    let trimmed = value.trim().trim_matches(['"', '\'']);
    trimmed
        .rsplit(['\\', '/'])
        .find(|part| !part.trim().is_empty())
        .unwrap_or(trimmed)
        .trim()
}

fn safe_file(raw: &str) -> Option<String> {
    if looks_token_shaped(raw_basename(raw)) {
        None
    } else {
        safe_basename(raw)
    }
}

fn is_version_token(token: &str) -> bool {
    !token.is_empty()
        && token.chars().any(|c| c.is_ascii_digit())
        && token.chars().all(|c| c.is_ascii_digit() || c == '.')
}

fn is_neutral_page(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "" | "home"
            | "welcome"
            | "splash"
            | "loading"
            | "recents"
            | "recent"
            | "recent files"
            | "drafts"
            | "draft"
            | "community"
            | "favorites"
            | "figma"
            | "figjam"
            | "project manager"
    )
}

// ---------------------------------------------------------------------------
// Figma: `<Document> – Figma`, `<Document> - Figma`, `<Document> – FigJam`.
// ---------------------------------------------------------------------------

fn parse_figma(title: &str) -> Parsed {
    let app = CreativeApp::Figma;
    for (suffix, is_figjam) in [("figma", false), ("figjam", true)] {
        if !ends_with_ci(title, suffix) {
            continue;
        }
        let Some(before) = title.get(..title.len() - suffix.len()) else {
            continue;
        };
        let before = before.trim_end();
        let Some(last) = before.chars().last() else {
            continue;
        };
        if !matches!(last, '-' | '\u{2013}' | '\u{2014}') {
            continue;
        }
        let Some(document) = before.get(..before.len() - last.len_utf8()) else {
            continue;
        };
        let document = document.trim();
        let mut parsed = generic(app);
        if is_figjam {
            parsed.activity = "Collaborating in FigJam";
        }
        if document.is_empty() || is_neutral_page(document) {
            return parsed;
        }
        // The document name is a project-like design file name (no extension
        // or path), so it is gated by `show_project_name` and must pass
        // `sanitize_project_name`, which rejects paths and sensitive text.
        parsed.project = sanitize_project_name(document);
        return parsed;
    }
    // Bare `Figma` / `FigJam`, neutral pages without a suffix, and every
    // other shape: safe generic activity only, never an invented document.
    let mut parsed = generic(app);
    if title.eq_ignore_ascii_case("figjam") {
        parsed.activity = "Collaborating in FigJam";
    }
    parsed
}

// ---------------------------------------------------------------------------
// Photoshop / Illustrator: `<doc> @ <zoom>% (<mode>)`, optional trailing `*`.
// ---------------------------------------------------------------------------

fn home_prefixes(app: CreativeApp) -> &'static [&'static str] {
    match app {
        CreativeApp::Photoshop => &["adobe photoshop", "photoshop"],
        CreativeApp::Illustrator => &["adobe illustrator", "illustrator"],
        _ => &[],
    }
}

/// True for home/splash titles such as `Adobe Photoshop 2025`,
/// `Adobe Illustrator`, or `Adobe Photoshop 2025 - Home`.
fn is_adobe_home_title(title: &str, prefixes: &[&str]) -> bool {
    for prefix in prefixes {
        let Some(rest) = strip_prefix_ci(title, prefix) else {
            continue;
        };
        let rest = rest.trim();
        if rest.is_empty() || is_neutral_page(rest) {
            return true;
        }
        if let Some(tail) = strip_leading_dash(rest) {
            return is_neutral_page(tail);
        }
        let Some(token) = rest.split_whitespace().next() else {
            return true;
        };
        if !is_version_token(token) {
            return false;
        }
        let Some(after_version) = rest.get(token.len()..) else {
            return false;
        };
        let after_version = after_version.trim();
        if after_version.is_empty() || is_neutral_page(after_version) {
            return true;
        }
        if let Some(tail) = strip_leading_dash(after_version) {
            return is_neutral_page(tail);
        }
        return false;
    }
    false
}

/// Document part before the first `@ <number>%` zoom marker, if present.
fn zoom_document_part(value: &str) -> Option<&str> {
    for (index, ch) in value.char_indices() {
        if ch != '@' {
            continue;
        }
        let after = value[index + 1..].trim_start_matches(' ');
        let int_len = after.bytes().take_while(|b| b.is_ascii_digit()).count();
        if int_len == 0 {
            continue;
        }
        let mut pos = int_len;
        if after.get(pos..).is_some_and(|rest| rest.starts_with('.')) {
            let frac_len = after[pos + 1..]
                .bytes()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if frac_len == 0 {
                continue;
            }
            pos += 1 + frac_len;
        }
        if after.get(pos..).is_some_and(|rest| rest.starts_with('%')) {
            return Some(value[..index].trim_end());
        }
    }
    None
}

fn looks_like_bare_document(value: &str, prefixes: &[&str]) -> bool {
    if value.is_empty() || is_neutral_page(value) {
        return false;
    }
    if prefixes
        .iter()
        .any(|prefix| strip_prefix_ci(value, prefix).is_some())
    {
        return false;
    }
    if value.to_ascii_lowercase().starts_with("untitled") {
        return true;
    }
    let Some(dot) = value.rfind('.') else {
        return false;
    };
    let (stem, extension) = (&value[..dot], &value[dot + 1..]);
    !stem.trim().is_empty()
        && !extension.is_empty()
        && extension.len() <= 10
        && extension.chars().all(|c| c.is_ascii_alphanumeric())
}

fn parse_zoom_document(title: &str, app: CreativeApp) -> Parsed {
    let prefixes = home_prefixes(app);
    let (without_star, dirty) = strip_trailing_star(title);
    let without_star = without_star.trim_end();

    if is_adobe_home_title(without_star, prefixes) {
        return generic(app);
    }

    if let Some(document_part) = zoom_document_part(without_star) {
        let mut parsed = Parsed {
            dirty,
            ..generic(app)
        };
        if !document_part.is_empty() && !is_adobe_home_title(document_part, prefixes) {
            // `safe_file`/`safe_basename` handle a full Windows/UNC path by
            // keeping only the final component, and reject sensitive names.
            parsed.file = safe_file(document_part);
        }
        return parsed;
    }

    if looks_like_bare_document(without_star, prefixes) {
        let mut parsed = document(app, dirty);
        parsed.file = safe_file(without_star);
        return parsed;
    }

    generic(app)
}

// ---------------------------------------------------------------------------
// Premiere Pro / After Effects:
// `Adobe Premiere Pro 2025 - C:\path\edit.prproj *` (any year/version).
// ---------------------------------------------------------------------------

fn clean_project_stem(basename: &str, extension: &str) -> Option<String> {
    let stem: &str = if ends_with_ci(basename, extension) {
        basename.get(..basename.len() - extension.len())?
    } else if let Some(dot) = basename.rfind('.') {
        if dot == 0 {
            return None;
        }
        basename.get(..dot)?
    } else {
        basename
    };
    sanitize_project_name(stem)
}

fn parse_adobe_video(title: &str, app: CreativeApp, prefixes: &[&str], extension: &str) -> Parsed {
    for prefix in prefixes {
        let Some(rest) = strip_prefix_ci(title, prefix) else {
            continue;
        };
        let Some((_, separator_end)) = find_dash_separator(rest) else {
            // App name plus optional version only: home screen.
            return generic(app);
        };
        let raw_path = rest[separator_end..].trim();
        if raw_path.is_empty() {
            return generic(app);
        }
        let (path, dirty) = strip_trailing_star(raw_path);
        let path = path.trim();
        let mut parsed = document(app, dirty);
        if let Some(file) = safe_file(path) {
            parsed.project = clean_project_stem(&file, extension);
            parsed.file = Some(file);
        }
        return parsed;
    }
    generic(app)
}

// ---------------------------------------------------------------------------
// DaVinci Resolve: `DaVinci Resolve [Studio] - <Project Name>`.
// ---------------------------------------------------------------------------

fn parse_resolve(title: &str) -> Parsed {
    let app = CreativeApp::DavinciResolve;
    if title.eq_ignore_ascii_case("project manager") {
        let mut parsed = generic(app);
        parsed.activity = "Project Manager";
        return parsed;
    }
    for prefix in ["davinci resolve studio", "davinci resolve"] {
        let Some(rest) = strip_prefix_ci(title, prefix) else {
            continue;
        };
        let Some((_, separator_end)) = find_dash_separator(rest) else {
            return generic(app);
        };
        let project_raw = rest[separator_end..].trim();
        let mut parsed = generic(app);
        if project_raw.is_empty() || project_raw.eq_ignore_ascii_case("project manager") {
            parsed.activity = "Project Manager";
            return parsed;
        }
        parsed.project = sanitize_project_name(project_raw);
        return parsed;
    }
    generic(app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{ContextExtractor, ContextInput, ContextPrivacy};

    const EXTRACTOR: CreativeSuitesExtractor = CreativeSuitesExtractor;

    fn full() -> ContextPrivacy {
        ContextPrivacy::full()
    }

    fn only_project() -> ContextPrivacy {
        ContextPrivacy {
            show_project_name: true,
            show_file_name: false,
            show_activity_detail: false,
        }
    }

    fn only_file() -> ContextPrivacy {
        ContextPrivacy {
            show_project_name: false,
            show_file_name: true,
            show_activity_detail: false,
        }
    }

    fn only_activity() -> ContextPrivacy {
        ContextPrivacy {
            show_project_name: false,
            show_file_name: false,
            show_activity_detail: true,
        }
    }

    fn input<'a>(
        profile_id: &'a str,
        exe_name: &'a str,
        title: &'a str,
        privacy: ContextPrivacy,
    ) -> ContextInput<'a> {
        ContextInput {
            profile_id,
            exe_name,
            window_title: title,
            privacy,
        }
    }

    fn extract(profile_id: &str, exe_name: &str, title: &str) -> Option<RichContext> {
        EXTRACTOR.extract(&input(profile_id, exe_name, title, full()))
    }

    fn extract_with(
        profile_id: &str,
        exe_name: &str,
        title: &str,
        privacy: ContextPrivacy,
    ) -> Option<RichContext> {
        EXTRACTOR.extract(&input(profile_id, exe_name, title, privacy))
    }

    /// Every emitted text field joined, for leak assertions.
    fn emitted(ctx: &RichContext) -> String {
        [
            ctx.details.as_deref(),
            ctx.state.as_deref(),
            ctx.project.as_deref(),
            ctx.file.as_deref(),
            ctx.activity.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" | ")
    }

    #[test]
    fn extractor_id_and_matching_cover_all_six_apps_case_insensitively() {
        assert_eq!(EXTRACTOR.id(), "creative-suites");
        for (profile, exe) in [
            ("figma", "Figma.exe"),
            ("FIGMA", "figma.EXE"),
            ("photoshop", "Photoshop.exe"),
            ("Photoshop", "PHOTOSHOP.EXE"),
            ("illustrator", "Illustrator.exe"),
            ("ILLUSTRATOR", "illustrator.exe"),
            ("premiere-pro", "Adobe Premiere Pro.exe"),
            ("Premiere-Pro", "adobe premiere pro.EXE"),
            ("after-effects", "AfterFX.exe"),
            ("After-Effects", "afterfx.exe"),
            ("davinci-resolve", "Resolve.exe"),
            ("DaVinci-Resolve", "resolve.EXE"),
        ] {
            assert!(EXTRACTOR.matches(profile, exe), "{profile}/{exe}");
            assert!(EXTRACTOR.matches(profile, ""), "profile only: {profile}");
            assert!(EXTRACTOR.matches("", exe), "exe only: {exe}");
            assert!(EXTRACTOR.matches(profile, "unrelated.exe"), "{profile}");
        }
        // Bare stems are accepted as well.
        assert!(EXTRACTOR.matches("", "Figma"));
        assert!(EXTRACTOR.matches("", "Adobe Premiere Pro"));
        assert!(EXTRACTOR.matches("", "AfterFX"));
        assert!(EXTRACTOR.matches("", "Resolve"));
    }

    #[test]
    fn non_matching_apps_never_match_or_extract() {
        for (profile, exe) in [
            ("vscode", "Code.exe"),
            ("blender", "blender.exe"),
            ("", "NotFigma.exe"),
            ("figma-clone", "Figma.exe.backup"),
            ("", ""),
            ("unknown", "unknown.exe"),
        ] {
            assert!(!EXTRACTOR.matches(profile, exe), "{profile}/{exe}");
            assert_eq!(
                extract(profile, exe, "Secret Doc \u{2013} Figma"),
                None,
                "{profile}/{exe}"
            );
        }
        // A known title does not rescue a non-matching profile/exe pair.
        assert_eq!(
            extract("vscode", "Code.exe", "poster.psd @ 100% (RGB/8)"),
            None
        );
        assert_eq!(extract("vscode", "Code.exe", "Doc \u{2013} Figma"), None);
    }

    #[test]
    fn empty_and_whitespace_titles_yield_none() {
        for title in ["", "   ", "\u{200B}", "\n\t"] {
            assert_eq!(extract("figma", "Figma.exe", title), None, "{title:?}");
            assert_eq!(extract("photoshop", "Photoshop.exe", title), None);
        }
    }

    // -- Figma -------------------------------------------------------------

    #[test]
    fn figma_documents_with_en_hyphen_and_em_dashes() {
        for title in [
            "Website Redesign \u{2013} Figma",
            "Website Redesign - Figma",
            "Website Redesign \u{2014} Figma",
            "Website Redesign \u{2013} figma",
        ] {
            let ctx = extract("figma", "Figma.exe", title).unwrap_or_else(|| panic!("{title}"));
            assert_eq!(ctx.project.as_deref(), Some("Website Redesign"), "{title}");
            assert_eq!(ctx.file, None);
            assert_eq!(ctx.language_or_tag.as_deref(), Some("figma"));
            assert_eq!(ctx.capability, CapabilityLevel::L2);
            assert!(!ctx.is_dirty);
            assert_eq!(ctx.activity.as_deref(), Some("Designing in Figma"));
        }
    }

    #[test]
    fn figma_figjam_and_dash_inside_document_name() {
        let ctx = extract("figma", "Figma.exe", "Roadmap \u{2013} FigJam").unwrap();
        assert_eq!(ctx.project.as_deref(), Some("Roadmap"));
        assert_eq!(ctx.activity.as_deref(), Some("Collaborating in FigJam"));
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        let ctx = extract("figma", "Figma.exe", "My \u{2013} Design - Figma").unwrap();
        assert_eq!(ctx.project.as_deref(), Some("My \u{2013} Design"));
    }

    #[test]
    fn figma_bare_recents_and_drafts_are_generic_without_fabricated_document() {
        for title in [
            "Figma",
            "figma",
            "Recents \u{2013} Figma",
            "Drafts \u{2013} Figma",
            "Home \u{2013} Figma",
            "FigJam",
        ] {
            let ctx = extract("figma", "Figma.exe", title).unwrap_or_else(|| panic!("{title}"));
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("figma"));
            assert!(ctx.activity.is_some(), "{title}");
            assert!(!emitted(&ctx).contains("Recents"));
            assert!(!emitted(&ctx).contains("Drafts"));
        }
    }

    #[test]
    fn figma_privacy_modes_gate_document_and_activity() {
        let title = "Website Redesign \u{2013} Figma";

        assert_eq!(
            extract_with("figma", "Figma.exe", title, ContextPrivacy::strict()),
            None
        );
        assert_eq!(
            extract_with("figma", "Figma.exe", title, ContextPrivacy::default()),
            None
        );

        let ctx = extract_with("figma", "Figma.exe", title, only_project()).unwrap();
        assert_eq!(ctx.project.as_deref(), Some("Website Redesign"));
        assert_eq!(ctx.activity, None);
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        // The Figma document is project-gated: file-only reveals nothing.
        assert_eq!(extract_with("figma", "Figma.exe", title, only_file()), None);

        let ctx = extract_with("figma", "Figma.exe", title, only_activity()).unwrap();
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.capability, CapabilityLevel::L1);
        assert!(!emitted(&ctx).contains("Website Redesign"));
    }

    #[test]
    fn figma_sensitive_document_names_fall_back_without_leaking() {
        for (title, needle) in [
            ("alice@example.com \u{2013} Figma", "alice@example.com"),
            ("my_password_plan \u{2013} Figma", "my_password_plan"),
            (r"C:\Users\alice\Doc \u{2013} Figma", "alice"),
        ] {
            let ctx = extract("figma", "Figma.exe", title).unwrap();
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
            assert!(
                !emitted(&ctx).contains(needle),
                "{title} -> {}",
                emitted(&ctx)
            );
        }
        let token = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        let title = format!("{token} \u{2013} Figma");
        let ctx = extract("figma", "Figma.exe", &title).unwrap();
        assert_eq!(ctx.project, None);
        assert!(!emitted(&ctx).contains("abcdefghijklmnopqrstuvwx"));
    }

    // -- Photoshop ---------------------------------------------------------

    #[test]
    fn photoshop_dirty_clean_and_zoom_stripping() {
        let cases = [
            ("poster.psd @ 100% (RGB/8)*", "poster.psd", true),
            ("poster.psd @ 100% (RGB/8)", "poster.psd", false),
            ("art.png @ 66.7% (Layer 1, CMYK/8 #) *", "art.png", true),
            (
                "My Poster.final.psd @ 12.5% (RGB/8) *",
                "My Poster.final.psd",
                true,
            ),
            ("scan.tif @ 200% (Grayscale/8)", "scan.tif", false),
        ];
        for (title, file, dirty) in cases {
            let ctx =
                extract("photoshop", "Photoshop.exe", title).unwrap_or_else(|| panic!("{title}"));
            assert_eq!(ctx.file.as_deref(), Some(file), "{title}");
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.is_dirty, dirty, "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("photoshop"));
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
            let text = emitted(&ctx);
            assert!(!text.contains('@'), "{title} -> {text}");
            assert!(!text.contains("RGB"), "{title} -> {text}");
            assert!(!text.contains("100%"), "{title} -> {text}");
            assert!(!text.contains("CMYK"), "{title} -> {text}");
        }
    }

    #[test]
    fn photoshop_home_screens_have_no_document() {
        for title in [
            "Adobe Photoshop 2025",
            "Adobe Photoshop",
            "Adobe Photoshop 2024",
            "Adobe Photoshop 2025.3",
        ] {
            let ctx =
                extract("photoshop", "Photoshop.exe", title).unwrap_or_else(|| panic!("{title}"));
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.project, None, "{title}");
            assert!(!ctx.is_dirty, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
            assert_eq!(ctx.activity.as_deref(), Some("Editing images"));
        }
    }

    #[test]
    fn photoshop_nested_paths_keep_only_basename_and_never_leak_directories() {
        for (title, file) in [
            (
                r"C:\Users\alice\Projects\poster.psd @ 100% (RGB/8)*",
                "poster.psd",
            ),
            (
                "C:/Users/alice/My Projects/art.png @ 66.7% (RGB/8)",
                "art.png",
            ),
            (
                r"\\server\share\deep\nested\hero.psd @ 100% (RGB/8) *",
                "hero.psd",
            ),
        ] {
            let ctx = extract("photoshop", "Photoshop.exe", title).unwrap();
            assert_eq!(ctx.file.as_deref(), Some(file), "{title}");
            let text = emitted(&ctx);
            for leaked in [
                "alice", "Users", "Projects", "server", "share", r"C:\", "//",
            ] {
                assert!(!text.contains(leaked), "{title} leaked {leaked}: {text}");
            }
        }
    }

    #[test]
    fn photoshop_sensitive_and_pii_document_names_are_dropped() {
        for title in [
            "secret_password.psd @ 100% (RGB/8)",
            "alice@example.com.psd @ 100% (RGB/8)",
            ".env @ 100% (RGB/8)",
            "server.pem @ 100% (RGB/8) *",
        ] {
            let ctx = extract("photoshop", "Photoshop.exe", title).unwrap();
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
            let text = emitted(&ctx);
            assert!(!text.contains("alice"), "{title} -> {text}");
            assert!(!text.contains("secret_password"), "{title} -> {text}");
        }
        let token = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        let title = format!("{token}.psd @ 100% (RGB/8)");
        let ctx = extract("photoshop", "Photoshop.exe", &title).unwrap();
        assert_eq!(ctx.file, None);
        assert!(!emitted(&ctx).contains("abcdefghijklmnopqrstuvwx"));
    }

    #[test]
    fn photoshop_privacy_modes_gate_file_dirty_and_activity() {
        let title = "poster.psd @ 100% (RGB/8)*";

        assert_eq!(
            extract_with(
                "photoshop",
                "Photoshop.exe",
                title,
                ContextPrivacy::strict()
            ),
            None
        );

        let ctx = extract_with("photoshop", "Photoshop.exe", title, only_file()).unwrap();
        assert_eq!(ctx.file.as_deref(), Some("poster.psd"));
        assert_eq!(ctx.activity, None);
        assert!(!ctx.is_dirty, "dirty is an activity detail");
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        // The document is file-gated: project-only reveals nothing.
        assert_eq!(
            extract_with("photoshop", "Photoshop.exe", title, only_project()),
            None
        );

        let ctx = extract_with("photoshop", "Photoshop.exe", title, only_activity()).unwrap();
        assert_eq!(ctx.file, None);
        assert!(ctx.is_dirty);
        assert_eq!(ctx.capability, CapabilityLevel::L1);
        assert!(!emitted(&ctx).contains("poster.psd"));
    }

    // -- Illustrator -------------------------------------------------------

    #[test]
    fn illustrator_dirty_clean_zoom_and_preview_stripping() {
        let cases = [
            ("logo.ai @ 100% (CMYK/GPU Preview)*", "logo.ai", true),
            ("logo.ai @ 100% (CMYK/GPU Preview)", "logo.ai", false),
            ("icon.svg @ 50% (RGB/CPU Preview)", "icon.svg", false),
            ("banner.ai @ 33.3% (RGB/GPU Preview) *", "banner.ai", true),
        ];
        for (title, file, dirty) in cases {
            let ctx = extract("illustrator", "Illustrator.exe", title)
                .unwrap_or_else(|| panic!("{title}"));
            assert_eq!(ctx.file.as_deref(), Some(file), "{title}");
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.is_dirty, dirty, "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("illustrator"));
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
            let text = emitted(&ctx);
            for leaked in ["@", "%", "Preview", "CMYK", "GPU", "CPU"] {
                assert!(!text.contains(leaked), "{title} leaked {leaked}: {text}");
            }
        }
    }

    #[test]
    fn illustrator_home_and_nested_paths() {
        for title in ["Adobe Illustrator 2025", "Adobe Illustrator"] {
            let ctx = extract("illustrator", "Illustrator.exe", title).unwrap();
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
            assert_eq!(
                ctx.activity.as_deref(),
                Some("Designing in Illustrator"),
                "{title}"
            );
        }
        let ctx = extract(
            "illustrator",
            "Illustrator.exe",
            r"C:\Users\alice\Brand\logo.ai @ 100% (CMYK/GPU Preview)*",
        )
        .unwrap();
        assert_eq!(ctx.file.as_deref(), Some("logo.ai"));
        assert!(ctx.is_dirty);
        assert!(!emitted(&ctx).contains("alice"));
        assert!(!emitted(&ctx).contains("Brand"));
    }

    #[test]
    fn illustrator_privacy_modes() {
        let title = "logo.ai @ 100% (CMYK/GPU Preview)*";
        assert_eq!(
            extract_with(
                "illustrator",
                "Illustrator.exe",
                title,
                ContextPrivacy::strict()
            ),
            None
        );
        let ctx = extract_with("illustrator", "Illustrator.exe", title, only_file()).unwrap();
        assert_eq!(ctx.file.as_deref(), Some("logo.ai"));
        assert!(!ctx.is_dirty);
        let ctx = extract_with("illustrator", "Illustrator.exe", title, only_activity()).unwrap();
        assert_eq!(ctx.file, None);
        assert!(ctx.is_dirty);
        assert!(!emitted(&ctx).contains("logo.ai"));
        assert_eq!(
            extract_with("illustrator", "Illustrator.exe", title, only_project()),
            None
        );
    }

    // -- Premiere Pro ------------------------------------------------------

    #[test]
    fn premiere_dirty_versioned_paths_extract_file_and_project_stem() {
        let ctx = extract(
            "premiere-pro",
            "Adobe Premiere Pro.exe",
            r"Adobe Premiere Pro 2025 - C:\path\to\edit.prproj *",
        )
        .unwrap();
        assert_eq!(ctx.file.as_deref(), Some("edit.prproj"));
        assert_eq!(ctx.project.as_deref(), Some("edit"));
        assert!(ctx.is_dirty);
        assert_eq!(ctx.language_or_tag.as_deref(), Some("premiere-pro"));
        assert_eq!(ctx.capability, CapabilityLevel::L2);
        let text = emitted(&ctx);
        for leaked in [r"C:\path", "to\\edit", "\\\\"] {
            assert!(!text.contains(leaked), "leaked {leaked}: {text}");
        }
    }

    #[test]
    fn premiere_clean_forward_slash_and_generic_versions() {
        let cases = [
            (
                r"Adobe Premiere Pro - D:\Videos\cut.prproj",
                "cut.prproj",
                "cut",
            ),
            (
                "Adobe Premiere Pro 2024 - D:/Videos/cut.prproj",
                "cut.prproj",
                "cut",
            ),
            (
                r"Adobe Premiere Pro 2024.2 - E:\Media\My Edit.v2.prproj *",
                "My Edit.v2.prproj",
                "My Edit.v2",
            ),
            (
                r"Adobe Premiere Pro 25 - F:\Projects\launch.prproj",
                "launch.prproj",
                "launch",
            ),
        ];
        for (title, file, project) in cases {
            let ctx = extract("premiere-pro", "Adobe Premiere Pro.exe", title)
                .unwrap_or_else(|| panic!("{title}"));
            assert_eq!(ctx.file.as_deref(), Some(file), "{title}");
            assert_eq!(ctx.project.as_deref(), Some(project), "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("premiere-pro"));
        }
        let clean = extract(
            "premiere-pro",
            "Adobe Premiere Pro.exe",
            r"Adobe Premiere Pro - D:\Videos\cut.prproj",
        )
        .unwrap();
        assert!(!clean.is_dirty);
        let dirty = extract(
            "premiere-pro",
            "Adobe Premiere Pro.exe",
            r"Adobe Premiere Pro 2024.2 - E:\Media\My Edit.v2.prproj *",
        )
        .unwrap();
        assert!(dirty.is_dirty);
    }

    #[test]
    fn premiere_unc_and_spaced_paths_never_leak_directories() {
        let ctx = extract(
            "premiere-pro",
            "Adobe Premiere Pro.exe",
            r"Adobe Premiere Pro 2025 - \\server\share\My Videos\cut.prproj *",
        )
        .unwrap();
        assert_eq!(ctx.file.as_deref(), Some("cut.prproj"));
        assert_eq!(ctx.project.as_deref(), Some("cut"));
        assert!(ctx.is_dirty);
        let text = emitted(&ctx);
        for leaked in ["server", "share", "My Videos", r"\\"] {
            assert!(!text.contains(leaked), "leaked {leaked}: {text}");
        }
    }

    #[test]
    fn premiere_home_screen_is_generic() {
        for title in [
            "Adobe Premiere Pro 2025",
            "Adobe Premiere Pro",
            "Adobe Premiere Pro 2024.2",
        ] {
            let ctx = extract("premiere-pro", "Adobe Premiere Pro.exe", title)
                .unwrap_or_else(|| panic!("{title}"));
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
            assert_eq!(
                ctx.activity.as_deref(),
                Some("Video editing in Premiere Pro"),
                "{title}"
            );
        }
    }

    #[test]
    fn premiere_privacy_modes_gate_file_project_and_activity_independently() {
        let title = r"Adobe Premiere Pro 2025 - C:\path\to\edit.prproj *";
        assert_eq!(
            extract_with(
                "premiere-pro",
                "Adobe Premiere Pro.exe",
                title,
                ContextPrivacy::strict()
            ),
            None
        );

        let ctx = extract_with(
            "premiere-pro",
            "Adobe Premiere Pro.exe",
            title,
            only_project(),
        )
        .unwrap();
        assert_eq!(ctx.project.as_deref(), Some("edit"));
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.activity, None);
        assert!(!ctx.is_dirty);
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        let ctx =
            extract_with("premiere-pro", "Adobe Premiere Pro.exe", title, only_file()).unwrap();
        assert_eq!(ctx.file.as_deref(), Some("edit.prproj"));
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.activity, None);
        assert!(!ctx.is_dirty);
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        let ctx = extract_with(
            "premiere-pro",
            "Adobe Premiere Pro.exe",
            title,
            only_activity(),
        )
        .unwrap();
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.file, None);
        assert!(ctx.is_dirty);
        assert_eq!(ctx.capability, CapabilityLevel::L1);
        assert!(!emitted(&ctx).contains("edit.prproj"));
        assert!(!emitted(&ctx).contains(r"C:\path"));
    }

    #[test]
    fn premiere_sensitive_project_names_are_dropped() {
        for title in [
            r"Adobe Premiere Pro - C:\Users\alice\secret_password.prproj",
            r"Adobe Premiere Pro - C:\Users\alice\alice@example.com.prproj",
            r"Adobe Premiere Pro - \\server\share\.env.prproj",
        ] {
            let ctx = extract("premiere-pro", "Adobe Premiere Pro.exe", title).unwrap();
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
            assert!(!emitted(&ctx).contains("alice"), "{title}");
        }
        let token = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        let title = format!(r"Adobe Premiere Pro - C:\Users\alice\{token}.prproj");
        let ctx = extract("premiere-pro", "Adobe Premiere Pro.exe", &title).unwrap();
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.project, None);
        assert!(!emitted(&ctx).contains("abcdefghijklmnopqrstuvwx"));
    }

    // -- After Effects -----------------------------------------------------

    #[test]
    fn after_effects_dirty_versioned_paths_extract_file_and_project_stem() {
        let ctx = extract(
            "after-effects",
            "AfterFX.exe",
            r"Adobe After Effects 2025 - C:\path\to\comp.aep *",
        )
        .unwrap();
        assert_eq!(ctx.file.as_deref(), Some("comp.aep"));
        assert_eq!(ctx.project.as_deref(), Some("comp"));
        assert!(ctx.is_dirty);
        assert_eq!(ctx.language_or_tag.as_deref(), Some("after-effects"));
        assert_eq!(ctx.capability, CapabilityLevel::L2);
        assert!(!emitted(&ctx).contains(r"C:\path"));
    }

    #[test]
    fn after_effects_untitled_and_generic_versions() {
        let cases = [
            (
                "Adobe After Effects - Untitled Project.aep",
                "Untitled Project.aep",
                "Untitled Project",
            ),
            (
                r"Adobe After Effects 2023 - D:\Work\title-card.aep",
                "title-card.aep",
                "title-card",
            ),
            (
                "Adobe After Effects 25.2 - D:/Work/intro.aep *",
                "intro.aep",
                "intro",
            ),
            (
                r"Adobe After Effects - \\renders\share\outro.aep *",
                "outro.aep",
                "outro",
            ),
        ];
        for (title, file, project) in cases {
            let ctx =
                extract("after-effects", "AfterFX.exe", title).unwrap_or_else(|| panic!("{title}"));
            assert_eq!(ctx.file.as_deref(), Some(file), "{title}");
            assert_eq!(ctx.project.as_deref(), Some(project), "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("after-effects"));
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
        }
        let untitled = extract(
            "after-effects",
            "AfterFX.exe",
            "Adobe After Effects - Untitled Project.aep",
        )
        .unwrap();
        assert!(!untitled.is_dirty);
        let dirty = extract(
            "after-effects",
            "AfterFX.exe",
            "Adobe After Effects 25.2 - D:/Work/intro.aep *",
        )
        .unwrap();
        assert!(dirty.is_dirty);
    }

    #[test]
    fn after_effects_home_and_privacy_modes() {
        for title in ["Adobe After Effects 2025", "Adobe After Effects"] {
            let ctx = extract("after-effects", "AfterFX.exe", title).unwrap();
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
            assert_eq!(
                ctx.activity.as_deref(),
                Some("Motion graphics in After Effects"),
                "{title}"
            );
        }

        let title = r"Adobe After Effects 2025 - C:\path\to\comp.aep *";
        assert_eq!(
            extract_with(
                "after-effects",
                "AfterFX.exe",
                title,
                ContextPrivacy::strict()
            ),
            None
        );
        let ctx = extract_with("after-effects", "AfterFX.exe", title, only_project()).unwrap();
        assert_eq!(ctx.project.as_deref(), Some("comp"));
        assert_eq!(ctx.file, None);
        let ctx = extract_with("after-effects", "AfterFX.exe", title, only_file()).unwrap();
        assert_eq!(ctx.file.as_deref(), Some("comp.aep"));
        assert_eq!(ctx.project, None);
        let ctx = extract_with("after-effects", "AfterFX.exe", title, only_activity()).unwrap();
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.file, None);
        assert!(ctx.is_dirty);
        assert!(!emitted(&ctx).contains("comp.aep"));
    }

    #[test]
    fn after_effects_sensitive_project_names_are_dropped() {
        let ctx = extract(
            "after-effects",
            "AfterFX.exe",
            r"Adobe After Effects - C:\Users\alice\api_key_comp.aep",
        )
        .unwrap();
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.project, None);
        assert!(!emitted(&ctx).contains("alice"));
        assert!(!emitted(&ctx).contains("api_key_comp"));
    }

    // -- DaVinci Resolve ---------------------------------------------------

    #[test]
    fn resolve_studio_and_plain_project_names() {
        for (title, project) in [
            ("DaVinci Resolve Studio - My Film", "My Film"),
            ("DaVinci Resolve - My Film", "My Film"),
            (
                "davinci resolve studio - Launch Cut 2026",
                "Launch Cut 2026",
            ),
            ("DaVinci Resolve Studio - Client - Final", "Client - Final"),
        ] {
            let ctx = extract("davinci-resolve", "Resolve.exe", title)
                .unwrap_or_else(|| panic!("{title}"));
            assert_eq!(ctx.project.as_deref(), Some(project), "{title}");
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("davinci-resolve"));
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
            assert!(!ctx.is_dirty);
        }
    }

    #[test]
    fn resolve_project_manager_is_neutral_activity_not_a_project() {
        for title in [
            "DaVinci Resolve Studio - Project Manager",
            "DaVinci Resolve - Project Manager",
            "Project Manager",
        ] {
            let ctx = extract("davinci-resolve", "Resolve.exe", title)
                .unwrap_or_else(|| panic!("{title}"));
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.activity.as_deref(), Some("Project Manager"), "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("davinci-resolve"));
        }
        // Bare app titles are generic too.
        for title in ["DaVinci Resolve Studio", "DaVinci Resolve"] {
            let ctx = extract("davinci-resolve", "Resolve.exe", title).unwrap();
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
        }
    }

    #[test]
    fn resolve_privacy_modes_gate_project_and_neutral_activity() {
        let title = "DaVinci Resolve Studio - My Film";
        assert_eq!(
            extract_with(
                "davinci-resolve",
                "Resolve.exe",
                title,
                ContextPrivacy::strict()
            ),
            None
        );
        let ctx = extract_with("davinci-resolve", "Resolve.exe", title, only_project()).unwrap();
        assert_eq!(ctx.project.as_deref(), Some("My Film"));
        assert_eq!(ctx.activity, None);
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        // Project-gated: file-only and activity-only must not leak it.
        assert_eq!(
            extract_with("davinci-resolve", "Resolve.exe", title, only_file()),
            None
        );
        let ctx = extract_with("davinci-resolve", "Resolve.exe", title, only_activity()).unwrap();
        assert_eq!(ctx.project, None);
        assert!(!emitted(&ctx).contains("My Film"));

        // Project Manager is an activity detail: suppressed without the flag.
        assert_eq!(
            extract_with(
                "davinci-resolve",
                "Resolve.exe",
                "DaVinci Resolve Studio - Project Manager",
                only_project(),
            ),
            None
        );
        assert_eq!(
            extract_with(
                "davinci-resolve",
                "Resolve.exe",
                "DaVinci Resolve Studio - Project Manager",
                ContextPrivacy::strict(),
            ),
            None
        );
    }

    #[test]
    fn resolve_sensitive_project_names_are_dropped() {
        for title in [
            "DaVinci Resolve Studio - alice@example.com",
            "DaVinci Resolve Studio - my_secret_project",
            r"DaVinci Resolve Studio - C:\Users\alice\Film",
        ] {
            let ctx = extract("davinci-resolve", "Resolve.exe", title).unwrap();
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
            assert!(!emitted(&ctx).contains("alice"), "{title}");
        }
    }

    // -- Cross-cutting -----------------------------------------------------

    #[test]
    fn strict_privacy_returns_none_for_every_app_document() {
        let cases = [
            ("figma", "Figma.exe", "Doc \u{2013} Figma"),
            ("photoshop", "Photoshop.exe", "poster.psd @ 100% (RGB/8)*"),
            (
                "illustrator",
                "Illustrator.exe",
                "logo.ai @ 100% (CMYK/GPU Preview)*",
            ),
            (
                "premiere-pro",
                "Adobe Premiere Pro.exe",
                r"Adobe Premiere Pro - D:\Videos\cut.prproj",
            ),
            (
                "after-effects",
                "AfterFX.exe",
                r"Adobe After Effects - D:\Work\comp.aep *",
            ),
            (
                "davinci-resolve",
                "Resolve.exe",
                "DaVinci Resolve Studio - My Film",
            ),
        ];
        for (profile, exe, title) in cases {
            assert_eq!(
                extract_with(profile, exe, title, ContextPrivacy::strict()),
                None,
                "{profile}"
            );
            assert_eq!(
                extract_with(profile, exe, title, ContextPrivacy::default()),
                None,
                "{profile}"
            );
        }
    }

    #[test]
    fn language_tags_are_the_profile_slugs_for_all_six_apps() {
        let cases = [
            ("figma", "Figma.exe", "Doc \u{2013} Figma", "figma"),
            (
                "photoshop",
                "Photoshop.exe",
                "a.psd @ 100% (RGB/8)",
                "photoshop",
            ),
            (
                "illustrator",
                "Illustrator.exe",
                "a.ai @ 100% (RGB/CPU Preview)",
                "illustrator",
            ),
            (
                "premiere-pro",
                "Adobe Premiere Pro.exe",
                r"Adobe Premiere Pro - D:\v\a.prproj",
                "premiere-pro",
            ),
            (
                "after-effects",
                "AfterFX.exe",
                r"Adobe After Effects - D:\v\a.aep",
                "after-effects",
            ),
            (
                "davinci-resolve",
                "Resolve.exe",
                "DaVinci Resolve - Film",
                "davinci-resolve",
            ),
        ];
        for (profile, exe, title, tag) in cases {
            let ctx = extract(profile, exe, title).unwrap_or_else(|| panic!("{profile}"));
            assert_eq!(ctx.language_or_tag.as_deref(), Some(tag), "{profile}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{profile}");
        }
    }

    #[test]
    fn long_names_are_bounded_without_panicking() {
        let long_stem = "a".repeat(120);
        let title = format!("{long_stem}.psd @ 100% (RGB/8)");
        let ctx = extract("photoshop", "Photoshop.exe", &title).unwrap();
        let file = ctx.file.expect("bounded file");
        assert!(
            file.chars().count() <= 64,
            "file too long: {}",
            file.chars().count()
        );

        let title = format!("DaVinci Resolve Studio - {}", "b".repeat(200));
        let ctx = extract("davinci-resolve", "Resolve.exe", &title).unwrap();
        let project = ctx.project.expect("bounded project");
        assert!(project.chars().count() <= 64);
    }

    #[test]
    fn profile_id_wins_over_exe_and_exe_rescues_custom_profile() {
        // Custom profile id + known exe still parses as that app.
        let ctx = extract(
            "my-design-tool",
            "Photoshop.exe",
            "poster.psd @ 100% (RGB/8)",
        )
        .unwrap();
        assert_eq!(ctx.file.as_deref(), Some("poster.psd"));
        assert_eq!(ctx.language_or_tag.as_deref(), Some("photoshop"));

        // Known profile id + empty exe.
        let ctx = extract("figma", "", "Doc \u{2013} Figma").unwrap();
        assert_eq!(ctx.project.as_deref(), Some("Doc"));

        // Conflicting pair: the profile id is authoritative.
        let ctx = extract("photoshop", "Figma.exe", "poster.psd @ 100% (RGB/8)").unwrap();
        assert_eq!(ctx.language_or_tag.as_deref(), Some("photoshop"));
        assert_eq!(ctx.file.as_deref(), Some("poster.psd"));
    }
}
