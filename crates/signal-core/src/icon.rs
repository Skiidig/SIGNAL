//! Auto-icon resolution via HTTPS CDN and validated custom HTTPS icon URLs.
//!
//! SIGNAL remains 100% local-first: it never uploads local `.exe` or `.ico`
//! files. Only strictly validated `https://` URLs or existing Discord asset
//! keys are passed to Discord IPC.

pub const DEFAULT_SIGNAL_ASSET_KEY: &str = "signal_neutral";
pub const MAX_ICON_URL_CHARS: usize = 256;
pub const DASHBOARD_ICONS_BASE_URL: &str =
    "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png";
/// Tier-2 artwork CDN base. Tier-2 built-ins reference `<base>/<id>.png`
/// hosted in `assets/discord-icons/` of the SIGNAL repository; Tier-1
/// profiles keep their owner-uploaded Portal keys and anything unknown
/// falls back to `signal_neutral`.
pub const TIER2_ICON_BASE_URL: &str =
    "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons";

/// Tier-2 icon URL for a built-in profile id: `{TIER2_ICON_BASE_URL}/{id}.png`.
///
/// Ids are static built-in identifiers, validated defensively: only
/// lowercase letters, digits, `-` and `_` (not leading/trailing `-`) are
/// accepted. Anything else (including path traversal) falls back to the
/// neutral asset key instead of producing a URL.
pub fn tier2_icon_url(id: &str) -> String {
    let valid = !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('-')
        && !id.ends_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if valid {
        format!("{TIER2_ICON_BASE_URL}/{id}.png")
    } else {
        DEFAULT_SIGNAL_ASSET_KEY.to_string()
    }
}

/// Strictly validates an `https://` URL up to `max_chars` characters.
///
/// Requires a valid host and rejects `http://`, `file://`, `javascript:`,
/// `data:`, whitespace, control characters, embedded credentials, and
/// oversized strings.
pub fn is_valid_https_url(url: &str, max_chars: usize) -> bool {
    if url.is_empty() || url.len() > max_chars || url.chars().count() > max_chars {
        return false;
    }
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\'' | '\\'))
    {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h, Some(p)),
        Some(_) => return false,
        None => (authority, None),
    };
    if let Some(p) = port {
        if p.parse::<u16>().is_err() {
            return false;
        }
    }
    if host.is_empty()
        || !host.contains('.')
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
    {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

/// Strictly validates a custom icon URL.
///
/// Accepts only `https://` URLs up to 256 characters (matching Discord RPC's
/// `assets.large_image` / `small_image` limit).
pub fn is_valid_icon_url(url: &str) -> bool {
    is_valid_https_url(url, MAX_ICON_URL_CHARS)
}

/// Curated mapping from normalized app/executable identifiers to
/// `homarr-labs/dashboard-icons` PNG slugs.
const CURATED_APP_SLUGS: &[(&str, &str)] = &[
    // Creative & 3D / CAD
    ("blender", "blender"),
    ("figma", "figma"),
    ("autocad", "autocad"),
    ("acad", "autocad"),
    ("autodesk-autocad", "autocad"),
    ("revit", "revit"),
    ("autodesk-revit", "revit"),
    ("sketchup", "sketchup"),
    ("gimp", "gimp"),
    ("inkscape", "inkscape"),
    ("krita", "krita"),
    ("photoshop", "adobe-photoshop"),
    ("adobe-photoshop", "adobe-photoshop"),
    ("illustrator", "adobe-illustrator"),
    ("adobe-illustrator", "adobe-illustrator"),
    ("premiere", "adobe-premiere-pro"),
    ("premiere-pro", "adobe-premiere-pro"),
    ("adobe-premiere-pro", "adobe-premiere-pro"),
    ("after-effects", "adobe-after-effects"),
    ("adobe-after-effects", "adobe-after-effects"),
    ("afterfx", "adobe-after-effects"),
    ("davinci-resolve", "davinci-resolve"),
    ("resolve", "davinci-resolve"),
    ("obs", "obs-studio"),
    ("obs-studio", "obs-studio"),
    ("obs64", "obs-studio"),
    ("unity", "unity"),
    ("unity-hub", "unity"),
    ("unreal-engine", "unreal-engine"),
    ("unrealeditor", "unreal-engine"),
    ("godot", "godot"),
    ("godot-engine", "godot"),
    // Code editors & IDEs
    ("vscode", "vscode"),
    ("vs-code", "vscode"),
    ("visual-studio-code", "vscode"),
    ("code", "vscode"),
    ("code-insiders", "vscode"),
    ("cursor", "cursor"),
    ("windsurf", "windsurf"),
    ("zed", "zed"),
    ("sublime", "sublime-text"),
    ("sublime-text", "sublime-text"),
    ("neovim", "neovim"),
    ("nvim", "neovim"),
    ("intellij", "intellij-idea"),
    ("intellij-idea", "intellij-idea"),
    ("idea64", "intellij-idea"),
    ("pycharm", "pycharm"),
    ("pycharm64", "pycharm"),
    ("webstorm", "webstorm"),
    ("webstorm64", "webstorm"),
    ("android-studio", "android-studio"),
    ("studio64", "android-studio"),
    // Dev tools & terminals
    ("postman", "postman"),
    ("insomnia", "insomnia"),
    ("docker", "docker"),
    ("docker-desktop", "docker"),
    ("github-desktop", "github-desktop"),
    ("githubdesktop", "github-desktop"),
    ("dbeaver", "dbeaver"),
    ("tableplus", "tableplus"),
    ("warp", "warp"),
    ("windows-terminal", "windows-terminal"),
    ("windowsterminal", "windows-terminal"),
    ("wt", "windows-terminal"),
    ("powershell", "powershell"),
    ("pwsh", "powershell"),
    ("windows-powershell", "powershell"),
    ("git", "git"),
    ("git-bash", "git"),
    ("git-gui", "git"),
    ("supabase", "supabase"),
    ("mongodb", "mongodb"),
    ("mongodb-compass", "mongodb"),
    ("compass", "mongodb"),
    ("postgresql", "postgresql"),
    ("postgres", "postgresql"),
    ("pgadmin", "postgresql"),
    ("pgadmin4", "postgresql"),
    // AI & Agents
    ("deepseek", "deepseek"),
    ("deepseek-harness", "deepseek"),
    ("dsh", "deepseek"),
    ("gemini", "google-gemini"),
    ("google-gemini", "google-gemini"),
    ("claude", "claude"),
    ("claude-code", "claude"),
    ("opencode", "opencode"),
    ("opencode-desktop", "opencode"),
    ("opencode-cli", "opencode"),
    ("chatgpt", "chatgpt"),
    ("openai", "chatgpt"),
    ("codex", "chatgpt"),
    ("codex-desktop", "chatgpt"),
    ("codex-cli", "chatgpt"),
    ("ollama", "ollama"),
    ("ollama-app", "ollama"),
    ("lm-studio", "lm-studio"),
    ("lmstudio", "lm-studio"),
    ("bionic", "lm-studio"),
    ("perplexity", "perplexity"),
    ("antigravity", "antigravity"),
    ("google-antigravity", "antigravity"),
    // Knowledge, productivity & communication
    ("obsidian", "obsidian"),
    ("notion", "notion"),
    ("discord", "discord"),
    ("discord-ptb", "discord"),
    ("discord-canary", "discord"),
    ("slack", "slack"),
    ("telegram", "telegram"),
    ("telegram-desktop", "telegram"),
    ("whatsapp", "whatsapp"),
    ("whatsapp-desktop", "whatsapp"),
    ("linear", "linear"),
    // Media & browsers
    ("spotify", "spotify"),
    ("apple-music", "apple-music"),
    ("applemusic", "apple-music"),
    ("vlc", "vlc"),
    ("vlc-media-player", "vlc"),
    ("zen", "zen-browser"),
    ("zen-browser", "zen-browser"),
    ("chrome", "google-chrome"),
    ("google-chrome", "google-chrome"),
    ("firefox", "firefox"),
    ("mozilla-firefox", "firefox"),
    ("edge", "microsoft-edge"),
    ("msedge", "microsoft-edge"),
    ("microsoft-edge", "microsoft-edge"),
    ("brave", "brave"),
    ("brave-browser", "brave"),
    ("arc", "arc"),
    ("opera", "opera"),
    ("opera-gx", "opera"),
    ("steam", "steam"),
];

/// Prefix match rules for versioned display names or executable names
/// (e.g., `"Blender 4.2"`, `"AutoCAD Architecture 2027"`, `"Revit 2024"`, `"SketchUp 2024"`).
const CURATED_PREFIX_SLUGS: &[(&str, &str)] = &[
    ("blender-", "blender"),
    ("autocad-", "autocad"),
    ("autodesk-autocad-", "autocad"),
    ("revit-", "revit"),
    ("autodesk-revit-", "revit"),
    ("sketchup-", "sketchup"),
    ("godot-", "godot"),
    ("gimp-", "gimp"),
    ("photoshop-", "adobe-photoshop"),
    ("adobe-photoshop-", "adobe-photoshop"),
    ("illustrator-", "adobe-illustrator"),
    ("adobe-illustrator-", "adobe-illustrator"),
    ("premiere-pro-", "adobe-premiere-pro"),
    ("adobe-premiere-", "adobe-premiere-pro"),
    ("after-effects-", "adobe-after-effects"),
    ("adobe-after-effects-", "adobe-after-effects"),
    ("davinci-resolve-", "davinci-resolve"),
    ("visual-studio-code-", "vscode"),
    ("intellij-idea-", "intellij-idea"),
    ("android-studio-", "android-studio"),
    ("pycharm-", "pycharm"),
    ("webstorm-", "webstorm"),
    ("powershell-", "powershell"),
    ("mongodb-", "mongodb"),
    ("postgresql-", "postgresql"),
    ("deepseek-", "deepseek"),
    ("gemini-", "google-gemini"),
    ("google-gemini-", "google-gemini"),
    ("claude-", "claude"),
    ("opencode-", "opencode"),
    ("chatgpt-", "chatgpt"),
    ("codex-", "chatgpt"),
    ("ollama-", "ollama"),
    ("lm-studio-", "lm-studio"),
    ("perplexity-", "perplexity"),
    ("antigravity-", "antigravity"),
    ("zen-browser-", "zen-browser"),
    ("microsoft-edge-", "microsoft-edge"),
    ("opera-", "opera"),
    ("discord-", "discord"),
    ("telegram-", "telegram"),
    ("whatsapp-", "whatsapp"),
];

/// Normalizes an application or executable name into a lowercase hyphenated slug.
fn normalize_slug(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let without_ext = lower.strip_suffix(".exe").unwrap_or(&lower);
    let mut slug = String::with_capacity(without_ext.len());
    let mut prev_dash = true;
    for ch in without_ext.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}

fn lookup_slug(candidate: &str) -> Option<&'static str> {
    if candidate.is_empty() {
        return None;
    }
    if let Some((_, slug)) = CURATED_APP_SLUGS
        .iter()
        .find(|(key, _)| *key == candidate)
    {
        return Some(*slug);
    }
    if let Some((_, slug)) = CURATED_PREFIX_SLUGS
        .iter()
        .find(|(prefix, _)| candidate.starts_with(prefix))
    {
        return Some(*slug);
    }
    None
}

/// Resolves a curated dashboard-icons slug from `app_name` or `exe_name`.
pub fn resolve_auto_icon_slug(app_name: &str, exe_name: &str) -> Option<&'static str> {
    let app_slug = normalize_slug(app_name);
    if let Some(slug) = lookup_slug(&app_slug) {
        return Some(slug);
    }
    let exe_slug = normalize_slug(exe_name);
    lookup_slug(&exe_slug)
}

/// Deterministic icon resolver for Discord Rich Presence `large_image`.
///
/// Resolution order:
/// 1. If `custom_icon_url` is present and a valid `https://` URL -> return it.
/// 2. Else if `app_name` or `exe_name` matches a curated built-in app slug ->
///    return `https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/<slug>.png`.
/// 3. Else fallback to `DEFAULT_SIGNAL_ASSET_KEY` (`"signal_neutral"`).
pub fn resolve_app_icon(app_name: &str, exe_name: &str, custom_icon_url: Option<&str>) -> String {
    if let Some(url) = custom_icon_url {
        if is_valid_icon_url(url) {
            return url.to_string();
        }
    }
    if let Some(slug) = resolve_auto_icon_slug(app_name, exe_name) {
        return format!("{DASHBOARD_ICONS_BASE_URL}/{slug}.png");
    }
    DEFAULT_SIGNAL_ASSET_KEY.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_custom_https_url_is_accepted_and_returned() {
        let custom = "https://cdn.example.com/icons/my-app.png";
        assert!(is_valid_icon_url(custom));
        assert_eq!(
            resolve_app_icon("Unknown App", "unknown.exe", Some(custom)),
            custom
        );
        // Custom URL overrides even a known app slug.
        assert_eq!(
            resolve_app_icon("Blender", "blender.exe", Some(custom)),
            custom
        );
    }

    #[test]
    fn rejects_non_https_and_malformed_urls() {
        let invalid_cases = [
            "",
            "   ",
            "http://example.com/icon.png",
            "file:///C:/Users/alice/icon.png",
            "javascript:alert(1)",
            "data:image/png;base64,AAAA",
            "https://",
            "https://localhost/icon.png",
            "https://example.com/my icon.png",
            " https://example.com/icon.png",
            "https://example.com/icon.png\n",
            "https://user:pass@example.com/icon.png",
            "https://.example.com/icon.png",
            "https://example..com/icon.png",
        ];
        for url in invalid_cases {
            assert!(!is_valid_icon_url(url), "expected rejection for {url:?}");
        }

        let prefix = "https://example.com/";
        let suffix = ".png";
        let exact_max_len = MAX_ICON_URL_CHARS - prefix.len() - suffix.len();
        let exact_256 = format!("{prefix}{}{suffix}", "a".repeat(exact_max_len));
        assert_eq!(exact_256.len(), 256);
        assert!(is_valid_icon_url(&exact_256), "256-char HTTPS URL must pass");

        let oversized_257 = format!("{prefix}{}{suffix}", "a".repeat(exact_max_len + 1));
        assert_eq!(oversized_257.len(), 257);
        assert!(
            !is_valid_icon_url(&oversized_257),
            "257-char HTTPS URL must be rejected"
        );

        // Rejected custom URL falls through to auto-detection or fallback.
        assert_eq!(
            resolve_app_icon("Unknown App", "unknown.exe", Some("http://insecure.example/a.png")),
            DEFAULT_SIGNAL_ASSET_KEY
        );
        assert_eq!(
            resolve_app_icon("Blender", "blender.exe", Some("javascript:alert(1)")),
            "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/blender.png"
        );
    }

    #[test]
    fn resolves_known_app_slugs_to_cdn_urls() {
        let cases = [
            ("Blender", "blender.exe", "blender"),
            ("Blender 4.2", "blender.exe", "blender"),
            ("Cursor", "Cursor.exe", "cursor"),
            ("Windsurf", "Windsurf.exe", "windsurf"),
            ("Zed", "zed.exe", "zed"),
            ("Obsidian", "Obsidian.exe", "obsidian"),
            ("Figma", "Figma.exe", "figma"),
            ("Postman", "Postman.exe", "postman"),
            ("Docker Desktop", "Docker Desktop.exe", "docker"),
            ("AutoCAD 2025", "acad.exe", "autocad"),
            ("Autodesk Revit 2025", "Revit.exe", "revit"),
            ("SketchUp 2024", "SketchUp.exe", "sketchup"),
            ("Spotify", "Spotify.exe", "spotify"),
            ("Apple Music", "AppleMusic.exe", "apple-music"),
            ("Visual Studio Code", "Code.exe", "vscode"),
            ("My Editor", "code.exe", "vscode"),
            ("DeepSeek Harness", "dsh.exe", "deepseek"),
            ("DeepSeek", "dsh.exe", "deepseek"),
            ("Gemini", "gemini.exe", "google-gemini"),
            ("Google Gemini", "gemini.exe", "google-gemini"),
            ("Zen Browser", "zen.exe", "zen-browser"),
            ("OpenCode", "opencode-desktop.exe", "opencode"),
            ("OpenCode", "opencode.exe", "opencode"),
            ("opencode-cli", "opencode-cli.exe", "opencode"),
            ("AutoCAD Architecture 2027", "acad.exe", "autocad"),
            ("LM Studio", "LMStudio.exe", "lm-studio"),
            ("Microsoft Edge", "msedge.exe", "microsoft-edge"),
            ("Antigravity", "Antigravity.exe", "antigravity"),
            ("Discord", "Discord.exe", "discord"),
            ("PowerShell", "pwsh.exe", "powershell"),
        ];
        for (app_name, exe_name, expected_slug) in cases {
            assert_eq!(
                resolve_app_icon(app_name, exe_name, None),
                format!("{DASHBOARD_ICONS_BASE_URL}/{expected_slug}.png"),
                "failed for ({app_name}, {exe_name})"
            );
        }
    }

    #[test]
    fn tier2_icon_url_is_the_exact_cdn_url_for_valid_ids() {
        assert_eq!(
            TIER2_ICON_BASE_URL,
            "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons"
        );
        assert_eq!(
            tier2_icon_url("cursor"),
            "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/cursor.png"
        );
        assert_eq!(
            tier2_icon_url("microsoft-powerpoint"),
            "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/microsoft-powerpoint.png"
        );
        assert!(is_valid_icon_url(&tier2_icon_url("cursor")));
    }

    #[test]
    fn tier2_icon_url_rejects_traversal_and_malformed_ids() {
        for id in ["", "../evil", "a/b", "a\\b", "Cursor", "-cursor", "cursor-", "cu rsor"] {
            assert_eq!(
                tier2_icon_url(id),
                DEFAULT_SIGNAL_ASSET_KEY,
                "id {id:?} must fall back to the neutral key"
            );
        }
    }

    #[test]
    fn unknown_app_falls_back_to_default_signal_asset_key() {
        assert_eq!(
            resolve_app_icon("Totally Custom Tool", "custom_tool.exe", None),
            DEFAULT_SIGNAL_ASSET_KEY
        );
        assert_eq!(resolve_app_icon("", "", None), DEFAULT_SIGNAL_ASSET_KEY);
    }
}
