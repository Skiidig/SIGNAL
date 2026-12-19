//! VS Code family rich context extractor (VS Code, VS Code Insiders, Cursor, Windsurf).
//!
//! Parses Windows VS Code-family window titles such as
//! `main.rs - SIGNAL - Visual Studio Code`, remote variants
//! (`main.rs - SIGNAL - WSL: Ubuntu - Visual Studio Code`), diff titles
//! (`a.ts ↔ b.ts - SIGNAL - Visual Studio Code`), special views
//! (`Welcome`/`Settings`/…) and editor-only titles. Extraction is pure and
//! fail-closed: every emitted field is rebuilt only from privacy-filtered,
//! sanitized parts and passed through [`finalize_context`].

use crate::context::{
    finalize_context, is_sensitive_filename, is_sensitive_segment, normalize_title, safe_basename,
    sanitize_project_name, ContextExtractor, ContextInput, RichContext,
};
use crate::model::CapabilityLevel;

#[derive(Clone, Copy, Debug, Default)]
pub struct VsCodeFamilyExtractor;

const PROFILE_IDS: &[&str] = &["vscode", "vscode-insiders", "cursor", "windsurf"];
const EXECUTABLES: &[&str] = &[
    "code.exe",
    "code - insiders.exe",
    "cursor.exe",
    "windsurf.exe",
];
/// Title suffixes, longest first so `Visual Studio Code - Insiders` wins over
/// `Visual Studio Code`.
const EDITOR_SUFFIXES: &[&str] = &[
    "visual studio code - insiders",
    "visual studio code insiders",
    "visual studio code",
    "cursor",
    "windsurf",
];

fn contains_ci(list: &[&str], value: &str) -> bool {
    let value = value.trim();
    list.iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(value))
}

/// Strip a known editor suffix (` - <Editor>`), returning the remainder.
/// Returns `Some("")` for editor-only titles and `None` when the title does
/// not end with a VS Code-family editor name.
fn strip_editor_suffix(title: &str) -> Option<&str> {
    let lower = title.to_ascii_lowercase();
    for suffix in EDITOR_SUFFIXES {
        if lower == *suffix {
            return Some("");
        }
        if let Some(prefix) = lower.strip_suffix(suffix) {
            if let Some(rest) = prefix.strip_suffix(" - ") {
                // ASCII lowercasing preserves byte offsets.
                return Some(&title[..rest.len()]);
            }
        }
    }
    None
}

/// Generic remote-kind label for a separate title segment such as
/// `WSL: Ubuntu`, `SSH: devbox` or `Dev Container: Python`. Only the kind is
/// ever reported; hostnames/distro names are never emitted.
fn remote_kind_segment(segment: &str) -> Option<&'static str> {
    let lower = segment
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim()
        .to_ascii_lowercase();
    if lower.starts_with("dev container") {
        Some("Dev Container")
    } else if lower.starts_with("codespaces") {
        Some("Codespaces")
    } else if lower.starts_with("wsl:") || lower == "wsl" || lower.starts_with("wsl -") {
        Some("WSL")
    } else if lower.starts_with("ssh:") || lower == "ssh" || lower.starts_with("ssh -") {
        Some("SSH")
    } else if lower.starts_with("remote:") {
        Some("Remote")
    } else {
        None
    }
}

/// Looser remote detection used only inside a bracketed workspace suffix
/// (`SIGNAL [WSL: Ubuntu]`), where the bracket content is remote context.
fn remote_kind_loose(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("dev container") {
        Some("Dev Container")
    } else if lower.contains("codespaces") {
        Some("Codespaces")
    } else if lower.contains("wsl") {
        Some("WSL")
    } else if lower.contains("ssh") {
        Some("SSH")
    } else if lower.contains("remote") {
        Some("Remote")
    } else {
        None
    }
}

/// Split a trailing ` [<remote>]` bracket off a workspace segment.
fn strip_remote_bracket(segment: &str) -> (&str, Option<&'static str>) {
    if let Some(open) = segment.rfind(" [") {
        let after = &segment[open + 2..];
        if let Some(inside) = after.strip_suffix(']') {
            if let Some(kind) = remote_kind_loose(inside) {
                return (&segment[..open], Some(kind));
            }
        }
    }
    (segment, None)
}

fn special_label(segment: &str) -> Option<&'static str> {
    let lower = segment.trim().to_ascii_lowercase();
    match lower.as_str() {
        "welcome" | "getting started" => Some("Welcome"),
        "settings" => Some("Settings"),
        "extensions" => Some("Extensions"),
        _ if lower == "keyboard shortcuts"
            || lower.starts_with("keyboard shortcuts ")
            || lower.starts_with("keyboard shortcuts:") =>
        {
            Some("Keyboard Shortcuts")
        }
        _ if lower.starts_with("release notes") => Some("Release Notes"),
        _ => None,
    }
}

/// Strip dirty markers (`● ` / `*`) from the front of a file segment.
fn strip_dirty(segment: &str) -> (&str, bool) {
    let mut rest = segment.trim();
    let mut dirty = false;
    loop {
        if let Some(stripped) = rest.strip_prefix('●') {
            dirty = true;
            rest = stripped.trim_start();
        } else if let Some(stripped) = rest.strip_prefix('*') {
            dirty = true;
            rest = stripped.trim_start();
        } else {
            break;
        }
    }
    (rest, dirty)
}

fn is_untitled(segment: &str) -> bool {
    let lower = segment.trim().to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("untitled") else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    match rest.strip_prefix('-') {
        Some(digits) => !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

/// Extract a safe file basename, suppressing sensitive filenames outright.
fn clean_file(segment: &str) -> Option<String> {
    let trimmed = segment.trim();
    if trimmed.is_empty() || is_sensitive_filename(trimmed) {
        return None;
    }
    safe_basename(trimmed)
}

/// Extract a safe workspace/project name: paths, emails, tokens and sensitive
/// segments are rejected entirely rather than basename-stripped.
fn clean_project(segment: &str) -> Option<String> {
    let trimmed = segment.trim();
    // A colon can only come from a drive-relative path or a remote/host
    // string here; real Windows folder names never contain one.
    if trimmed.is_empty() || trimmed.contains(':') || is_sensitive_segment(trimmed) {
        return None;
    }
    sanitize_project_name(trimmed)
}

/// For a lone `<segment> - <Editor>` title, decide whether the segment is an
/// active file (no folder open) or the opened workspace (no active file).
fn looks_like_file_single(segment: &str) -> bool {
    if is_untitled(segment) {
        return true;
    }
    if segment.contains('\\') || segment.contains('/') {
        // A path in the lone slot: a basename with an extension is a file, a
        // bare directory path is a workspace (rejected by clean_project).
        let base = segment.rsplit(['\\', '/']).next().unwrap_or(segment);
        return base.contains('.');
    }
    segment.contains('.')
}

struct FirstSegment {
    special: Option<&'static str>,
    file: Option<String>,
    is_diff: bool,
    is_dirty: bool,
}

/// Parse a diff title segment (`a.ts ↔ b.ts`). Returns the emitted file: the
/// modified (right) side's safe basename, or `None` when either side is
/// empty, sensitive, or unsafe (fail-closed — the other side is not leaked
/// either). The dirty flag covers markers on either side.
fn parse_diff(segment: &str) -> Option<(Option<String>, bool)> {
    let (left_raw, right_raw) = if let Some((left, right)) = segment.split_once('↔') {
        (left, right)
    } else if let Some((left, right)) = segment.split_once(" <-> ") {
        (left, right)
    } else {
        return None;
    };
    let (left, left_dirty) = strip_dirty(left_raw.trim());
    let (right, right_dirty) = strip_dirty(right_raw.trim());
    let dirty = left_dirty || right_dirty;
    if left.is_empty() || right.is_empty() {
        return Some((None, dirty));
    }
    let left_file = clean_file(left);
    let right_file = clean_file(right);
    let file = match (left_file, right_file) {
        (Some(_), right) => right,
        _ => None,
    };
    Some((file, dirty))
}

/// Classify the first (file-side) segment of a title.
fn classify_first(raw: &str) -> FirstSegment {
    let (cleaned, dirty) = strip_dirty(raw);
    if let Some(special) = special_label(cleaned) {
        return FirstSegment {
            special: Some(special),
            file: None,
            is_diff: false,
            is_dirty: false,
        };
    }
    if let Some((file, diff_dirty)) = parse_diff(cleaned) {
        return FirstSegment {
            special: None,
            file,
            is_diff: true,
            is_dirty: diff_dirty,
        };
    }
    FirstSegment {
        special: None,
        file: clean_file(cleaned),
        is_diff: false,
        is_dirty: dirty,
    }
}

/// Map a safe emitted file's extension to a lowercase language tag. Called
/// only with an already-emitted (non-sensitive) basename.
fn language_for_file(file: &str) -> Option<&'static str> {
    if is_sensitive_filename(file) {
        return None;
    }
    let (_, ext) = file.rsplit_once('.')?;
    let tag = match ext.to_ascii_lowercase().as_str() {
        "rs" => "rust",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" => "python",
        "go" => "go",
        "json" => "json",
        "toml" => "toml",
        "md" | "markdown" => "markdown",
        "css" | "scss" => "css",
        "html" | "htm" => "html",
        "c" | "h" => "c",
        "cpp" | "hpp" | "cc" | "cxx" | "hxx" => "cpp",
        "cs" => "csharp",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "sql" => "sql",
        "yaml" | "yml" => "yaml",
        "sh" | "ps1" => "shell",
        _ => return None,
    };
    Some(tag)
}

impl ContextExtractor for VsCodeFamilyExtractor {
    fn id(&self) -> &'static str {
        "vscode-family"
    }

    fn matches(&self, profile_id: &str, exe_name: &str) -> bool {
        contains_ci(PROFILE_IDS, profile_id) || contains_ci(EXECUTABLES, exe_name)
    }

    fn extract(&self, input: &ContextInput<'_>) -> Option<RichContext> {
        if !self.matches(input.profile_id, input.exe_name) {
            return None;
        }
        let privacy = input.privacy;
        if !privacy.any_enabled() {
            return None;
        }

        let normalized = normalize_title(input.window_title);
        // Unify em/en-dash separators with the hyphen separator.
        let title = normalized.replace(['\u{2014}', '\u{2013}'], "-");
        let remainder = strip_editor_suffix(&title)?;

        if remainder.trim().is_empty() {
            // Editor-only title: minimal generic activity, and only when the
            // owner opted into activity detail.
            if !privacy.show_activity_detail {
                return None;
            }
            return finalize_context(RichContext {
                details: Some("Code editor".to_string()),
                activity: Some("Code editor".to_string()),
                capability: CapabilityLevel::L1,
                ..RichContext::default()
            });
        }

        let mut segments: Vec<&str> = remainder
            .split(" - ")
            .map(str::trim)
            .filter(|segment| !segment.is_empty())
            .collect();
        if segments.is_empty() {
            return None;
        }

        // Pop a trailing remote segment (`WSL: Ubuntu`, `SSH: host`,
        // `Dev Container: …`, optionally preceded by a bare `Remote`).
        let mut remote_kind: Option<&'static str> = None;
        if segments.len() >= 2 {
            if let Some(kind) = remote_kind_segment(segments[segments.len() - 1]) {
                remote_kind = Some(kind);
                segments.pop();
                let bare_remote = segments
                    .last()
                    .is_some_and(|segment| segment.trim().eq_ignore_ascii_case("remote"));
                if bare_remote && segments.len() >= 2 {
                    segments.pop();
                }
            }
        }

        let mut special: Option<&'static str> = None;
        let mut file_candidate: Option<String> = None;
        let mut is_diff = false;
        let mut dirty_detected = false;
        let mut workspace_raw: Option<String> = None;

        if segments.len() == 1 {
            let segment = segments[0];
            let (cleaned, dirty) = strip_dirty(segment);
            let (base, bracket_kind) = strip_remote_bracket(cleaned);
            if bracket_kind.is_some() {
                // `<workspace> [<remote>] - <Editor>`: folder open only.
                remote_kind = remote_kind.or(bracket_kind);
                workspace_raw = Some(base.to_string());
            } else if let Some(label) = special_label(base) {
                special = Some(label);
            } else if let Some((file, diff_dirty)) = parse_diff(base) {
                file_candidate = file;
                is_diff = true;
                dirty_detected = diff_dirty;
            } else if looks_like_file_single(base) {
                file_candidate = clean_file(base);
                dirty_detected = dirty;
            } else {
                workspace_raw = Some(base.to_string());
            }
        } else {
            // `<file> - <workspace>` core: everything after the first segment
            // is the workspace (which may itself contain " - ").
            let joined = segments[1..].join(" - ");
            let (workspace_base, bracket_kind) = strip_remote_bracket(&joined);
            remote_kind = remote_kind.or(bracket_kind);
            workspace_raw = Some(workspace_base.to_string());

            let first = classify_first(segments[0]);
            special = first.special;
            file_candidate = first.file;
            is_diff = first.is_diff;
            dirty_detected = first.is_dirty;
        }

        // Privacy gates: fields are rebuilt only from allowed, sanitized parts.
        let project = if privacy.show_project_name {
            workspace_raw.as_deref().and_then(clean_project)
        } else {
            None
        };
        let file = if privacy.show_file_name {
            file_candidate
        } else {
            None
        };
        let language_or_tag = file
            .as_deref()
            .and_then(language_for_file)
            .map(str::to_string);

        let primary_activity: Option<&'static str> = special.or(if is_diff {
            Some("Comparing files")
        } else {
            None
        });
        let sub_activity: Option<&'static str> = remote_kind.or(if dirty_detected {
            Some("Unsaved changes")
        } else {
            None
        });
        let activity: Option<String> = if privacy.show_activity_detail {
            primary_activity.or(sub_activity).map(str::to_string)
        } else {
            None
        };

        let details: Option<String> = if let Some(file_name) = &file {
            if is_diff && privacy.show_activity_detail {
                Some(format!("Comparing {file_name}"))
            } else {
                Some(format!("Editing {file_name}"))
            }
        } else if let Some(primary) = primary_activity.filter(|_| privacy.show_activity_detail) {
            Some(primary.to_string())
        } else if let Some(project_name) = &project {
            Some(format!("Working in {project_name}"))
        } else {
            sub_activity
                .filter(|_| privacy.show_activity_detail)
                .map(str::to_string)
        };

        let state: Option<String> = if project.is_some()
            && (file.is_some() || (privacy.show_activity_detail && primary_activity.is_some()))
        {
            project
                .as_ref()
                .map(|project_name| format!("Workspace: {project_name}"))
        } else if privacy.show_activity_detail && (file.is_some() || project.is_some()) {
            sub_activity.map(str::to_string)
        } else {
            None
        };

        let capability = if project.is_some() || file.is_some() {
            CapabilityLevel::L2
        } else {
            CapabilityLevel::L1
        };

        let mut ctx = finalize_context(RichContext {
            details,
            state,
            project,
            file,
            activity,
            language_or_tag,
            is_dirty: dirty_detected && privacy.show_activity_detail,
            capability,
        })?;
        if ctx.project.is_none() && ctx.file.is_none() {
            ctx.capability = CapabilityLevel::L1;
        }
        Some(ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{ContextInput, ContextPrivacy};

    fn extract(
        profile_id: &str,
        exe_name: &str,
        title: &str,
        privacy: ContextPrivacy,
    ) -> Option<RichContext> {
        VsCodeFamilyExtractor.extract(&ContextInput {
            profile_id,
            exe_name,
            window_title: title,
            privacy,
        })
    }

    fn full(title: &str) -> Option<RichContext> {
        extract("vscode", "Code.exe", title, ContextPrivacy::full())
    }

    fn combined(ctx: &RichContext) -> String {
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
        .join("|")
    }

    fn assert_not_leaked(ctx: &RichContext, needle: &str) {
        assert!(
            !combined(ctx).contains(needle),
            "leaked {needle:?} in {:?}",
            combined(ctx)
        );
    }

    #[test]
    fn matches_all_four_editors_case_insensitively() {
        let extractor = VsCodeFamilyExtractor;
        for (profile, exe) in [
            ("vscode", "Code.exe"),
            ("VSCODE", "CODE.EXE"),
            ("vscode-insiders", "Code - Insiders.exe"),
            ("VsCode-Insiders", "code - insiders.EXE"),
            ("cursor", "Cursor.exe"),
            ("CURSOR", "cursor.EXE"),
            ("windsurf", "Windsurf.exe"),
            ("Windsurf", "WINDSURF.EXE"),
        ] {
            assert!(extractor.matches(profile, exe), "{profile}/{exe}");
        }
        // Either signal alone is enough.
        assert!(extractor.matches("vscode", ""));
        assert!(extractor.matches("", "Cursor.exe"));
        assert!(extractor.matches("  windsurf  ", "other.exe"));
        for (profile, exe) in [
            ("blender", "blender.exe"),
            ("zed", "zed.exe"),
            ("code", "Code"),
            ("", ""),
            ("visual-studio-code", "devenv.exe"),
        ] {
            assert!(!extractor.matches(profile, exe), "{profile}/{exe}");
        }
        assert_eq!(extractor.id(), "vscode-family");
    }

    #[test]
    fn standard_title_all_four_editors() {
        for (profile, exe, editor) in [
            ("vscode", "Code.exe", "Visual Studio Code"),
            (
                "vscode-insiders",
                "Code - Insiders.exe",
                "Visual Studio Code - Insiders",
            ),
            ("cursor", "Cursor.exe", "Cursor"),
            ("windsurf", "Windsurf.exe", "Windsurf"),
        ] {
            let title = format!("main.rs - SIGNAL - {editor}");
            let ctx = extract(profile, exe, &title, ContextPrivacy::full())
                .unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.file.as_deref(), Some("main.rs"), "{title}");
            assert_eq!(ctx.project.as_deref(), Some("SIGNAL"), "{title}");
            assert_eq!(ctx.details.as_deref(), Some("Editing main.rs"), "{title}");
            assert_eq!(ctx.state.as_deref(), Some("Workspace: SIGNAL"), "{title}");
            assert_eq!(ctx.activity, None, "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("rust"), "{title}");
            assert!(!ctx.is_dirty, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
        }
    }

    #[test]
    fn folder_open_without_file_and_file_without_folder() {
        let folder = full("SIGNAL - Visual Studio Code").expect("folder title");
        assert_eq!(folder.project.as_deref(), Some("SIGNAL"));
        assert_eq!(folder.file, None);
        assert_eq!(folder.details.as_deref(), Some("Working in SIGNAL"));
        assert_eq!(folder.state, None);
        assert_eq!(folder.language_or_tag, None);
        assert_eq!(folder.capability, CapabilityLevel::L2);

        let file_only = full("main.rs - Visual Studio Code").expect("file title");
        assert_eq!(file_only.file.as_deref(), Some("main.rs"));
        assert_eq!(file_only.project, None);
        assert_eq!(file_only.details.as_deref(), Some("Editing main.rs"));
        assert_eq!(file_only.capability, CapabilityLevel::L2);

        let txt = full("notes.txt - Visual Studio Code").expect("txt title");
        assert_eq!(txt.file.as_deref(), Some("notes.txt"));
        assert_eq!(txt.language_or_tag, None);
    }

    #[test]
    fn em_and_en_dash_separators() {
        for title in [
            "main.rs \u{2014} SIGNAL \u{2014} Visual Studio Code",
            "main.rs \u{2013} SIGNAL \u{2013} Visual Studio Code",
        ] {
            let ctx = full(title).unwrap_or_else(|| panic!("no context for {title:?}"));
            assert_eq!(ctx.file.as_deref(), Some("main.rs"), "{title:?}");
            assert_eq!(ctx.project.as_deref(), Some("SIGNAL"), "{title:?}");
        }
        let swapped = full("main.rs - SIGNAL \u{2014} Cursor").expect("mixed dash");
        assert_eq!(swapped.file.as_deref(), Some("main.rs"));
        assert_eq!(swapped.project.as_deref(), Some("SIGNAL"));
    }

    #[test]
    fn remote_titles_report_kind_only() {
        for (title, kind) in [
            ("main.rs - SIGNAL - WSL: Ubuntu - Visual Studio Code", "WSL"),
            ("main.rs - SIGNAL - SSH: devbox - Cursor", "SSH"),
            (
                "main.rs - SIGNAL - Dev Container: Python - Windsurf",
                "Dev Container",
            ),
            ("main.rs - SIGNAL [WSL: Ubuntu] - Visual Studio Code", "WSL"),
            ("main.rs - SIGNAL [SSH: devbox] - Visual Studio Code", "SSH"),
        ] {
            let ctx = full(title).unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.activity.as_deref(), Some(kind), "{title}");
            assert_eq!(ctx.project.as_deref(), Some("SIGNAL"), "{title}");
            assert_eq!(ctx.file.as_deref(), Some("main.rs"), "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
        }
        // Host/distro details never leak.
        let ssh = full("main.rs - SIGNAL - SSH: devbox.internal - Cursor").expect("ssh");
        assert_not_leaked(&ssh, "devbox");
        assert_not_leaked(&ssh, "internal");
        let wsl = full("SIGNAL - WSL: Ubuntu - Visual Studio Code").expect("wsl folder");
        assert_eq!(wsl.project.as_deref(), Some("SIGNAL"));
        assert_eq!(wsl.activity.as_deref(), Some("WSL"));
        assert_eq!(wsl.state.as_deref(), Some("WSL"));
        assert_eq!(wsl.file, None);
    }

    #[test]
    fn dirty_markers_are_stripped_and_gated_on_activity_detail() {
        for title in [
            "\u{25CF} main.rs - SIGNAL - Visual Studio Code",
            "*main.rs - SIGNAL - Visual Studio Code",
            "\u{25CF}main.rs - SIGNAL - Visual Studio Code",
        ] {
            let ctx = full(title).unwrap_or_else(|| panic!("no context for {title:?}"));
            assert_eq!(ctx.file.as_deref(), Some("main.rs"), "{title:?}");
            assert!(ctx.is_dirty, "{title:?}");
            assert_eq!(
                ctx.activity.as_deref(),
                Some("Unsaved changes"),
                "{title:?}"
            );
            assert_not_leaked(&ctx, "\u{25CF}");
        }
        // Without activity detail the dirty flag and marker are omitted.
        let privacy = ContextPrivacy {
            show_project_name: true,
            show_file_name: true,
            show_activity_detail: false,
        };
        let ctx = extract(
            "vscode",
            "Code.exe",
            "\u{25CF} main.rs - SIGNAL - Visual Studio Code",
            privacy,
        )
        .expect("no activity detail");
        assert!(!ctx.is_dirty);
        assert_eq!(ctx.activity, None);
        assert_eq!(ctx.file.as_deref(), Some("main.rs"));
    }

    #[test]
    fn special_views() {
        for (title, label) in [
            ("Welcome - Visual Studio Code", "Welcome"),
            ("Settings - Visual Studio Code", "Settings"),
            (
                "Keyboard Shortcuts - Visual Studio Code",
                "Keyboard Shortcuts",
            ),
            ("Extensions - Visual Studio Code", "Extensions"),
            ("Release Notes: 1.85 - Visual Studio Code", "Release Notes"),
            ("Release Notes - Visual Studio Code", "Release Notes"),
        ] {
            let ctx = full(title).unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.activity.as_deref(), Some(label), "{title}");
            assert_eq!(ctx.details.as_deref(), Some(label), "{title}");
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.language_or_tag, None, "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
        }
        // Special view with a workspace keeps the project (L2).
        let ctx = full("Welcome - SIGNAL - Visual Studio Code").expect("welcome+ws");
        assert_eq!(ctx.project.as_deref(), Some("SIGNAL"));
        assert_eq!(ctx.state.as_deref(), Some("Workspace: SIGNAL"));
        assert_eq!(ctx.details.as_deref(), Some("Welcome"));
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        let settings = full("Settings - SIGNAL - Cursor").expect("settings+ws");
        assert_eq!(settings.activity.as_deref(), Some("Settings"));
        assert_eq!(settings.project.as_deref(), Some("SIGNAL"));
    }

    #[test]
    fn untitled_files() {
        let ctx = full("Untitled-1 - SIGNAL - Visual Studio Code").expect("untitled+ws");
        assert_eq!(ctx.file.as_deref(), Some("Untitled-1"));
        assert_eq!(ctx.project.as_deref(), Some("SIGNAL"));
        assert_eq!(ctx.language_or_tag, None);
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        let lone = full("Untitled-2 - Cursor").expect("untitled lone");
        assert_eq!(lone.file.as_deref(), Some("Untitled-2"));
        assert_eq!(lone.project, None);
    }

    #[test]
    fn diff_titles_emit_modified_file_only() {
        let ctx = full("a.ts \u{2194} b.ts - SIGNAL - Visual Studio Code").expect("diff");
        assert_eq!(ctx.file.as_deref(), Some("b.ts"));
        assert_eq!(ctx.project.as_deref(), Some("SIGNAL"));
        assert_eq!(ctx.activity.as_deref(), Some("Comparing files"));
        assert_eq!(ctx.details.as_deref(), Some("Comparing b.ts"));
        assert_eq!(ctx.language_or_tag.as_deref(), Some("typescript"));
        assert_eq!(ctx.capability, CapabilityLevel::L2);

        // Path-carrying diff sides collapse to basenames.
        let paths =
            full("C:\\Users\\alice\\a.ts \u{2194} /home/alice/b.ts - SIGNAL - Visual Studio Code")
                .expect("diff paths");
        assert_eq!(paths.file.as_deref(), Some("b.ts"));
        assert_not_leaked(&paths, "alice");
        assert_not_leaked(&paths, "C:");

        // A sensitive side suppresses the file (and language) entirely.
        let sensitive =
            full(".env \u{2194} .env.local - SIGNAL - Visual Studio Code").expect("diff env");
        assert_eq!(sensitive.file, None);
        assert_eq!(sensitive.language_or_tag, None);
        assert_eq!(sensitive.project.as_deref(), Some("SIGNAL"));
        assert_eq!(sensitive.details.as_deref(), Some("Comparing files"));
        assert_not_leaked(&sensitive, ".env");
    }

    #[test]
    fn editor_only_titles() {
        for title in [
            "Visual Studio Code",
            "Visual Studio Code - Insiders",
            "Cursor",
            "Windsurf",
        ] {
            assert_eq!(
                full(title).map(|c| c.capability),
                Some(CapabilityLevel::L1),
                "{title}"
            );
            let ctx = full(title).expect("editor only full");
            assert_eq!(ctx.activity.as_deref(), Some("Code editor"), "{title}");
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(
                extract("vscode", "Code.exe", title, ContextPrivacy::strict()),
                None,
                "{title}"
            );
            // Project/file opt-ins alone do not resurrect editor-only titles.
            let pw = ContextPrivacy {
                show_project_name: true,
                show_file_name: true,
                show_activity_detail: false,
            };
            assert_eq!(extract("vscode", "Code.exe", title, pw), None, "{title}");
        }
    }

    #[test]
    fn sensitive_files_never_emitted() {
        for name in [
            ".env",
            ".env.local",
            ".env.production",
            "server.pem",
            "tls.key",
            "id_rsa",
            "id_ed25519.pub",
            "credentials.json",
            "secrets.yaml",
            "api_key_backup.json",
            "my_password_notes.txt",
            "service-account-prod.json",
            "kubeconfig",
            "vault.kdbx",
            "auth.json",
        ] {
            let title = format!("{name} - SIGNAL - Visual Studio Code");
            let ctx = full(&title).unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.language_or_tag, None, "{title}");
            assert_eq!(ctx.project.as_deref(), Some("SIGNAL"), "{title}");
            assert_not_leaked(&ctx, name);
        }
        // Dirty sensitive file: marker may show as generic activity, name not.
        let dirty = full("\u{25CF} .env.local - SIGNAL - Visual Studio Code").expect("dirty env");
        assert_eq!(dirty.file, None);
        assert!(dirty.is_dirty);
        assert_not_leaked(&dirty, ".env");
    }

    #[test]
    fn full_paths_never_leak() {
        // File slot carrying a path collapses to the basename.
        for title in [
            "C:\\Users\\alice\\dev\\main.rs - SIGNAL - Visual Studio Code",
            "/home/alice/dev/main.rs - SIGNAL - Visual Studio Code",
            "\\\\server\\share\\main.rs - SIGNAL - Visual Studio Code",
        ] {
            let ctx = full(title).unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.file.as_deref(), Some("main.rs"), "{title}");
            assert_not_leaked(&ctx, "alice");
            assert_not_leaked(&ctx, "dev");
            assert_not_leaked(&ctx, "server");
            assert_not_leaked(&ctx, "\\");
            assert_not_leaked(&ctx, "/home");
        }
        // Workspace slot carrying a path is rejected whole (no basename leak).
        for title in [
            "main.rs - C:\\Users\\alice\\SIGNAL - Visual Studio Code",
            "main.rs - /home/alice/SIGNAL - Visual Studio Code",
            "main.rs - \\\\server\\share\\SIGNAL - Visual Studio Code",
            "main.rs - ../SIGNAL - Visual Studio Code",
            "main.rs - C:SIGNAL - Visual Studio Code",
        ] {
            let ctx = full(title).unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.file.as_deref(), Some("main.rs"), "{title}");
            assert_eq!(ctx.state, None, "{title}");
            assert_not_leaked(&ctx, "alice");
            assert_not_leaked(&ctx, "Users");
            assert_not_leaked(&ctx, "server");
        }
    }

    #[test]
    fn token_and_email_segments_are_suppressed() {
        let token = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        let file_title = format!("{token} - SIGNAL - Visual Studio Code");
        let ctx = full(&file_title).expect("token file");
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.project.as_deref(), Some("SIGNAL"));
        assert_not_leaked(&ctx, "abcdefghijklmnopqrstuvwx");

        let ws_title = format!("main.rs - {token} - Visual Studio Code");
        let ctx = full(&ws_title).expect("token workspace");
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.file.as_deref(), Some("main.rs"));
        assert_not_leaked(&ctx, "abcdefghijklmnopqrstuvwx");

        let email = full("main.rs - alice@example.com - Visual Studio Code").expect("email ws");
        assert_eq!(email.project, None);
        assert_eq!(email.file.as_deref(), Some("main.rs"));
        assert_not_leaked(&email, "alice@example.com");
        assert_not_leaked(&email, "@");

        let email_file =
            full("alice@example.com - SIGNAL - Visual Studio Code").expect("email file");
        assert_eq!(email_file.file, None);
        assert_not_leaked(&email_file, "@");
    }

    #[test]
    fn unicode_and_bidi_titles() {
        let ctx = full("main.rs\u{202E}\u{200B} - SIGNAL\u{2060} - Visual Studio Code")
            .expect("bidi title");
        assert_eq!(ctx.file.as_deref(), Some("main.rs"));
        assert_eq!(ctx.project.as_deref(), Some("SIGNAL"));

        let unicode = full("\u{7B14}\u{8BB0}.rs - \u{30D7}\u{30ED}\u{30B8}\u{30A7}\u{30AF}\u{30C8} - Visual Studio Code")
            .expect("unicode title");
        assert_eq!(unicode.file.as_deref(), Some("\u{7B14}\u{8BB0}.rs"));
        assert_eq!(
            unicode.project.as_deref(),
            Some("\u{30D7}\u{30ED}\u{30B8}\u{30A7}\u{30AF}\u{30C8}")
        );
        assert_eq!(unicode.language_or_tag.as_deref(), Some("rust"));
    }

    #[test]
    fn language_tags_from_extensions() {
        for (file, tag) in [
            ("main.rs", "rust"),
            ("app.ts", "typescript"),
            ("app.tsx", "typescript"),
            ("app.js", "javascript"),
            ("app.jsx", "javascript"),
            ("script.py", "python"),
            ("main.go", "go"),
            ("config.json", "json"),
            ("Cargo.toml", "toml"),
            ("README.md", "markdown"),
            ("styles.css", "css"),
            ("styles.scss", "css"),
            ("index.html", "html"),
            ("main.c", "c"),
            ("main.h", "c"),
            ("main.cpp", "cpp"),
            ("main.hpp", "cpp"),
            ("Program.cs", "csharp"),
            ("Main.java", "java"),
            ("Main.kt", "kotlin"),
            ("query.sql", "sql"),
            ("config.yaml", "yaml"),
            ("config.yml", "yaml"),
            ("deploy.sh", "shell"),
            ("deploy.ps1", "shell"),
            ("MAIN.RS", "rust"),
        ] {
            let title = format!("{file} - SIGNAL - Visual Studio Code");
            let ctx = full(&title).unwrap_or_else(|| panic!("no context for {title}"));
            assert_eq!(ctx.language_or_tag.as_deref(), Some(tag), "{title}");
        }
        // Unknown extension: no tag, but the file itself is still emitted.
        let ctx = full("notes.txt - SIGNAL - Visual Studio Code").expect("txt");
        assert_eq!(ctx.file.as_deref(), Some("notes.txt"));
        assert_eq!(ctx.language_or_tag, None);
    }

    #[test]
    fn non_matching_inputs_return_none() {
        assert_eq!(
            extract(
                "blender",
                "blender.exe",
                "main.rs - SIGNAL - Visual Studio Code",
                ContextPrivacy::full()
            ),
            None
        );
        assert_eq!(
            extract(
                "",
                "",
                "main.rs - SIGNAL - Visual Studio Code",
                ContextPrivacy::full()
            ),
            None
        );
        // Matching profile but a foreign editor suffix.
        assert_eq!(full("main.rs - SIGNAL - Notepad"), None);
        assert_eq!(full("main.rs - SIGNAL"), None);
        assert_eq!(full(""), None);
        assert_eq!(full("Random Window Title"), None);
    }

    #[test]
    fn all_privacy_flag_combinations() {
        let title = "\u{25CF} main.rs - SIGNAL - SSH: devbox - Visual Studio Code";
        for mask in 0u8..8 {
            let privacy = ContextPrivacy {
                show_project_name: mask & 0b001 != 0,
                show_file_name: mask & 0b010 != 0,
                show_activity_detail: mask & 0b100 != 0,
            };
            let ctx = extract("vscode", "Code.exe", title, privacy);
            if mask == 0 {
                assert_eq!(ctx, None, "strict must return None");
                continue;
            }
            let ctx = ctx.unwrap_or_else(|| panic!("mask {mask:03b} should emit"));
            if !privacy.show_project_name {
                assert_eq!(ctx.project, None, "mask {mask:03b}");
                assert_not_leaked(&ctx, "SIGNAL");
            } else {
                assert_eq!(ctx.project.as_deref(), Some("SIGNAL"), "mask {mask:03b}");
            }
            if !privacy.show_file_name {
                assert_eq!(ctx.file, None, "mask {mask:03b}");
                assert_eq!(ctx.language_or_tag, None, "mask {mask:03b}");
                assert_not_leaked(&ctx, "main.rs");
            } else {
                assert_eq!(ctx.file.as_deref(), Some("main.rs"), "mask {mask:03b}");
                assert_eq!(
                    ctx.language_or_tag.as_deref(),
                    Some("rust"),
                    "mask {mask:03b}"
                );
            }
            if !privacy.show_activity_detail {
                assert_eq!(ctx.activity, None, "mask {mask:03b}");
                assert!(!ctx.is_dirty, "mask {mask:03b}");
                assert_not_leaked(&ctx, "SSH");
                assert_not_leaked(&ctx, "devbox");
                assert_not_leaked(&ctx, "Unsaved");
            } else {
                assert!(ctx.is_dirty, "mask {mask:03b}");
                assert_eq!(ctx.activity.as_deref(), Some("SSH"), "mask {mask:03b}");
            }
            assert_not_leaked(&ctx, "devbox");
            let expected_capability = if ctx.project.is_some() || ctx.file.is_some() {
                CapabilityLevel::L2
            } else {
                CapabilityLevel::L1
            };
            assert_eq!(ctx.capability, expected_capability, "mask {mask:03b}");
        }
    }

    #[test]
    fn privacy_combinations_on_clean_and_special_titles() {
        // Activity-only on a clean file title has nothing safe to emit.
        let activity_only = ContextPrivacy {
            show_project_name: false,
            show_file_name: false,
            show_activity_detail: true,
        };
        assert_eq!(
            extract(
                "vscode",
                "Code.exe",
                "main.rs - SIGNAL - Visual Studio Code",
                activity_only
            ),
            None
        );
        // Project-only on a folder title emits no file/activity noise.
        let project_only = ContextPrivacy {
            show_project_name: true,
            show_file_name: false,
            show_activity_detail: false,
        };
        let ctx = extract(
            "vscode",
            "Code.exe",
            "SIGNAL - WSL: Ubuntu - Visual Studio Code",
            project_only,
        )
        .expect("project only folder");
        assert_eq!(ctx.project.as_deref(), Some("SIGNAL"));
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.activity, None);
        assert_not_leaked(&ctx, "WSL");
        assert_not_leaked(&ctx, "Ubuntu");

        // File-only on a welcome+workspace title emits nothing: the special
        // view is activity detail and there is no file.
        let file_only = ContextPrivacy {
            show_project_name: false,
            show_file_name: true,
            show_activity_detail: false,
        };
        assert_eq!(
            extract(
                "cursor",
                "Cursor.exe",
                "Welcome - SIGNAL - Cursor",
                file_only
            ),
            None
        );
    }
}
