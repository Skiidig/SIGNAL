//! Blender rich context extractor (`.blend` project name, unsaved indicator, render window state).
//!
//! Blender window titles come in two main styles, both handled here:
//!
//! - Bracketed path style: `Blender [C:\path\to\scene.blend]`,
//!   `Blender* [C:\path\to\scene.blend]`, `Blender 4.2 [D:\Projects\hero.blend]`,
//!   `Blender 5.0* [\\server\share\shot.blend]`.
//! - Dash style: `scene.blend - Blender 4.3`, `*scene.blend - Blender 5.0`,
//!   `C:\Projects\scene.blend - Blender 4.2.1`, `*(Unsaved) - Blender 4.3`.
//!
//! The version tail (`4.3`, `4.3.2`, `5.0*`, `5.2 Alpha`, ...) is validated
//! generically: dot-separated numeric components plus an optional known
//! prerelease/LTS suffix. No specific Blender version numbers are hardcoded.
//!
//! Bare startup titles (`Blender`, `Blender 4.3.2`, `Blender 5.1`, `Blender*`)
//! describe a new/unsaved scene state and never invent a project name.
//! Render windows (`Blender Render`, `Blender Render (Frame 42)`, ...) yield a
//! generic "Rendering" activity; auxiliary windows (`Blender Preferences`,
//! `Blender File View`) yield a small whitelisted activity label. Paths or
//! output directories appearing in render/auxiliary titles are never copied.
//!
//! Only the `.blend` basename (via [`safe_basename`], which strips every
//! directory component) and its sanitized stem are ever emitted, and only
//! when the corresponding [`ContextPrivacy`] flag allows it.

use crate::context::{
    finalize_context, is_sensitive_segment, normalize_title, safe_basename, sanitize_project_name,
    ContextExtractor, ContextInput, ContextPrivacy, RichContext,
};
use crate::model::CapabilityLevel;

const BLENDER_LEN: usize = "blender".len();
const BLEND_EXT: &str = ".blend";

#[derive(Clone, Copy, Debug, Default)]
pub struct BlenderExtractor;

impl ContextExtractor for BlenderExtractor {
    fn id(&self) -> &'static str {
        "blender"
    }

    fn matches(&self, profile_id: &str, exe_name: &str) -> bool {
        [profile_id, exe_name].into_iter().any(|value| {
            let value = value.trim();
            value.eq_ignore_ascii_case("blender") || value.eq_ignore_ascii_case("blender.exe")
        })
    }

    fn extract(&self, input: &ContextInput<'_>) -> Option<RichContext> {
        if !self.matches(input.profile_id, input.exe_name) || !input.privacy.any_enabled() {
            return None;
        }

        let title = normalize_title(input.window_title);
        if title.is_empty() {
            return None;
        }
        let lower = title.to_ascii_lowercase();

        // Render windows take priority: never leak paths from their titles.
        if is_render_title(&lower) {
            let activity = input.privacy.show_activity_detail.then_some("Rendering");
            return generic_context(activity, "blender-render", false);
        }

        // Auxiliary dialogs (Preferences, File View, ...): whitelisted labels only.
        if let Some(activity) = auxiliary_activity(&lower) {
            let activity = input.privacy.show_activity_detail.then_some(activity);
            return generic_context(activity, "blender", false);
        }

        // Bracketed path style comes before dash style so a " - " inside a
        // bracketed path can never be mistaken for the dash separator.
        if let Some(parsed) = parse_bracketed(&title) {
            return file_context(parsed, input.privacy);
        }
        if let Some(parsed) = parse_dash(&title, &lower) {
            return file_context(parsed, input.privacy);
        }

        // Bare startup title: `Blender`, `Blender 4.3.2`, `Blender*`, ...
        if starts_with_blender(&lower) && is_version_tail(&title[BLENDER_LEN..]) {
            let is_dirty = title[BLENDER_LEN..].contains('*');
            let activity = if input.privacy.show_activity_detail {
                if is_dirty {
                    Some("Unsaved scene")
                } else {
                    Some("New scene")
                }
            } else {
                None
            };
            return generic_context(activity, "blender", is_dirty);
        }

        None
    }
}

/// A recognized `.blend` (or unsaved-placeholder) title, before privacy gating.
struct ParsedFile {
    /// Sanitized `.blend` basename, or `None` for unsaved placeholders and
    /// sensitive/invalid candidates (fail closed: no name is emitted).
    basename: Option<String>,
    is_dirty: bool,
}

/// Build context for a parsed file title, applying privacy flags strictly.
fn file_context(parsed: ParsedFile, privacy: ContextPrivacy) -> Option<RichContext> {
    let ParsedFile {
        basename,
        is_dirty,
    } = parsed;

    let project = if privacy.show_project_name {
        basename
            .as_deref()
            .and_then(blend_stem)
            .and_then(sanitize_project_name)
    } else {
        None
    };
    let file = if privacy.show_file_name {
        basename
    } else {
        None
    };
    let capability = if project.is_some() || file.is_some() {
        CapabilityLevel::L2
    } else {
        CapabilityLevel::L1
    };
    let activity = if privacy.show_activity_detail && is_dirty {
        Some("Unsaved scene".to_string())
    } else {
        None
    };

    finalize_context(RichContext {
        details: None,
        state: None,
        project,
        file,
        activity,
        language_or_tag: Some("blender".to_string()),
        is_dirty,
        capability,
    })
}

/// Build a generic L1 context with no project/file fields.
fn generic_context(
    activity: Option<&str>,
    language_or_tag: &str,
    is_dirty: bool,
) -> Option<RichContext> {
    finalize_context(RichContext {
        details: None,
        state: None,
        project: None,
        file: None,
        activity: activity.map(str::to_string),
        language_or_tag: Some(language_or_tag.to_string()),
        is_dirty,
        capability: CapabilityLevel::L1,
    })
}

/// Parse `Blender[<version>|*] [<path>]` bracketed titles.
fn parse_bracketed(title: &str) -> Option<ParsedFile> {
    let open = title.find('[')?;
    let close = open + 1 + title[open + 1..].find(']')?;

    let prefix = title[..open].trim();
    let prefix_lower = prefix.to_ascii_lowercase();
    if !starts_with_blender(&prefix_lower) {
        return None;
    }
    // Byte 7 is a char boundary: the first seven bytes are ASCII letters.
    if !is_version_tail(&prefix[BLENDER_LEN..]) {
        return None;
    }

    let inside = title[open + 1..close].trim();
    Some(ParsedFile {
        basename: blend_basename(inside),
        is_dirty: prefix.contains('*'),
    })
}

/// Parse `<file-or-path> - Blender[<version>|*]` dash titles.
fn parse_dash(title: &str, lower: &str) -> Option<ParsedFile> {
    let marker = " - blender";
    let idx = lower.rfind(marker)?;
    let suffix_start = idx + 3;

    let suffix_lower = &lower[suffix_start..];
    if !starts_with_blender(suffix_lower) {
        return None;
    }
    let suffix = title[suffix_start..].trim();
    if !is_version_tail(&suffix[BLENDER_LEN..]) {
        return None;
    }

    let mut candidate = title[..idx].trim();
    let mut is_dirty = suffix.contains('*');
    if let Some(stripped) = candidate.strip_prefix('*') {
        is_dirty = true;
        candidate = stripped.trim_start();
    }

    if candidate.eq_ignore_ascii_case("(unsaved)") {
        return Some(ParsedFile {
            basename: None,
            is_dirty: true,
        });
    }

    Some(ParsedFile {
        basename: blend_basename(candidate),
        is_dirty,
    })
}

/// Extract a safe `.blend` basename from a raw candidate, rejecting other
/// extensions, empty stems, sensitive names, and token-shaped stems.
fn blend_basename(raw: &str) -> Option<String> {
    let base = safe_basename(raw)?;
    let stem = blend_stem(&base)?;
    if is_sensitive_segment(stem) {
        return None;
    }
    Some(base)
}

/// Return the stem of a `.blend` basename (`scene.blend` -> `scene`).
fn blend_stem(basename: &str) -> Option<&str> {
    if !basename.to_ascii_lowercase().ends_with(BLEND_EXT) {
        return None;
    }
    let stem = &basename[..basename.len() - BLEND_EXT.len()];
    (!stem.is_empty()).then_some(stem)
}

/// True when the (lowercased) title is a Blender render window.
fn is_render_title(lower: &str) -> bool {
    if let Some(rest) = lower.strip_prefix("blender render") {
        if word_boundary(rest) {
            return true;
        }
    }
    let marker = " - blender render";
    if let Some(idx) = lower.rfind(marker) {
        let rest = &lower[idx + marker.len()..];
        if word_boundary(rest) {
            return true;
        }
    }
    false
}

/// Whitelisted activity label for auxiliary Blender windows, if any.
fn auxiliary_activity(lower: &str) -> Option<&'static str> {
    for (marker, activity) in [
        ("blender preferences", "Preferences"),
        ("blender file view", "File View"),
    ] {
        if lower.strip_prefix(marker).is_some_and(word_boundary) {
            return Some(activity);
        }
        let dash_marker = format!(" - {marker}");
        if let Some(idx) = lower.rfind(&dash_marker) {
            let rest = &lower[idx + dash_marker.len()..];
            if word_boundary(rest) {
                return Some(activity);
            }
        }
    }
    None
}

/// True when `lower` starts with the word `blender` (not a longer name).
fn starts_with_blender(lower: &str) -> bool {
    lower.strip_prefix("blender").is_some_and(word_boundary)
}

/// True when the text after `blender` is only an optional `*` dirty marker,
/// a generic version, and/or a known prerelease suffix. Empty rest is valid.
fn is_version_tail(rest: &str) -> bool {
    rest.split_whitespace().all(|token| {
        token == "*" || is_version_core(token) || is_version_suffix(token.trim_matches('*'))
    })
}

/// Generic `major[.minor[.patch[...]]]` version, optionally with a `*` dirty
/// marker and/or an attached prerelease suffix such as `5.2Alpha`.
fn is_version_core(token: &str) -> bool {
    let core = token.trim_matches('*');
    if core.is_empty() {
        return false;
    }
    let split = core
        .find(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(core.len());
    let (numeric, suffix) = core.split_at(split);
    if numeric.is_empty()
        || !numeric
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    suffix.is_empty() || is_version_suffix(suffix)
}

/// Known prerelease/LTS suffix words (`Alpha`, `beta`, `RC1`, `LTS`, ...).
fn is_version_suffix(token: &str) -> bool {
    let lower = token.trim_matches('*').to_ascii_lowercase();
    let word_end = lower
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(lower.len());
    let (word, digits) = lower.split_at(word_end);
    matches!(word, "alpha" | "beta" | "rc" | "lts" | "preview")
        && digits.bytes().all(|b| b.is_ascii_digit())
}

/// True when `rest` starts with a non-name character (or is empty), so a
/// match cannot swallow a longer word such as `BlenderRender` or the
/// extension dot in `Blender Render.blend`.
fn word_boundary(rest: &str) -> bool {
    match rest.as_bytes().first() {
        None => true,
        Some(byte) => !byte.is_ascii_alphabetic() && *byte != b'.' && *byte != b'_',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(project: bool, file: bool, activity: bool) -> ContextPrivacy {
        ContextPrivacy {
            show_project_name: project,
            show_file_name: file,
            show_activity_detail: activity,
        }
    }

    fn extract_with(title: &str, privacy: ContextPrivacy) -> Option<RichContext> {
        BlenderExtractor.extract(&ContextInput {
            profile_id: "blender",
            exe_name: "blender.exe",
            window_title: title,
            privacy,
        })
    }

    fn extract_full(title: &str) -> Option<RichContext> {
        extract_with(title, ContextPrivacy::full())
    }

    #[test]
    fn matches_blender_profile_and_exe_case_insensitively() {
        let extractor = BlenderExtractor;
        for (profile, exe) in [
            ("blender", "blender.exe"),
            ("BLENDER", "BLENDER"),
            ("custom", "Blender.Exe"),
            ("blender.exe", "anything"),
            ("anything", "blender"),
        ] {
            assert!(
                extractor.matches(profile, exe),
                "should match {profile}/{exe}"
            );
        }
        for (profile, exe) in [("vscode", "Code.exe"), ("", ""), ("blender2", "blender2.exe")] {
            assert!(
                !extractor.matches(profile, exe),
                "should not match {profile}/{exe}"
            );
        }
        assert_eq!(extractor.id(), "blender");
    }

    #[test]
    fn bracketed_titles_extract_stem_and_basename_only() {
        let cases: &[(&str, &str, bool)] = &[
            (r"Blender [C:\path\to\scene.blend]", "scene", false),
            (r"Blender* [C:\path\to\scene.blend]", "scene", true),
            (r"Blender 4.2 [D:\Projects\hero.blend]", "hero", false),
            (r"Blender 5.0* [\\server\share\shot.blend]", "shot", true),
            (r"Blender 3.6.5 [C:\old\legacy.blend]", "legacy", false),
            (r"Blender 5.2 Alpha [C:\new\future.blend]", "future", false),
            (r"Blender [//server/share/posix.blend]", "posix", false),
            (r"Blender [/home/user/projects/home.blend]", "home", false),
            (r"Blender [C:\My Projects\my scene.blend]", "my scene", false),
        ];
        for &(title, stem, dirty) in cases {
            let ctx = extract_full(title).unwrap_or_else(|| panic!("no context for {title}"));
            let expected_file = format!("{stem}.blend");
            assert_eq!(ctx.project.as_deref(), Some(stem), "title: {title}");
            assert_eq!(ctx.file.as_deref(), Some(expected_file.as_str()), "title: {title}");
            assert_eq!(ctx.is_dirty, dirty, "title: {title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "title: {title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("blender"), "title: {title}");
            assert_eq!(ctx.details, None, "title: {title}");
            assert_eq!(ctx.state, None, "title: {title}");
            if dirty {
                assert_eq!(ctx.activity.as_deref(), Some("Unsaved scene"), "title: {title}");
            } else {
                assert_eq!(ctx.activity, None, "title: {title}");
            }
        }
    }

    #[test]
    fn dash_titles_extract_stem_and_basename_only() {
        let cases: &[(&str, &str, bool)] = &[
            ("scene.blend - Blender 4.3", "scene", false),
            ("*scene.blend - Blender 5.0", "scene", true),
            (r"C:\Projects\scene.blend - Blender 4.2.1", "scene", false),
            (r"*C:\Projects\hero.blend - Blender 3.6.5", "hero", true),
            ("shot.blend - Blender 5.2 Alpha", "shot", false),
            ("scene.blend - blender 3.6", "scene", false),
            (r"C:\My Projects\my scene.blend - Blender 4.3", "my scene", false),
            ("my scene.blend - Blender 4.3", "my scene", false),
        ];
        for &(title, stem, dirty) in cases {
            let ctx = extract_full(title).unwrap_or_else(|| panic!("no context for {title}"));
            let expected_file = format!("{stem}.blend");
            assert_eq!(ctx.project.as_deref(), Some(stem), "title: {title}");
            assert_eq!(ctx.file.as_deref(), Some(expected_file.as_str()), "title: {title}");
            assert_eq!(ctx.is_dirty, dirty, "title: {title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "title: {title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("blender"), "title: {title}");
            if dirty {
                assert_eq!(ctx.activity.as_deref(), Some("Unsaved scene"), "title: {title}");
            } else {
                assert_eq!(ctx.activity, None, "title: {title}");
            }
        }
    }

    #[test]
    fn unsaved_placeholder_dash_titles_have_no_project() {
        for title in ["*(Unsaved) - Blender 4.3", "(Unsaved) - Blender 5.0"] {
            let ctx = extract_full(title).unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.project, None, "title: {title}");
            assert_eq!(ctx.file, None, "title: {title}");
            assert_eq!(ctx.activity.as_deref(), Some("Unsaved scene"), "title: {title}");
            assert!(ctx.is_dirty, "title: {title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "title: {title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("blender"), "title: {title}");
        }
    }

    #[test]
    fn bare_startup_titles_detect_new_or_unsaved_scene_without_project() {
        let cases: &[(&str, bool, &str)] = &[
            ("Blender", false, "New scene"),
            ("Blender 4.3.2", false, "New scene"),
            ("Blender 5.1", false, "New scene"),
            ("Blender 5.2 Alpha", false, "New scene"),
            ("Blender*", true, "Unsaved scene"),
            ("Blender 4.3*", true, "Unsaved scene"),
        ];
        for &(title, dirty, activity) in cases {
            let ctx = extract_full(title).unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.project, None, "title: {title}");
            assert_eq!(ctx.file, None, "title: {title}");
            assert_eq!(ctx.activity.as_deref(), Some(activity), "title: {title}");
            assert_eq!(ctx.is_dirty, dirty, "title: {title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "title: {title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("blender"), "title: {title}");
        }
    }

    #[test]
    fn render_titles_are_generic_rendering_and_never_leak_paths() {
        let titles = [
            "Blender Render",
            "Blender Render (Frame 42)",
            r"Blender Render - C:\renders\output\frame_0042.png",
            r"Blender Render - \\server\share\render\secret_output.png",
            "blender render (frame 7)",
        ];
        for title in titles {
            let ctx = extract_full(title).unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.activity.as_deref(), Some("Rendering"), "title: {title}");
            assert_eq!(
                ctx.language_or_tag.as_deref(),
                Some("blender-render"),
                "title: {title}"
            );
            assert_eq!(ctx.project, None, "title: {title}");
            assert_eq!(ctx.file, None, "title: {title}");
            assert_eq!(ctx.details, None, "title: {title}");
            assert_eq!(ctx.state, None, "title: {title}");
            assert!(!ctx.is_dirty, "title: {title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "title: {title}");
            let debug = format!("{ctx:?}");
            for leaked in ["output", "frame_0042", "secret", "server", "renders"] {
                assert!(!debug.contains(leaked), "title {title} leaked {leaked}: {debug}");
            }
        }
    }

    #[test]
    fn auxiliary_titles_use_whitelisted_activity_without_paths() {
        let cases: &[(&str, &str)] = &[
            ("Blender Preferences", "Preferences"),
            ("Blender File View", "File View"),
            (r"Blender File View - C:\Users\alice\secret_folder", "File View"),
        ];
        for &(title, activity) in cases {
            let ctx = extract_full(title).unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.activity.as_deref(), Some(activity), "title: {title}");
            assert_eq!(ctx.project, None, "title: {title}");
            assert_eq!(ctx.file, None, "title: {title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "title: {title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("blender"), "title: {title}");
            let debug = format!("{ctx:?}");
            for leaked in ["alice", "secret_folder", "Users"] {
                assert!(!debug.contains(leaked), "title {title} leaked {leaked}: {debug}");
            }
        }
    }

    #[test]
    fn strict_and_default_privacy_return_none_for_every_title_form() {
        let titles = [
            r"Blender [C:\path\to\scene.blend]",
            "scene.blend - Blender 4.3",
            "*(Unsaved) - Blender 4.3",
            "Blender",
            "Blender*",
            "Blender Render (Frame 42)",
            "Blender Preferences",
        ];
        for title in titles {
            assert_eq!(extract_with(title, ContextPrivacy::strict()), None, "title: {title}");
            assert_eq!(
                extract_with(title, ContextPrivacy::default()),
                None,
                "title: {title}"
            );
        }
    }

    #[test]
    fn privacy_flags_gate_each_field_independently() {
        // Project only: clean and dirty files emit the stem, never the filename copy.
        let ctx = extract_with("scene.blend - Blender 4.3", policy(true, false, false))
            .expect("project-only clean context");
        assert_eq!(ctx.project.as_deref(), Some("scene"));
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.activity, None);
        assert_eq!(ctx.capability, CapabilityLevel::L2);
        assert!(!ctx.is_dirty);

        let ctx = extract_with("*scene.blend - Blender 4.3", policy(true, false, false))
            .expect("project-only dirty context");
        assert_eq!(ctx.project.as_deref(), Some("scene"));
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.activity, None, "activity detail suppressed");
        assert!(ctx.is_dirty, "dirty flag is not detail text");
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        // File only.
        let ctx = extract_with("scene.blend - Blender 4.3", policy(false, true, false))
            .expect("file-only clean context");
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.file.as_deref(), Some("scene.blend"));
        assert_eq!(ctx.activity, None);
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        // Activity only: a clean file yields nothing safe to show.
        assert_eq!(
            extract_with("scene.blend - Blender 4.3", policy(false, false, true)),
            None
        );
        let ctx = extract_with("*scene.blend - Blender 4.3", policy(false, false, true))
            .expect("activity-only dirty context");
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.activity.as_deref(), Some("Unsaved scene"));
        assert!(ctx.is_dirty);
        assert_eq!(ctx.capability, CapabilityLevel::L1);

        let ctx = extract_with("Blender Render", policy(false, false, true))
            .expect("activity-only render context");
        assert_eq!(ctx.activity.as_deref(), Some("Rendering"));
        assert_eq!(ctx.capability, CapabilityLevel::L1);

        let ctx = extract_with("Blender", policy(false, false, true))
            .expect("activity-only bare context");
        assert_eq!(ctx.activity.as_deref(), Some("New scene"));
        assert_eq!(ctx.capability, CapabilityLevel::L1);

        // Project+file without activity detail: dirty flag kept, text suppressed.
        let ctx = extract_with("*scene.blend - Blender 4.3", policy(true, true, false))
            .expect("project+file dirty context");
        assert_eq!(ctx.project.as_deref(), Some("scene"));
        assert_eq!(ctx.file.as_deref(), Some("scene.blend"));
        assert_eq!(ctx.activity, None);
        assert!(ctx.is_dirty);
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        // Render/auxiliary/unsaved detail is fully suppressed without the flag.
        for title in ["Blender Render", "Blender Preferences", "Blender*", "(Unsaved) - Blender 5.0"] {
            assert_eq!(
                extract_with(title, policy(true, true, false)),
                None,
                "title: {title}"
            );
        }
    }

    #[test]
    fn sensitive_filenames_are_blocked() {
        let blocked = [
            r"Blender [C:\vault\secret_keys.blend]",
            "secret_keys.blend - Blender 4.3",
            "password.blend - Blender 5.0",
            r"Blender [C:\vault\my_password_notes.blend]",
            "alice@example.com.blend - Blender 4.3",
        ];
        for title in blocked {
            assert_eq!(extract_full(title), None, "title should be blocked: {title}");
        }

        let token = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        let token_title = format!("{token}.blend - Blender 4.3");
        assert_eq!(extract_full(&token_title), None, "token filename should be blocked");

        // A dirty sensitive file keeps only the generic unsaved detail.
        let ctx = extract_full("*secret_keys.blend - Blender 4.3")
            .expect("dirty sensitive file keeps generic detail");
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.activity.as_deref(), Some("Unsaved scene"));
        assert!(ctx.is_dirty);
        assert_eq!(ctx.capability, CapabilityLevel::L1);
        assert!(
            !format!("{ctx:?}").contains("secret_keys"),
            "sensitive name leaked: {ctx:?}"
        );
    }

    #[test]
    fn directory_paths_are_stripped_completely() {
        let cases: &[&str] = &[
            r"Blender [C:\Users\alice\Projects\scene.blend]",
            r"C:\Users\alice\secret_keys\scene.blend - Blender 4.3",
            r"Blender [\\server\share\shot.blend]",
        ];
        for title in cases {
            let ctx = extract_full(title).unwrap_or_else(|| panic!("no context for {title}"));
            assert!(ctx.project.is_some(), "title: {title}");
            assert!(ctx.file.is_some(), "title: {title}");
            let debug = format!("{ctx:?}");
            for leaked in ["alice", "Users", "Projects", "server", "share", "secret_keys"] {
                assert!(!debug.contains(leaked), "title {title} leaked {leaked}: {debug}");
            }
        }

        let token = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        let title = format!(r"C:\{token}\scene.blend - Blender 4.3");
        let ctx = extract_full(&title).expect("basename survives token directory");
        assert_eq!(ctx.file.as_deref(), Some("scene.blend"));
        assert!(
            !format!("{ctx:?}").contains(&token[..24]),
            "directory token leaked: {ctx:?}"
        );
    }

    #[test]
    fn invalid_or_unrelated_titles_return_none() {
        for title in [
            "",
            "Unrelated Window Title",
            "Blender UnknownWindow",
            "Blender 4.3 SomethingElse",
            "notes.txt - Blender 4.3",
            r"Blender [C:\path\image.png]",
            r"Blender [C:\path\.blend]",
        ] {
            assert_eq!(extract_full(title), None, "title: {title:?}");
        }

        // A non-.blend dash candidate still reports only generic dirty state.
        let ctx = extract_full("*notes.txt - Blender 4.3")
            .expect("dirty non-blend dash candidate keeps generic detail");
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.activity.as_deref(), Some("Unsaved scene"));
        assert!(ctx.is_dirty);
        assert_eq!(ctx.capability, CapabilityLevel::L1);

        // Extractor does not fire for other applications even with Blender titles.
        let other = BlenderExtractor.extract(&ContextInput {
            profile_id: "vscode",
            exe_name: "Code.exe",
            window_title: "scene.blend - Blender 4.3",
            privacy: ContextPrivacy::full(),
        });
        assert_eq!(other, None);
    }

    #[test]
    fn title_case_and_whitespace_are_normalized() {
        let ctx = extract_full("  scene.blend\n-\tBlender   4.3  ")
            .expect("whitespace-normalized dash title");
        assert_eq!(ctx.project.as_deref(), Some("scene"));
        assert_eq!(ctx.file.as_deref(), Some("scene.blend"));

        let ctx = extract_full(r"BLENDER [C:\P\SCENE.BLEND]").expect("uppercase bracket title");
        assert_eq!(ctx.project.as_deref(), Some("SCENE"));
        assert_eq!(ctx.file.as_deref(), Some("SCENE.BLEND"));
        assert!(!ctx.is_dirty);
    }
}
