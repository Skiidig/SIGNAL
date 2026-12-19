//! JetBrains IDE rich context extractor (IntelliJ IDEA, WebStorm, PyCharm,
//! Android Studio, RustRover).
//!
//! Parses only the documented title shapes
//! `<project> – <file> [– <product>]` (en dash, em dash, or ASCII hyphen),
//! strips bracketed filesystem paths completely, reduces any file portion to
//! its basename, and drops every field the caller's [`ContextPrivacy`] does
//! not permit. Safe bracketed module names are emitted only as activity
//! detail. Welcome/dialog titles never yield a fabricated project or file.

use crate::context::{
    finalize_context, is_sensitive_filename, is_sensitive_segment, looks_like_email,
    normalize_title, safe_basename, sanitize_project_name, ContextExtractor, ContextInput,
    ContextPrivacy, RichContext,
};
use crate::model::CapabilityLevel;

#[derive(Clone, Copy, Debug, Default)]
pub struct JetBrainsExtractor;

const PROFILE_IDS: &[&str] = &[
    "intellij-idea",
    "webstorm",
    "pycharm",
    "android-studio",
    "rustrover",
];

const EXE_NAMES: &[&str] = &[
    "idea64.exe",
    "webstorm64.exe",
    "pycharm64.exe",
    "studio64.exe",
    "rustrover64.exe",
];

/// Lowercase product names that may trail the file portion, optionally
/// followed by edition/version/codename tokens (`Community Edition`,
/// `Ultimate`, `Professional`, `Ladybug`, ...).
const PRODUCT_NAMES: &[&str] = &[
    "intellij idea",
    "webstorm",
    "pycharm",
    "android studio",
    "rustrover",
];

/// Filenames blocked in addition to `is_sensitive_filename`: Android
/// `local.properties` carries the local SDK path, and `keystore.properties`
/// routinely points at signing material.
const EXTRA_SENSITIVE_FILENAMES: &[&str] = &["keystore.properties", "local.properties"];

const SEPARATORS: &[&str] = &[" \u{2013} ", " \u{2014} ", " - "];
const CANONICAL_SEPARATOR: &str = " \u{2013} ";

impl ContextExtractor for JetBrainsExtractor {
    fn id(&self) -> &'static str {
        "jetbrains"
    }

    fn matches(&self, profile_id: &str, exe_name: &str) -> bool {
        let profile = profile_id.trim();
        let exe = exe_name.trim();
        PROFILE_IDS
            .iter()
            .any(|id| profile.eq_ignore_ascii_case(id))
            || EXE_NAMES.iter().any(|name| exe.eq_ignore_ascii_case(name))
    }

    fn extract(&self, input: &ContextInput<'_>) -> Option<RichContext> {
        if !self.matches(input.profile_id, input.exe_name) {
            return None;
        }
        // Fail closed: strict (all-disabled) privacy yields nothing at all.
        if !input.privacy.any_enabled() {
            return None;
        }

        let normalized = normalize_title(input.window_title);
        if normalized.is_empty() {
            return None;
        }
        // Remove bracketed filesystem paths before any separator splitting so
        // a path containing spaces or dashes can never leak into a later
        // field, then re-normalize the gaps left behind.
        let title = normalize_title(&strip_path_brackets(&normalized));
        if title.is_empty() {
            return None;
        }
        if let Some(activity) = dialog_activity(&title) {
            return dialog_context(activity, input.privacy);
        }

        let core = normalize_title(&strip_trailing_product_segment(&title));
        if core.is_empty() {
            return None;
        }
        // e.g. `Settings – IntelliJ IDEA` collapses to the dialog itself.
        if let Some(activity) = dialog_activity(&core) {
            return dialog_context(activity, input.privacy);
        }

        let segments = split_segments(&core);
        if segments.len() < 2 {
            // A lone title carries no verified project/file pairing; never
            // guess one from it.
            return None;
        }
        let project_segment = segments[0];
        let file_segment = segments[1..].join(CANONICAL_SEPARATOR);

        let (project_candidate, module_candidate) = extract_project_and_module(project_segment);
        let file_candidate = extract_file_basename(&file_segment);

        let project = if input.privacy.show_project_name {
            project_candidate
        } else {
            None
        };
        let file = if input.privacy.show_file_name {
            file_candidate.clone()
        } else {
            None
        };
        let module = if input.privacy.show_activity_detail {
            module_candidate
        } else {
            None
        };

        let activity = if !input.privacy.show_activity_detail {
            None
        } else if file_candidate.is_some() {
            Some("Editing".to_string())
        } else {
            module.clone()
        };

        // Details/state are built only from fields already gated above, so a
        // suppressed project or filename cannot leak through them.
        let details = match (&file, &project) {
            (Some(file), _) => Some(format!("Editing {file}")),
            (None, Some(project)) => Some(format!("Working on {project}")),
            (None, None) => None,
        };
        let state = if let Some(module) = &module {
            Some(format!("Module: {module}"))
        } else {
            project
                .as_ref()
                .map(|project| format!("Project: {project}"))
        };
        let language_or_tag = file.as_deref().and_then(language_or_tag_for_file);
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
            is_dirty: false,
            capability,
        })?;
        if ctx.project.is_none() && ctx.file.is_none() {
            ctx.capability = CapabilityLevel::L1;
        }
        Some(ctx)
    }
}

fn dialog_context(activity: &'static str, privacy: ContextPrivacy) -> Option<RichContext> {
    if !privacy.show_activity_detail {
        return None;
    }
    finalize_context(RichContext {
        activity: Some(activity.to_string()),
        capability: CapabilityLevel::L1,
        ..RichContext::default()
    })
}

/// Generic activity label for titles that name a dialog/welcome surface
/// instead of an open project file. `None` for ordinary editing titles.
fn dialog_activity(title: &str) -> Option<&'static str> {
    let lower = title.trim().to_ascii_lowercase();
    if lower == "welcome" || lower.starts_with("welcome to ") {
        Some("Welcome screen")
    } else if lower == "settings" {
        Some("Settings")
    } else if lower == "project structure" {
        Some("Project Structure")
    } else {
        None
    }
}

/// Split on spaced en dash, em dash, or ASCII hyphen separators only, so
/// hyphenated project/file names (`my-cool-project`) stay intact.
fn split_segments(title: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut start = 0usize;
    let mut index = 0usize;
    while index < title.len() {
        if let Some(separator) = SEPARATORS
            .iter()
            .find(|separator| title[index..].starts_with(**separator))
        {
            segments.push(&title[start..index]);
            index += separator.len();
            start = index;
        } else {
            index += title[index..]
                .chars()
                .next()
                .expect("index is inside title")
                .len_utf8();
        }
    }
    segments.push(&title[start..]);
    segments
}

fn is_product_suffix(segment: &str) -> bool {
    let lower = segment.trim().to_ascii_lowercase();
    PRODUCT_NAMES.iter().any(|product| {
        if lower == *product {
            return true;
        }
        // Product followed by edition/version tokens needs a whitespace or
        // pipe boundary, so a filename like `WebStorm.kt` is never mistaken
        // for the product suffix.
        lower
            .strip_prefix(product)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|first| first.is_whitespace() || first == '|')
    })
}

fn strip_trailing_product_segment(title: &str) -> String {
    let segments = split_segments(title);
    if segments.len() >= 2 && is_product_suffix(segments[segments.len() - 1]) {
        segments[..segments.len() - 1].join(CANONICAL_SEPARATOR)
    } else {
        title.to_string()
    }
}

/// True for bracket contents that are paths (Windows drive/UNC/relative,
/// POSIX absolute or `~/...`, traversal) or otherwise unsafe to publish.
fn bracket_is_path_or_sensitive(content: &str) -> bool {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.contains('\\') || trimmed.contains('/') || trimmed.contains("..") {
        return true;
    }
    if trimmed.starts_with('~') {
        return true;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return true;
    }
    is_sensitive_segment(trimmed) || looks_like_email(trimmed)
}

/// Remove every bracketed span whose contents look like a path or sensitive
/// text; keep safe spans (module names) for the project parser. An unclosed
/// bracket drops the remainder, failing closed.
fn strip_path_brackets(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut remaining = title;
    while let Some(open) = remaining.find('[') {
        out.push_str(&remaining[..open]);
        let after_open = &remaining[open + 1..];
        match after_open.find(']') {
            Some(close) => {
                let content = &after_open[..close];
                if !bracket_is_path_or_sensitive(content) {
                    out.push('[');
                    out.push_str(content);
                    out.push(']');
                }
                remaining = &after_open[close + 1..];
            }
            None => {
                remaining = "";
                break;
            }
        }
    }
    out.push_str(remaining);
    out
}

/// Remove all bracketed spans (used for the file portion and for any bracket
/// left over in the project portion after the module has been captured).
fn strip_all_brackets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut remaining = text;
    while let Some(open) = remaining.find('[') {
        out.push_str(&remaining[..open]);
        let after_open = &remaining[open + 1..];
        match after_open.find(']') {
            Some(close) => remaining = &after_open[close + 1..],
            None => {
                remaining = "";
                break;
            }
        }
    }
    out.push_str(remaining);
    out
}

/// Split a project segment into its sanitized project name and an optional
/// safe bracketed module name. Path-like or sensitive bracket contents were
/// already removed globally, but are re-checked here as defense in depth.
fn extract_project_and_module(segment: &str) -> (Option<String>, Option<String>) {
    let (raw_project, module) = match segment.find('[') {
        Some(open) => match segment[open..].find(']') {
            Some(close_rel) => {
                let close = open + close_rel;
                let content = &segment[open + 1..close];
                let module = if bracket_is_path_or_sensitive(content) {
                    None
                } else {
                    sanitize_project_name(content)
                };
                let joined = format!("{} {}", &segment[..open], &segment[close + 1..]);
                (strip_all_brackets(&joined), module)
            }
            None => (segment[..open].to_string(), None),
        },
        None => (segment.to_string(), None),
    };
    (sanitize_project_name(&raw_project), module)
}

fn is_extra_sensitive_filename(name: &str) -> bool {
    let base = name
        .rsplit(['\\', '/'])
        .find(|part| !part.trim().is_empty())
        .unwrap_or(name)
        .trim()
        .to_ascii_lowercase();
    EXTRA_SENSITIVE_FILENAMES.contains(&base.as_str())
}

fn extract_file_basename(segment: &str) -> Option<String> {
    let cleaned = strip_all_brackets(segment);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed.ends_with('/') || trimmed.ends_with('\\') {
        return None;
    }
    // Block the extra filenames on the raw final component too, before
    // `safe_basename` truncates anything.
    if let Some(raw_base) = trimmed.rsplit(['\\', '/']).find(|part| !part.is_empty()) {
        if is_extra_sensitive_filename(raw_base) || is_sensitive_filename(raw_base) {
            return None;
        }
    }
    let candidate = safe_basename(trimmed)?;
    if is_extra_sensitive_filename(&candidate) {
        return None;
    }
    Some(candidate)
}

fn language_or_tag_for_file(file: &str) -> Option<String> {
    let (stem, extension) = file.rsplit_once('.')?;
    if stem.is_empty() || extension.is_empty() {
        return None;
    }
    let tag = match extension.to_ascii_lowercase().as_str() {
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "rs" => "rust",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" | "pyw" => "python",
        "xml" => "xml",
        "gradle" => "gradle",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "sql" => "sql",
        "md" | "markdown" => "markdown",
        "toml" => "toml",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" => "scss",
        "sh" | "bash" | "zsh" => "shell",
        "ps1" => "powershell",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" => "cpp",
        "go" => "go",
        "rb" => "ruby",
        "php" => "php",
        "swift" => "swift",
        "scala" => "scala",
        "properties" => "properties",
        "csv" => "csv",
        _ => return None,
    };
    Some(tag.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::ContextPrivacy;

    const TOKEN: &str = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";

    fn input<'a>(
        profile_id: &'a str,
        exe_name: &'a str,
        window_title: &'a str,
        privacy: ContextPrivacy,
    ) -> ContextInput<'a> {
        ContextInput {
            profile_id,
            exe_name,
            window_title,
            privacy,
        }
    }

    fn full(title: &str) -> RichContext {
        JetBrainsExtractor
            .extract(&input(
                "intellij-idea",
                "idea64.exe",
                title,
                ContextPrivacy::full(),
            ))
            .expect("clean full-privacy title should extract")
    }

    fn full_maybe(title: &str) -> Option<RichContext> {
        JetBrainsExtractor.extract(&input(
            "intellij-idea",
            "idea64.exe",
            title,
            ContextPrivacy::full(),
        ))
    }

    fn with_privacy(title: &str, privacy: ContextPrivacy) -> Option<RichContext> {
        JetBrainsExtractor.extract(&input("intellij-idea", "idea64.exe", title, privacy))
    }

    fn rendered(ctx: &RichContext) -> String {
        format!("{ctx:?}")
    }

    #[test]
    fn matches_all_five_jetbrains_profiles_and_exes_case_insensitively() {
        let extractor = JetBrainsExtractor;
        assert_eq!(extractor.id(), "jetbrains");
        for (profile, exe) in [
            ("intellij-idea", "idea64.exe"),
            ("webstorm", "webstorm64.exe"),
            ("pycharm", "pycharm64.exe"),
            ("android-studio", "studio64.exe"),
            ("rustrover", "rustrover64.exe"),
        ] {
            assert!(extractor.matches(profile, exe), "{profile}/{exe}");
            assert!(extractor.matches(&profile.to_uppercase(), &exe.to_uppercase()));
            // Either side matching on its own is enough.
            assert!(extractor.matches(profile, ""));
            assert!(extractor.matches("", exe));
            assert!(extractor.matches("unknown", exe));
            assert!(extractor.matches(profile, "unknown.exe"));
        }
        assert!(extractor.matches("IntelliJ-Idea", "IDEA64.EXE"));
        assert!(extractor.matches("  webstorm  ", " WebStorm64.Exe "));
    }

    #[test]
    fn does_not_match_other_applications() {
        let extractor = JetBrainsExtractor;
        for (profile, exe) in [
            ("vscode", "Code.exe"),
            ("visual-studio", "devenv.exe"),
            ("cursor", "Cursor.exe"),
            ("", "idea.exe"),
            ("jetbrains", "jetbrains.exe"),
            ("intellij", "idea64.exe.malicious"),
            ("rust", "rustrover.exe"),
        ] {
            assert!(!extractor.matches(profile, exe), "{profile}/{exe}");
        }
        let ctx = extractor.extract(&input(
            "vscode",
            "Code.exe",
            "myproj \u{2013} App.kt",
            ContextPrivacy::full(),
        ));
        assert_eq!(ctx, None);
    }

    #[test]
    fn parses_all_five_ides_with_product_suffix() {
        let cases: &[(&str, &str, &str, &str)] = &[
            // profile, exe, title, expected file
            (
                "intellij-idea",
                "idea64.exe",
                "myproj \u{2013} App.kt \u{2013} IntelliJ IDEA",
                "App.kt",
            ),
            (
                "webstorm",
                "webstorm64.exe",
                "shop-ui - App.tsx - WebStorm",
                "App.tsx",
            ),
            (
                "pycharm",
                "pycharm64.exe",
                "data-tools \u{2014} train.py \u{2014} PyCharm",
                "train.py",
            ),
            (
                "android-studio",
                "studio64.exe",
                "droid-app \u{2013} MainActivity.java \u{2013} Android Studio",
                "MainActivity.java",
            ),
            (
                "rustrover",
                "rustrover64.exe",
                "engine \u{2013} lib.rs \u{2013} RustRover",
                "lib.rs",
            ),
        ];
        for (profile, exe, title, expected_file) in cases {
            let ctx = JetBrainsExtractor
                .extract(&input(profile, exe, title, ContextPrivacy::full()))
                .unwrap_or_else(|| panic!("{title} should extract"));
            assert_eq!(ctx.file.as_deref(), Some(*expected_file), "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L2, "{title}");
            assert!(ctx.project.is_some(), "{title}");
        }
    }

    #[test]
    fn supports_en_dash_em_dash_and_ascii_hyphen_separators() {
        for title in [
            "alpha \u{2013} App.java",
            "alpha \u{2014} App.java",
            "alpha - App.java",
            "alpha \u{2013} App.java \u{2013} IntelliJ IDEA",
            "alpha \u{2014} App.java \u{2014} PyCharm",
            "alpha - App.java - WebStorm",
        ] {
            let ctx = full(title);
            assert_eq!(ctx.project.as_deref(), Some("alpha"), "{title}");
            assert_eq!(ctx.file.as_deref(), Some("App.java"), "{title}");
            assert_eq!(ctx.language_or_tag.as_deref(), Some("java"), "{title}");
        }
    }

    #[test]
    fn strips_edition_and_version_product_suffixes() {
        for (title, file) in [
            (
                "proj \u{2013} App.kt \u{2013} IntelliJ IDEA Community Edition",
                "App.kt",
            ),
            (
                "proj \u{2013} App.kt \u{2013} IntelliJ IDEA Ultimate",
                "App.kt",
            ),
            (
                "proj \u{2013} App.kt \u{2013} IntelliJ IDEA Ultimate Edition",
                "App.kt",
            ),
            (
                "proj \u{2013} main.py \u{2013} PyCharm Professional",
                "main.py",
            ),
            (
                "proj \u{2013} main.py \u{2013} PyCharm Professional Edition",
                "main.py",
            ),
            (
                "proj \u{2013} app.ts \u{2013} WebStorm Community Edition",
                "app.ts",
            ),
            (
                "proj \u{2013} MainActivity.java \u{2013} Android Studio Ladybug",
                "MainActivity.java",
            ),
            (
                "proj \u{2013} MainActivity.java \u{2013} Android Studio Ladybug | 2024.2.1",
                "MainActivity.java",
            ),
            ("proj \u{2013} lib.rs \u{2013} RustRover 2024.3", "lib.rs"),
        ] {
            let ctx = full(title);
            assert_eq!(ctx.project.as_deref(), Some("proj"), "{title}");
            assert_eq!(ctx.file.as_deref(), Some(file), "{title}");
        }
    }

    #[test]
    fn strips_bracketed_windows_and_posix_paths_completely() {
        let cases: &[(&str, &str)] = &[
            (
                r"myproj [C:\Users\alice\secret\myproj] \u{2013} src/main/App.kt",
                "alice",
            ),
            (
                r"myproj [C:\Users\John Doe\myproj] \u{2013} App.kt",
                "John Doe",
            ),
            ("myproj [~/work/proj] \u{2013} File.java", "/work/proj"),
            (
                r"myproj [/home/alice/work/proj] \u{2013} File.java",
                "alice",
            ),
            (r"myproj [\\server\share\proj] \u{2013} File.java", "server"),
            ("myproj [../outside/proj] \u{2013} File.java", "outside"),
            ("myproj [C:proj] \u{2013} File.java", "C:proj"),
        ];
        // The en dash above is literal in the raw cases without \u escapes;
        // rebuild those titles with the real separator.
        for (raw_title, leaked) in cases {
            let title = raw_title.replace(r"\u{2013}", "\u{2013}");
            let ctx = full(&title);
            assert_eq!(ctx.project.as_deref(), Some("myproj"), "{title}");
            assert!(ctx.file.is_some(), "{title}");
            let text = rendered(&ctx);
            assert!(!text.contains(leaked), "{title} leaked {leaked}: {text}");
            assert!(!text.contains('['), "{title} leaked bracket: {text}");
            assert!(!text.contains('~'), "{title} leaked tilde: {text}");
        }
    }

    #[test]
    fn safe_bracketed_module_is_activity_detail_only_when_permitted() {
        let title = "myproj [backend] \u{2013} App.kt";
        let ctx = full(title);
        assert_eq!(ctx.project.as_deref(), Some("myproj"));
        assert_eq!(ctx.file.as_deref(), Some("App.kt"));
        assert_eq!(ctx.state.as_deref(), Some("Module: backend"));

        let dotted = full("myproj [my_module.core] \u{2013} App.kt");
        assert_eq!(dotted.state.as_deref(), Some("Module: my_module.core"));

        // Project+file privacy without activity detail must not surface it.
        let no_activity = with_privacy(
            title,
            ContextPrivacy {
                show_project_name: true,
                show_file_name: true,
                show_activity_detail: false,
            },
        )
        .expect("project/file context should extract");
        assert_eq!(no_activity.state.as_deref(), Some("Project: myproj"));
        assert!(!rendered(&no_activity).contains("backend"));

        // A sensitive-looking bracket is stripped, never emitted as a module.
        let secret_module = full("myproj [secret-module] \u{2013} App.kt");
        assert_eq!(secret_module.project.as_deref(), Some("myproj"));
        assert!(!rendered(&secret_module).contains("secret-module"));
    }

    #[test]
    fn nested_relative_file_paths_reduce_to_basename() {
        let ctx = full("proj \u{2013} src/main/kotlin/com/example/App.kt");
        assert_eq!(ctx.file.as_deref(), Some("App.kt"));

        let windows = full(
            r"proj \u{2013} src\main\App.kt"
                .replace("\\u{2013}", "\u{2013}")
                .as_str(),
        );
        assert_eq!(windows.file.as_deref(), Some("App.kt"));

        let posix = full("proj \u{2013} ~/work/proj/File.java");
        assert_eq!(posix.file.as_deref(), Some("File.java"));
        assert!(!rendered(&posix).contains("work/proj"));
    }

    #[test]
    fn absolute_file_paths_reduce_to_basename_without_leaking_dirs() {
        let ctx = full(
            r"proj \u{2013} C:\Users\alice\src\App.kt"
                .replace("\\u{2013}", "\u{2013}")
                .as_str(),
        );
        assert_eq!(ctx.file.as_deref(), Some("App.kt"));
        let text = rendered(&ctx);
        assert!(!text.contains("alice"), "{text}");
        assert!(!text.contains("Users"), "{text}");
    }

    #[test]
    fn welcome_and_dialog_titles_never_fabricate_project_or_file() {
        for (title, expected_activity) in [
            ("Welcome to IntelliJ IDEA", "Welcome screen"),
            ("Welcome to Android Studio", "Welcome screen"),
            ("welcome to webstorm", "Welcome screen"),
            ("Settings", "Settings"),
            ("Project Structure", "Project Structure"),
            ("Settings \u{2013} IntelliJ IDEA", "Settings"),
            ("Project Structure \u{2013} PyCharm", "Project Structure"),
        ] {
            let ctx = full(title);
            assert_eq!(ctx.project, None, "{title}");
            assert_eq!(ctx.file, None, "{title}");
            assert_eq!(ctx.activity.as_deref(), Some(expected_activity), "{title}");
            assert_eq!(ctx.capability, CapabilityLevel::L1, "{title}");
        }

        // Without activity-detail permission these yield nothing.
        for privacy in [
            ContextPrivacy::strict(),
            ContextPrivacy {
                show_project_name: true,
                show_file_name: true,
                show_activity_detail: false,
            },
            ContextPrivacy {
                show_project_name: true,
                show_file_name: false,
                show_activity_detail: false,
            },
        ] {
            assert_eq!(with_privacy("Welcome to IntelliJ IDEA", privacy), None);
            assert_eq!(with_privacy("Settings", privacy), None);
            assert_eq!(with_privacy("Project Structure", privacy), None);
        }
    }

    #[test]
    fn sensitive_filenames_are_blocked_even_with_full_privacy() {
        for name in [
            ".env",
            ".env.local",
            "server.pem",
            "tls.key",
            "credentials.json",
            "secrets.yaml",
            "id_rsa",
            "id_ed25519.pub",
            "keystore.properties",
            "local.properties",
            "my_password_notes.txt",
            "api_key_backup.json",
            "kubeconfig",
            "vault.kdbx",
            "signing.jks",
        ] {
            let title = format!("proj \u{2013} {name}");
            let ctx = full(&title);
            assert_eq!(ctx.file, None, "{name}");
            assert_eq!(ctx.language_or_tag, None, "{name}");
            assert!(!rendered(&ctx).contains(name), "{name} leaked");
            // The clean project may still be reported on its own.
            assert_eq!(ctx.project.as_deref(), Some("proj"), "{name}");
        }
    }

    #[test]
    fn token_and_email_segments_never_leak() {
        let token_project = full(&format!("{TOKEN} \u{2013} App.kt"));
        assert_eq!(token_project.project, None);
        assert_eq!(token_project.file.as_deref(), Some("App.kt"));
        assert!(!rendered(&token_project).contains("abcdefghijklmnopqrstuvwx"));

        let token_file = full(&format!("proj \u{2013} {TOKEN}"));
        assert_eq!(token_file.project.as_deref(), Some("proj"));
        assert_eq!(token_file.file, None);
        assert!(!rendered(&token_file).contains("abcdefghijklmnopqrstuvwx"));

        let email_project = full("alice@example.com \u{2013} App.kt");
        assert_eq!(email_project.project, None);
        assert_eq!(email_project.file.as_deref(), Some("App.kt"));
        assert!(!rendered(&email_project).contains("alice@example.com"));

        let email_file = full("proj \u{2013} alice@example.com");
        assert_eq!(email_file.project.as_deref(), Some("proj"));
        assert_eq!(email_file.file, None);
        assert!(!rendered(&email_file).contains("alice@example.com"));
    }

    #[test]
    fn strict_privacy_returns_none() {
        let title = "myproj \u{2013} App.kt";
        assert_eq!(with_privacy(title, ContextPrivacy::strict()), None);
        assert_eq!(
            with_privacy(title, ContextPrivacy::default()),
            None,
            "default privacy is strict"
        );
    }

    #[test]
    fn project_only_privacy_never_leaks_filename() {
        let privacy = ContextPrivacy {
            show_project_name: true,
            show_file_name: false,
            show_activity_detail: false,
        };
        let ctx = with_privacy("myproj \u{2013} App.kt", privacy).expect("project context");
        assert_eq!(ctx.project.as_deref(), Some("myproj"));
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.language_or_tag, None);
        assert_eq!(ctx.activity, None);
        assert_eq!(ctx.capability, CapabilityLevel::L2);
        let text = rendered(&ctx);
        assert!(!text.contains("App.kt"), "filename leaked: {text}");
        assert!(!text.contains("kotlin"), "derived tag leaked: {text}");
    }

    #[test]
    fn file_only_privacy_never_leaks_project() {
        let privacy = ContextPrivacy {
            show_project_name: false,
            show_file_name: true,
            show_activity_detail: false,
        };
        let ctx = with_privacy("myproj \u{2013} App.kt", privacy).expect("file context");
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.file.as_deref(), Some("App.kt"));
        assert_eq!(ctx.language_or_tag.as_deref(), Some("kotlin"));
        assert_eq!(ctx.capability, CapabilityLevel::L2);
        let text = rendered(&ctx);
        assert!(!text.contains("myproj"), "project leaked: {text}");
    }

    #[test]
    fn activity_only_privacy_emits_generic_activity_without_names() {
        let privacy = ContextPrivacy {
            show_project_name: false,
            show_file_name: false,
            show_activity_detail: true,
        };
        let ctx = with_privacy("myproj \u{2013} App.kt", privacy).expect("generic activity");
        assert_eq!(ctx.project, None);
        assert_eq!(ctx.file, None);
        assert_eq!(ctx.language_or_tag, None);
        assert_eq!(ctx.activity.as_deref(), Some("Editing"));
        assert_eq!(ctx.capability, CapabilityLevel::L1);
        let text = rendered(&ctx);
        assert!(!text.contains("myproj"), "{text}");
        assert!(!text.contains("App.kt"), "{text}");
    }

    #[test]
    fn full_privacy_populates_details_state_and_l2() {
        let ctx = full("myproj \u{2013} App.kt");
        assert_eq!(ctx.details.as_deref(), Some("Editing App.kt"));
        assert_eq!(ctx.state.as_deref(), Some("Project: myproj"));
        assert_eq!(ctx.project.as_deref(), Some("myproj"));
        assert_eq!(ctx.file.as_deref(), Some("App.kt"));
        assert_eq!(ctx.language_or_tag.as_deref(), Some("kotlin"));
        assert_eq!(ctx.activity.as_deref(), Some("Editing"));
        assert!(!ctx.is_dirty);
        assert_eq!(ctx.capability, CapabilityLevel::L2);
    }

    #[test]
    fn language_tags_come_from_file_extension() {
        for (file, expected) in [
            ("App.java", Some("java")),
            ("App.kt", Some("kotlin")),
            ("script.kts", Some("kotlin")),
            ("lib.rs", Some("rust")),
            ("app.ts", Some("typescript")),
            ("app.tsx", Some("typescript")),
            ("app.js", Some("javascript")),
            ("app.jsx", Some("javascript")),
            ("main.py", Some("python")),
            ("data.xml", Some("xml")),
            ("build.gradle", Some("gradle")),
            ("config.json", Some("json")),
            ("cfg.yaml", Some("yaml")),
            ("cfg.yml", Some("yaml")),
            ("query.sql", Some("sql")),
            ("README.md", Some("markdown")),
            ("notes.xyz", None),
            ("Dockerfile", None),
        ] {
            let title = format!("proj \u{2013} {file}");
            let ctx = full(&title);
            assert_eq!(ctx.file.as_deref(), Some(file), "{file}");
            assert_eq!(ctx.language_or_tag.as_deref(), expected, "{file}");
        }
    }

    #[test]
    fn hyphenated_project_and_file_names_survive() {
        let ctx = full("my-cool-project \u{2013} my-file.kt");
        assert_eq!(ctx.project.as_deref(), Some("my-cool-project"));
        assert_eq!(ctx.file.as_deref(), Some("my-file.kt"));
    }

    #[test]
    fn product_named_files_are_not_stripped_as_suffixes() {
        // `WebStorm.kt` is a file, not the trailing product segment.
        let ctx = full("proj \u{2013} WebStorm.kt");
        assert_eq!(ctx.file.as_deref(), Some("WebStorm.kt"));
    }

    #[test]
    fn empty_whitespace_and_product_only_titles_extract_nothing() {
        assert_eq!(full_maybe(""), None);
        assert_eq!(full_maybe("   "), None);
        assert_eq!(full_maybe("IntelliJ IDEA"), None);
        assert_eq!(full_maybe("Android Studio"), None);
        assert_eq!(full_maybe("\u{2013}"), None);
    }

    #[test]
    fn normalization_handles_control_and_zero_width_characters() {
        let ctx = full("  myproj\u{200B} \u{2013} App.kt\n");
        assert_eq!(ctx.project.as_deref(), Some("myproj"));
        assert_eq!(ctx.file.as_deref(), Some("App.kt"));
    }

    #[test]
    fn case_insensitive_profile_and_exe_extract() {
        let ctx = JetBrainsExtractor
            .extract(&input(
                "INTELLIJ-IDEA",
                "IDEA64.EXE",
                "myproj \u{2013} App.kt",
                ContextPrivacy::full(),
            ))
            .expect("uppercase identity should match");
        assert_eq!(ctx.project.as_deref(), Some("myproj"));

        let by_exe_only = JetBrainsExtractor
            .extract(&input(
                "",
                "Studio64.Exe",
                "droid \u{2013} Main.kt",
                ContextPrivacy::full(),
            ))
            .expect("exe-only identity should match");
        assert_eq!(by_exe_only.project.as_deref(), Some("droid"));
    }
}
