//! Privacy helpers shared by the activity builder, bridge reader, and logger.
//!
//! SIGNAL never publishes filesystem paths, project names, window titles, or
//! command lines. These helpers are defense in depth: even user-authored text
//! that reaches an activity field is scrubbed of obvious absolute paths and
//! credential-shaped strings.

/// Discord limits most user-visible fields to 128 characters. We stay below
/// that and always operate on character boundaries.
pub const MAX_ACTIVITY_TEXT_CHARS: usize = 128;

/// Collapse a string to a single trimmed line, removing control characters.
/// Returns `None` when nothing meaningful remains.
pub fn sanitize_single_line(input: &str, max_chars: usize) -> Option<String> {
    let mut out = String::with_capacity(input.len().min(max_chars.saturating_mul(4)));
    let mut last_was_space = false;
    let mut used = 0usize;
    for ch in input.chars() {
        if used >= max_chars {
            break;
        }
        if ch.is_control() || ch.is_whitespace() {
            if !last_was_space && !out.is_empty() {
                out.push(' ');
                used += 1;
                last_was_space = true;
            }
            continue;
        }
        out.push(ch);
        used += 1;
        last_was_space = false;
    }
    let trimmed = out.trim_end();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Replace absolute paths and credential-shaped substrings with neutral tags.
/// This is intentionally conservative: false positives are acceptable here.
pub fn redact_sensitive(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        if starts_windows_path(&chars, i)
            || starts_with_at_case_insensitive(&chars, i, "file://")
        {
            out.push_str("[path hidden]");
            // A double quote cannot occur in a Windows filename. An opening
            // quote directly before the path gives us a reliable end marker.
            // Otherwise even whitespace and punctuation may be in the path.
            i = if i > 0 && chars[i - 1] == '"' {
                quoted_path_end(&chars, i)
            } else {
                chars.len()
            };
            continue;
        }

        // POSIX home paths: /Users/name or /home/name (case-insensitive).
        if chars[i] == '/'
            && (starts_with_at_case_insensitive(&chars, i, "/Users/")
                || starts_with_at_case_insensitive(&chars, i, "/home/"))
        {
            out.push_str("[path hidden]");
            // A quoted POSIX path may contain spaces
            // (`"/Users/alice/My Project/secret.txt"`): consume up to the
            // closing quote. Unquoted paths stop at whitespace / quotes.
            i = if i > 0 && chars[i - 1] == '"' {
                quoted_path_end(&chars, i)
            } else {
                let mut end = i + 1;
                while end < chars.len()
                    && !chars[end].is_whitespace()
                    && chars[end] != '"'
                    && chars[end] != '\''
                {
                    end += 1;
                }
                end
            };
            continue;
        }

        out.push(chars[i]);
        i += 1;
    }

    redact_token_shapes(&out)
}

fn starts_windows_path(chars: &[char], index: usize) -> bool {
    let rest = &chars[index..];
    // Drive-letter, UNC and extended-length paths. Recognize forward-slash
    // UNC spellings too, without treating the slashes of URLs as UNC.
    // A drive letter must start a token: when the letter before `:/` is
    // preceded by another alphanumeric (the `s` in `https:/`, the `e` in
    // `file:/`) it is a URL scheme, not a drive. Without this boundary every
    // `https://` URL would be misredacted as a Windows path.
    let at_token_boundary =
        index == 0 || !chars[index - 1].is_ascii_alphanumeric();
    (at_token_boundary
        && matches!(rest, [drive, ':', '\\' | '/', ..] if drive.is_ascii_alphabetic()))
        || rest.starts_with(&['\\', '\\'])
        || (matches!(rest, ['/', '/', host, ..] if !host.is_whitespace())
            && (index == 0 || !matches!(chars[index - 1], ':' | '/')))
}

fn starts_with_at_case_insensitive(chars: &[char], index: usize, needle: &str) -> bool {
    let Some(slice) = chars.get(index..) else {
        return false;
    };
    if slice.len() < needle.chars().count() {
        return false;
    }
    slice
        .iter()
        .zip(needle.chars())
        .all(|(actual, expected)| actual.eq_ignore_ascii_case(&expected))
}

/// Index of the closing `"` for a quoted path starting at `start` (the quote
/// itself is left for the caller to emit), or end-of-input when unclosed.
fn quoted_path_end(chars: &[char], start: usize) -> usize {
    chars[start..]
        .iter()
        .position(|&ch| ch == '"')
        .map_or(chars.len(), |end| start + end)
}

/// Detect Discord-token-shaped runs (three dot-separated base64url chunks) and
/// other long credential-ish strings. We do not need to classify precisely;
/// removing them from local logs and payloads is the safe outcome.
fn redact_token_shapes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for word in input.split_inclusive(|c: char| c.is_whitespace()) {
        let trimmed = word.trim_end();
        let suffix = &word[trimmed.len()..];
        out.push_str(&redact_token_subsegments(trimmed));
        out.push_str(suffix);
    }
    out
}

/// Redact token-shaped sub-segments inside a whitespace-delimited word. A
/// secret is often glued to a label or URL with one of `= : ? & /`, e.g.
/// `token=<secret>`, `auth:mfa.<...>`, or
/// `https://host/cb?token=<secret>&next=home`. Splitting on those delimiters
/// (and preserving them) isolates the secret piece so it can be replaced
/// without discarding the surrounding, harmless text.
fn redact_token_subsegments(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut start = 0usize;
    for (index, ch) in word.char_indices() {
        if matches!(ch, '=' | ':' | '?' | '&' | '/') {
            out.push_str(&redact_token_piece(&word[start..index]));
            out.push(ch);
            start = index + ch.len_utf8();
        }
    }
    out.push_str(&redact_token_piece(&word[start..]));
    out
}

fn redact_token_piece(piece: &str) -> String {
    if piece.is_empty() {
        return String::new();
    }
    // `looks_like_token` trims wrapping punctuation; preserve that wrapping
    // around the `[redacted]` marker instead of swallowing it.
    let is_wrap = |c: char| matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']');
    let leading_len = piece.len() - piece.trim_start_matches(is_wrap).len();
    let trailing_len = piece.len() - piece.trim_end_matches(is_wrap).len();
    if leading_len >= piece.len() || trailing_len >= piece.len() - leading_len {
        return piece.to_string();
    }
    let core = &piece[leading_len..piece.len() - trailing_len];
    if looks_like_token(core) {
        format!(
            "{}[redacted]{}",
            &piece[..leading_len],
            &piece[piece.len() - trailing_len..]
        )
    } else {
        piece.to_string()
    }
}

fn looks_like_token(word: &str) -> bool {
    let word =
        word.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']'));
    if word.len() < 40 {
        return false;
    }
    let parts: Vec<&str> = word.split('.').collect();
    if parts.len() == 3
        && parts[0].len() >= 20
        && parts[1].len() >= 6
        && parts[2].len() >= 20
        && parts.iter().all(|p| {
            p.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
    {
        return true;
    }
    // "mfa.<token>" style
    if word.starts_with("mfa.") && word.len() >= 80 {
        return true;
    }
    false
}

/// Redact a line for durable local logs. Keeps logs useful for diagnosis while
/// removing paths, tokens, and user names that may appear in an error string.
pub fn redact_log_line(input: &str) -> String {
    let redacted = redact_sensitive(input);
    let redacted = redact_windows_user_path(&redacted);
    let mut out = String::with_capacity(redacted.len().min(1000));
    for ch in redacted.chars().take(500) {
        if ch.is_control() && ch != '\t' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

fn redact_windows_user_path(input: &str) -> String {
    // Replace the current user's profile prefix if it somehow reached a log.
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.is_empty() {
            return input.replace(&profile, "%USERPROFILE%");
        }
    }
    input.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_newlines_and_collapses_spaces() {
        assert_eq!(
            sanitize_single_line("  OpenCode\n\t session  ", 40),
            Some("OpenCode session".to_string())
        );
        assert_eq!(sanitize_single_line(" \r\n\t ", 40), None);
    }

    #[test]
    fn truncates_on_character_boundary() {
        let value = sanitize_single_line("ééééé", 3).unwrap();
        assert_eq!(value.chars().count(), 3);
    }

    #[test]
    fn counts_spaces_toward_max_chars() {
        let at_limit = sanitize_single_line("ab cd ef", 5).unwrap();
        assert_eq!(at_limit, "ab cd");
        assert_eq!(at_limit.chars().count(), 5);

        let unbroken = sanitize_single_line("abc def", 5).unwrap();
        assert_eq!(unbroken, "abc d");
        assert!(unbroken.chars().count() <= 5);

        let long = sanitize_single_line(&"word ".repeat(100), 17).unwrap();
        assert_eq!(long, "word word word wo");
        assert_eq!(long.chars().count(), 17);

        let trailing_space = sanitize_single_line("ab cd   ef", 6).unwrap();
        assert_eq!(trailing_space, "ab cd");
        assert!(trailing_space.chars().count() <= 6);
    }

    #[test]
    fn redacts_windows_paths() {
        let value = redact_sensitive(r"Working in C:\Users\alice\secret\project");
        assert!(!value.contains("alice"));
        assert!(value.contains("[path hidden]"));
    }

    #[test]
    fn redacts_complete_windows_paths_with_spaces() {
        for (raw, expected) in [
            (
                r#"Working in "C:\Fixture Root\SyntheticProject\example.txt""#,
                r#"Working in "[path hidden]""#,
            ),
            (
                r"Working in C:\Fixture Root\SyntheticProject\example.txt",
                "Working in [path hidden]",
            ),
            (
                r#"Compare "\\server\shared folder\機密.txt", then ("\\?\UNC\server\shared folder\隠し.txt")."#,
                r#"Compare "[path hidden]", then ("[path hidden]")."#,
            ),
            (
                r#"Open ("\\?\C:\秘密 資料\原稿.txt") and "D:/Shared Folder/草稿.txt"."#,
                r#"Open ("[path hidden]") and "[path hidden]"."#,
            ),
            (
                r"Working in //server/shared folder/privé.txt; C:/Other Folder/second.txt",
                "Working in [path hidden]",
            ),
            (
                r#"Unclosed "C:\Fixture Root\secret.txt"#,
                r#"Unclosed "[path hidden]"#,
            ),
            (
                r"Using C:\Projects\O'Brien\file.txt and details",
                "Using [path hidden]",
            ),
        ] {
            assert_eq!(redact_sensitive(raw), expected);
        }
    }

    #[test]
    fn redacts_unc_and_posix_paths() {
        assert!(redact_sensitive(r"\\server\share\file").contains("[path hidden]"));
        assert!(redact_sensitive("/home/alice/work/file").contains("[path hidden]"));
        assert!(redact_sensitive("file:///C:/Users/a/b").contains("[path hidden]"));
    }

    #[test]
    fn leaves_normal_text_alone() {
        assert_eq!(redact_sensitive("Agent session"), "Agent session");
        // A URL scheme is not a drive-letter path.
        assert_eq!(
            redact_sensitive("https://cdn.example.com/icons/app.png"),
            "https://cdn.example.com/icons/app.png"
        );
        assert_eq!(
            redact_sensitive("Review // comments and documentation"),
            "Review // comments and documentation"
        );
    }

    #[test]
    fn redacts_token_shaped_string() {
        let token = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        let value = redact_sensitive(token);
        assert!(value.contains("[redacted]"));
        assert!(!value.contains("abcdefghijklmnopqrstuvwx"));
    }

    #[test]
    fn redacts_case_insensitive_file_and_posix_home_paths() {
        for (raw, leaked) in [
            ("FILE:///C:/Users/alice/secret.txt", "alice"),
            ("File:///home/alice/secret.txt", "alice"),
            ("fIlE://server/share/secret.txt", "secret"),
            ("/USERS/alice/work/secret.txt", "alice"),
            ("/users/alice/work/secret.txt", "alice"),
            ("/UsErS/alice/work/secret.txt", "alice"),
            ("/HOME/alice/work/secret.txt", "alice"),
            ("/Home/alice/work/secret.txt", "alice"),
        ] {
            let value = redact_sensitive(raw);
            assert!(value.contains("[path hidden]"), "raw: {raw} -> {value}");
            assert!(!value.contains(leaked), "raw: {raw} -> {value}");
        }
    }

    #[test]
    fn redacts_quoted_posix_paths_with_spaces() {
        assert_eq!(
            redact_sensitive(r#"Opening "/Users/alice/My Project/secret.txt" now"#),
            r#"Opening "[path hidden]" now"#
        );
        assert_eq!(
            redact_sensitive(r#"Opening "/home/alice/My Project/secret.txt" now"#),
            r#"Opening "[path hidden]" now"#
        );
        assert_eq!(
            redact_sensitive(r#"Opening "/HOME/alice/My Project/secret.txt""#),
            r#"Opening "[path hidden]""#
        );
        // Unquoted POSIX paths still stop at whitespace, leaving later words.
        assert_eq!(
            redact_sensitive("/Users/alice/My Project/secret.txt done"),
            "[path hidden] Project/secret.txt done"
        );
    }

    #[test]
    fn redacts_token_subsegments_glued_to_labels_and_urls() {
        let secret = "abcdefghijklmnopqrstuvwx.abcdef.abcdefghijklmnopqrstuvwxyz123";
        let mfa = format!("mfa.{}", "a".repeat(84));

        let token_eq = redact_sensitive(&format!("token={secret}"));
        assert_eq!(token_eq, "token=[redacted]");
        assert!(!token_eq.contains("abcdefghijklmnopqrstuvwx"));

        let auth = redact_sensitive(&format!("auth:{mfa}"));
        assert!(auth.contains("[redacted]"), "auth:mfa leaked: {auth}");
        assert!(!auth.contains(&"a".repeat(84)), "auth:mfa leaked: {auth}");

        let query = redact_sensitive(&format!(
            "https://example.com/cb?token={secret}&next=home"
        ));
        assert!(!query.contains("abcdefghijklmnopqrstuvwx"), "query leaked: {query}");
        assert!(query.contains("[redacted]"), "query: {query}");
        assert!(query.contains("next=home"), "query surroundings lost: {query}");

        let path_piece = redact_sensitive(&format!("https://example.com/{secret}/open"));
        assert!(!path_piece.contains("abcdefghijklmnopqrstuvwx"), "path leaked: {path_piece}");
        assert!(path_piece.contains("[redacted]"), "path: {path_piece}");

        // Ordinary delimiter-bearing text is left alone.
        assert_eq!(
            redact_sensitive("mode=strict auth:optional steps=1/2"),
            "mode=strict auth:optional steps=1/2"
        );
    }

    #[test]
    fn log_redaction_removes_profile_path() {
        if let Ok(home) = std::env::var("USERPROFILE") {
            if !home.is_empty() {
                let line = format!("failed to open {home}\\file.log");
                assert!(!redact_log_line(&line).contains(&home));
            }
        }
    }
}
