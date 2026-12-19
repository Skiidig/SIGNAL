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
/// profiles keep their owner-uploaded Portal keys under the built-in SIGNAL
/// application ID and anything unknown falls back to `signal_neutral`.
pub const TIER2_ICON_BASE_URL: &str =
    "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons";

/// Tier-1 Portal asset keys (plus `signal_neutral`) mirrored as 512x512 PNGs
/// in `assets/discord-icons/`. Under the built-in SIGNAL application ID these
/// keys resolve from the Developer Portal; under a custom application ID they
/// fall back to `{TIER2_ICON_BASE_URL}/{key}.png` so users who supply their
/// own Discord application still see the intended icons. Keep this list in
/// sync with `assets/discord-icons/manifest.json` (enforced by tests).
pub const TIER1_CDN_ICON_KEYS: &[&str] = &[
    "app_opencode",
    "app_codex",
    "app_antigravity",
    "app_command_code",
    "app_hermes",
    "app_deepseek",
    "app_claude",
    "app_orca",
    "app_vscode",
    "app_blender",
    "app_figma",
    "app_github_desktop",
    "app_comet",
    DEFAULT_SIGNAL_ASSET_KEY,
];

/// Whether a publication app ID is a custom owner override rather than the
/// built-in SIGNAL application ID. `None`, blank, or the built-in ID itself
/// keep the Tier-1 Developer Portal asset keys.
pub fn uses_custom_discord_app_id(app_id: Option<&str>) -> bool {
    app_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .is_some_and(|id| id != crate::config::DEFAULT_DISCORD_APPLICATION_ID)
}

/// jsDelivr CDN URL for a verified Tier-1 or neutral asset key, or `None`
/// when the key has no mirrored PNG in `assets/discord-icons/`.
pub fn tier1_cdn_icon_url(asset_key: &str) -> Option<String> {
    TIER1_CDN_ICON_KEYS
        .contains(&asset_key)
        .then(|| tier2_icon_url(asset_key))
}

/// Resolve an asset key for the effective Discord application ID.
///
/// Under the built-in SIGNAL application ID the key is returned unchanged.
/// Under a custom application ID, known Tier-1 keys (including
/// `signal_neutral`) are rewritten to their jsDelivr CDN URL; custom or
/// unknown Portal keys remain untouched.
pub fn resolve_asset_for_app_id(asset_key: &str, app_id: Option<&str>) -> String {
    if uses_custom_discord_app_id(app_id) {
        if let Some(url) = tier1_cdn_icon_url(asset_key) {
            return url;
        }
    }
    asset_key.to_string()
}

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
/// oversized strings. Also rejects non-public hosts: IPv4 loopback /
/// RFC1918-private / link-local literals, all IPv6 literals (loopback,
/// unique-local, link-local, mapped, …), `.localhost` / `.local` names, and
/// an explicit `:0` port.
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
    // Bracketed IPv6 literals are never an accepted hostname form here. This
    // covers loopback (`[::1]`), link-local (`[fe80::…]`), unique-local
    // (`[fd00::…]`), IPv4-mapped, and every other IPv6 spelling.
    if authority.starts_with('[') {
        return false;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h, Some(p)),
        Some(_) => return false,
        None => (authority, None),
    };
    if let Some(p) = port {
        match p.parse::<u16>() {
            Ok(0) | Err(_) => return false,
            Ok(_) => {}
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
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost"
        || host_lower.ends_with(".localhost")
        || host_lower.ends_with(".local")
    {
        return false;
    }
    if is_non_public_ipv4(host) {
        return false;
    }
    // An all-numeric dotted host is an IPv4 attempt: it must actually parse
    // as one (rejecting e.g. `999.1.1.1` and shorthand forms), not slip
    // through as a pretend hostname.
    let all_numeric_labels = host
        .split('.')
        .all(|label| !label.is_empty() && label.bytes().all(|b| b.is_ascii_digit()));
    if all_numeric_labels && host.parse::<std::net::Ipv4Addr>().is_err() {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

/// IPv4 literals in loopback, RFC1918-private, link-local, unspecified, or
/// multicast space are not public icon/button hosts.
fn is_non_public_ipv4(host: &str) -> bool {
    host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| {
        ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || ip.is_unspecified()
            || ip.is_multicast()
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

/// Curated Tier-2 repo icons (`assets/discord-icons/<id>.png`) for known apps
/// that are not covered by the homarr dashboard-icons pack. These resolve to
/// the SIGNAL repository CDN (`tier2_icon_url`) instead of the homarr CDN.
const CURATED_TIER2_ICON_IDS: &[(&str, &str)] = &[
    ("t3-code", "t3-code"),
    ("t3-code-beta", "t3-code"),
    ("visual-studio", "visual-studio"),
    ("devenv", "visual-studio"),
    ("bruno", "bruno"),
    ("aseprite", "aseprite"),
    ("fl-studio", "fl-studio"),
    ("fl64", "fl-studio"),
    ("fl", "fl-studio"),
    ("ableton-live", "ableton-live"),
    ("ableton", "ableton-live"),
    ("audacity", "audacity"),
    ("microsoft-word", "microsoft-word"),
    ("winword", "microsoft-word"),
    ("microsoft-excel", "microsoft-excel"),
    ("excel", "microsoft-excel"),
    ("microsoft-powerpoint", "microsoft-powerpoint"),
    ("powerpnt", "microsoft-powerpoint"),
    ("libreoffice", "libreoffice"),
    ("soffice", "libreoffice"),
    ("vivaldi", "vivaldi"),
];

const CURATED_TIER2_ICON_PREFIXES: &[(&str, &str)] = &[
    ("t3-code-", "t3-code"),
    ("ableton-live-", "ableton-live"),
];

/// Curated Tier-1 CDN icon keys for known apps not covered by the homarr
/// dashboard-icons pack. Normalized app/exe identifiers map to mirrored
/// `app_*.png` asset keys served from the Tier-2 repo CDN.
const CURATED_TIER1_ICON_KEYS: &[(&str, &str)] = &[
    ("command-code", "app_command_code"),
    ("commandcode", "app_command_code"),
    ("hermes-agent", "app_hermes"),
    ("hermes", "app_hermes"),
    ("orca", "app_orca"),
    ("comet", "app_comet"),
];

fn lookup_tier1_icon_key(candidate: &str) -> Option<&'static str> {
    CURATED_TIER1_ICON_KEYS
        .iter()
        .find(|(key, _)| *key == candidate)
        .map(|(_, asset_key)| *asset_key)
}

fn lookup_tier2_icon_id(candidate: &str) -> Option<&'static str> {
    if candidate.is_empty() {
        return None;
    }
    if let Some((_, id)) = CURATED_TIER2_ICON_IDS
        .iter()
        .find(|(key, _)| *key == candidate)
    {
        return Some(*id);
    }
    if let Some((_, id)) = CURATED_TIER2_ICON_PREFIXES
        .iter()
        .find(|(prefix, _)| candidate.starts_with(prefix))
    {
        return Some(*id);
    }
    None
}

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
/// 2. Else if `app_name` or `exe_name` matches a curated Tier-2 repo icon
///    (e.g. `t3-code`) -> return `tier2_icon_url(id)` from the SIGNAL repo CDN.
/// 3. Else if it matches a curated Tier-1 CDN key (e.g. `orca`) -> return the
///    mirrored `{TIER2_ICON_BASE_URL}/{asset_key}.png`.
/// 4. Else if `app_name` or `exe_name` matches a curated built-in app slug ->
///    return `https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/<slug>.png`.
/// 5. Else fallback to `DEFAULT_SIGNAL_ASSET_KEY` (`"signal_neutral"`).
pub fn resolve_app_icon(app_name: &str, exe_name: &str, custom_icon_url: Option<&str>) -> String {
    if let Some(url) = custom_icon_url {
        if is_valid_icon_url(url) {
            return url.to_string();
        }
    }
    if let Some(id) = lookup_tier2_icon_id(&normalize_slug(app_name))
        .or_else(|| lookup_tier2_icon_id(&normalize_slug(exe_name)))
    {
        return tier2_icon_url(id);
    }
    if let Some(asset_key) = lookup_tier1_icon_key(&normalize_slug(app_name))
        .or_else(|| lookup_tier1_icon_key(&normalize_slug(exe_name)))
    {
        if let Some(url) = tier1_cdn_icon_url(asset_key) {
            return url;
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
    fn rejects_non_public_ip_literals_local_names_and_port_zero() {
        for url in [
            // IPv4 loopback / RFC1918 / link-local / unspecified.
            "https://127.0.0.1/icon.png",
            "https://127.1.2.3/icon.png",
            "https://10.0.0.5/icon.png",
            "https://10.255.255.1/icon.png",
            "https://172.16.0.1/icon.png",
            "https://172.31.255.1/icon.png",
            "https://192.168.1.10/icon.png",
            "https://169.254.1.1/icon.png",
            "https://169.254.169.254/latest/meta-data",
            "https://0.0.0.0/icon.png",
            // IPv6 literals (loopback, link-local, unique-local, mapped).
            "https://[::1]/icon.png",
            "https://[fe80::1]/icon.png",
            "https://[fd00::1]/icon.png",
            "https://[::ffff:127.0.0.1]/icon.png",
            // Local mDNS / localhost suffixes, case-insensitively.
            "https://foo.localhost/icon.png",
            "https://deep.foo.localhost/icon.png",
            "https://FOO.LOCALHOST/icon.png",
            "https://printer.local/icon.png",
            "https://myhost.LoCaL/icon.png",
            "https://localhost/icon.png",
            // Port zero (including zero-padded spelling).
            "https://example.com:0/icon.png",
            "https://example.com:00/icon.png",
            "https://cdn.example.com:0/icons/app.png",
            // Malformed all-numeric IPv4 attempts.
            "https://999.1.1.1/icon.png",
            "https://256.256.256.256/icon.png",
        ] {
            assert!(!is_valid_icon_url(url), "expected rejection for {url:?}");
            assert!(
                !is_valid_https_url(url, 512),
                "expected rejection (512) for {url:?}"
            );
        }
        // Public hosts — including a public IPv4 literal and ordinary ports —
        // remain accepted.
        for url in [
            "https://example.com/icon.png",
            "https://cdn.example.com:443/icon.png",
            "https://cdn.example.com:8443/icons/app.png",
            "https://8.8.8.8/icon.png",
            "https://172.15.0.1/icon.png",
            "https://172.32.0.1/icon.png",
            "https://local.example.com/icon.png",
            "https://localhost.example.com/icon.png",
        ] {
            assert!(is_valid_icon_url(url), "expected acceptance for {url:?}");
        }
        // A rejected custom URL on a known app falls back cleanly.
        assert_eq!(
            resolve_app_icon("Blender", "blender.exe", Some("https://192.168.1.10/a.png")),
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
    fn tier1_cdn_icon_url_maps_only_verified_keys() {
        assert_eq!(
            tier1_cdn_icon_url("app_opencode").as_deref(),
            Some("https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/app_opencode.png")
        );
        assert_eq!(
            tier1_cdn_icon_url("app_github_desktop").as_deref(),
            Some("https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/app_github_desktop.png")
        );
        assert_eq!(
            tier1_cdn_icon_url("signal_neutral").as_deref(),
            Some("https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/signal_neutral.png")
        );
        for key in ["owner_custom_key", "../evil", "app_unknown", "", "OP"] {
            assert_eq!(tier1_cdn_icon_url(key), None, "unexpected fallback for {key:?}");
        }
    }

    #[test]
    fn resolve_asset_for_app_id_keeps_builtin_keys_and_maps_custom_ids() {
        let builtin = crate::config::DEFAULT_DISCORD_APPLICATION_ID;
        assert!(!uses_custom_discord_app_id(None));
        assert!(!uses_custom_discord_app_id(Some("")));
        assert!(!uses_custom_discord_app_id(Some(builtin)));
        let padded = format!(" {builtin} ");
        assert!(!uses_custom_discord_app_id(Some(&padded)));
        assert!(uses_custom_discord_app_id(Some("123456789012345678")));

        assert_eq!(
            resolve_asset_for_app_id("app_opencode", Some(builtin)),
            "app_opencode"
        );
        assert_eq!(
            resolve_asset_for_app_id("signal_neutral", Some(builtin)),
            "signal_neutral"
        );
        assert_eq!(
            resolve_asset_for_app_id("app_opencode", None),
            "app_opencode"
        );
        assert_eq!(
            resolve_asset_for_app_id("app_opencode", Some("123456789012345678")),
            "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/app_opencode.png"
        );
        assert_eq!(
            resolve_asset_for_app_id("signal_neutral", Some("123456789012345678")),
            "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/signal_neutral.png"
        );
        // Unknown/explicit owner keys are never rewritten.
        assert_eq!(
            resolve_asset_for_app_id("owner_custom_key", Some("123456789012345678")),
            "owner_custom_key"
        );
    }

    #[test]
    fn tier1_cdn_pngs_and_manifest_entries_exist() {
        let manifest: serde_json::Value = serde_json::from_str(include_str!(
            "../../../assets/discord-icons/manifest.json"
        ))
        .expect("discord icons manifest");
        let manifest_ids: std::collections::BTreeSet<&str> = manifest["icons"]
            .as_array()
            .expect("icons array")
            .iter()
            .filter_map(|entry| entry["id"].as_str())
            .collect();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("discord-icons");
        for key in TIER1_CDN_ICON_KEYS {
            assert!(
                manifest_ids.contains(key),
                "manifest.json is missing Tier-1 icon {key}"
            );
            let path = root.join(format!("{key}.png"));
            let bytes = std::fs::read(&path)
                .unwrap_or_else(|error| panic!("missing Tier-1 PNG {}: {error}", path.display()));
            assert!(
                bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
                "{key}.png must be a PNG"
            );
            assert!(bytes.len() >= 24, "{key}.png is truncated");
            let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
            let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
            assert_eq!((width, height), (512, 512), "{key}.png must be 512x512");
        }
    }

    #[test]
    fn t3_code_resolves_to_repo_tier2_icon_not_homarr() {
        let expected =
            "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/t3-code.png";
        for (app_name, exe_name) in [
            ("T3 Code", "T3 Code.exe"),
            ("T3 Code (Beta)", "T3 Code (Beta).exe"),
            ("T3 Code", "T3 Code (Beta).exe"),
        ] {
            assert_eq!(
                resolve_app_icon(app_name, exe_name, None),
                expected,
                "failed for ({app_name}, {exe_name})"
            );
        }
        // The homarr slug resolver stays untouched (t3-code is repo-hosted).
        assert!(resolve_auto_icon_slug("T3 Code", "T3 Code (Beta).exe").is_none());
    }

    #[test]
    fn every_manifest_builtin_resolves_to_a_non_neutral_auto_icon() {
        // Reachability: every built-in with a manifest icon (50 Tier-2 +
        // 14 Tier-1 = 64; rustrover is the sole neutral fallback) must
        // resolve through the auto fallback by display name / primary exe.
        let mut covered = 0usize;
        for def in crate::registry::BUILTIN_PROFILES {
            let has_manifest_icon =
                def.tier2_icon_id.is_some() || def.recommended_artwork_key != DEFAULT_SIGNAL_ASSET_KEY;
            if !has_manifest_icon {
                continue;
            }
            covered += 1;
            let primary_exe = def.process_names.first().copied().unwrap_or("");
            let resolved = resolve_app_icon(def.display_name, primary_exe, None);
            assert_ne!(
                resolved, DEFAULT_SIGNAL_ASSET_KEY,
                "{} ({}) must resolve via auto fallback",
                def.id, def.display_name
            );
            assert!(
                is_valid_icon_url(&resolved),
                "{} resolved to invalid icon URL {resolved}",
                def.id
            );
        }
        assert_eq!(covered, 64, "manifest icon coverage");
        // Spot-check the previously-neutral Tier-2/Tier-1 entries resolve to
        // their repo CDN PNGs (not homarr).
        for (display, exe, file) in [
            ("Visual Studio", "devenv.exe", "visual-studio.png"),
            ("Bruno", "Bruno.exe", "bruno.png"),
            ("Aseprite", "Aseprite.exe", "aseprite.png"),
            ("FL Studio", "FL64.exe", "fl-studio.png"),
            ("Ableton Live", "Ableton Live 12 Suite.exe", "ableton-live.png"),
            ("Audacity", "audacity.exe", "audacity.png"),
            ("Microsoft Word", "WINWORD.EXE", "microsoft-word.png"),
            ("Microsoft Excel", "EXCEL.EXE", "microsoft-excel.png"),
            ("Microsoft PowerPoint", "POWERPNT.EXE", "microsoft-powerpoint.png"),
            ("LibreOffice", "soffice.exe", "libreoffice.png"),
            ("Vivaldi", "vivaldi.exe", "vivaldi.png"),
            ("Command Code", "Command Code.exe", "app_command_code.png"),
            ("Hermes Agent", "Hermes Agent.exe", "app_hermes.png"),
            ("Orca", "Orca.exe", "app_orca.png"),
            ("Comet", "comet.exe", "app_comet.png"),
        ] {
            assert_eq!(
                resolve_app_icon(display, exe, None),
                format!("{TIER2_ICON_BASE_URL}/{file}"),
                "{display}"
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
