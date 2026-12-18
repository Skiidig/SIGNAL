const NEUTRAL_ARTWORK_URL = "/assets/artwork/signal_neutral.png";

// Known asset keys may resolve only to a bundled local PNG. Unknown keys stay
// null; a Discord key is never treated as a URL, path, or remote resource.
const bundledArtwork = new Map([
  ["signal_neutral", NEUTRAL_ARTWORK_URL],
  ["app_opencode", "/assets/agents/opencode.png"],
  ["app_codex", "/assets/agents/codex-desktop.png"],
  ["app_antigravity", "/assets/agents/antigravity.png"],
  ["app_command_code", "/assets/agents/commandcode.png"],
  ["app_hermes", "/assets/agents/hermes.png"],
  ["app_deepseek", "/assets/agents/deepseek-harness.png"],
  ["app_claude", "/assets/agents/claude-code.png"],
  ["app_orca", "/assets/agents/orca.png"],
  ["app_vscode", "/assets/agents/vscode.png"],
  ["app_blender", "/assets/agents/blender.png"],
  ["app_figma", "/assets/agents/figma.png"],
  ["app_github_desktop", "/assets/agents/github-desktop.png"],
  ["app_comet", "/assets/agents/comet.png"],
]);

const profileIcons = new Map([
  ["opencode", "/assets/agents/opencode.png"],
  ["codex-desktop", "/assets/agents/codex-desktop.png"],
  ["codex-cli", "/assets/agents/codex-cli.png"],
  ["antigravity", "/assets/agents/antigravity.png"],
  ["commandcode", "/assets/agents/commandcode.png"],
  ["hermes", "/assets/agents/hermes.png"],
  ["deepseek-harness", "/assets/agents/deepseek-harness.png"],
  ["claude-code", "/assets/agents/claude-code.png"],
  ["orca", "/assets/agents/orca.png"],
  ["vscode", "/assets/agents/vscode.png"],
  ["blender", "/assets/agents/blender.png"],
  ["figma", "/assets/agents/figma.png"],
  ["github-desktop", "/assets/agents/github-desktop.png"],
  ["comet", "/assets/agents/comet.png"],
]);

// Discord keys are identifiers. Only a known bundled asset can become a URL.
export function getAuthorizedAssetPreview(assetKey: unknown): string | null {
  return typeof assetKey === "string" ? (bundledArtwork.get(assetKey.trim()) ?? null) : null;
}

/** Human-readable labels for the keys SIGNAL is allowed to preview locally. */
export const AUTHORIZED_ARTWORK_LABELS: Record<string, string> = {
  signal_neutral: "SIGNAL neutral fallback",
  app_opencode: "OpenCode",
  app_codex: "Codex",
  app_antigravity: "Antigravity",
  app_command_code: "Command Code",
  app_hermes: "Hermes Agent",
  app_deepseek: "DeepSeek Harness",
  app_claude: "Claude Code",
  app_orca: "Orca",
  app_vscode: "Visual Studio Code",
  app_blender: "Blender",
  app_figma: "Figma",
  app_github_desktop: "GitHub Desktop",
  app_comet: "Comet",
};

export const AUTHORIZED_ARTWORK_KEYS = Object.keys(AUTHORIZED_ARTWORK_LABELS).filter(
  (key) => key !== "signal_neutral",
);

// Local dashboard UI icons for built-in profiles (transparent RGBA PNGs).
export function getProfileIcon(profileId: unknown): string | null {
  return typeof profileId === "string" ? (profileIcons.get(profileId.trim()) ?? null) : null;
}

export const MAX_ICON_URL_LENGTH = 256;
export const DASHBOARD_ICONS_BASE_URL =
  "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png";

const CURATED_AUTO_ICON_SLUGS = new Map<string, string>([
  ["blender", "blender"],
  ["figma", "figma"],
  ["autocad", "autocad"],
  ["acad", "autocad"],
  ["autodesk-autocad", "autocad"],
  ["revit", "revit"],
  ["autodesk-revit", "revit"],
  ["sketchup", "sketchup"],
  ["gimp", "gimp"],
  ["inkscape", "inkscape"],
  ["krita", "krita"],
  ["photoshop", "adobe-photoshop"],
  ["adobe-photoshop", "adobe-photoshop"],
  ["illustrator", "adobe-illustrator"],
  ["adobe-illustrator", "adobe-illustrator"],
  ["premiere", "adobe-premiere-pro"],
  ["premiere-pro", "adobe-premiere-pro"],
  ["adobe-premiere-pro", "adobe-premiere-pro"],
  ["after-effects", "adobe-after-effects"],
  ["adobe-after-effects", "adobe-after-effects"],
  ["afterfx", "adobe-after-effects"],
  ["davinci-resolve", "davinci-resolve"],
  ["resolve", "davinci-resolve"],
  ["obs", "obs-studio"],
  ["obs-studio", "obs-studio"],
  ["obs64", "obs-studio"],
  ["unity", "unity"],
  ["unity-hub", "unity"],
  ["unreal-engine", "unreal-engine"],
  ["unrealeditor", "unreal-engine"],
  ["godot", "godot"],
  ["godot-engine", "godot"],
  ["vscode", "vscode"],
  ["vs-code", "vscode"],
  ["visual-studio-code", "vscode"],
  ["code", "vscode"],
  ["code-insiders", "vscode"],
  ["cursor", "cursor"],
  ["windsurf", "windsurf"],
  ["zed", "zed"],
  ["sublime", "sublime-text"],
  ["sublime-text", "sublime-text"],
  ["neovim", "neovim"],
  ["nvim", "neovim"],
  ["intellij", "intellij-idea"],
  ["intellij-idea", "intellij-idea"],
  ["idea64", "intellij-idea"],
  ["pycharm", "pycharm"],
  ["pycharm64", "pycharm"],
  ["webstorm", "webstorm"],
  ["webstorm64", "webstorm"],
  ["android-studio", "android-studio"],
  ["studio64", "android-studio"],
  ["postman", "postman"],
  ["insomnia", "insomnia"],
  ["docker", "docker"],
  ["docker-desktop", "docker"],
  ["github-desktop", "github-desktop"],
  ["githubdesktop", "github-desktop"],
  ["dbeaver", "dbeaver"],
  ["tableplus", "tableplus"],
  ["warp", "warp"],
  ["windows-terminal", "windows-terminal"],
  ["windowsterminal", "windows-terminal"],
  ["wt", "windows-terminal"],
  ["powershell", "powershell"],
  ["pwsh", "powershell"],
  ["windows-powershell", "powershell"],
  ["git", "git"],
  ["git-bash", "git"],
  ["git-gui", "git"],
  ["supabase", "supabase"],
  ["mongodb", "mongodb"],
  ["mongodb-compass", "mongodb"],
  ["compass", "mongodb"],
  ["postgresql", "postgresql"],
  ["postgres", "postgresql"],
  ["pgadmin", "postgresql"],
  ["pgadmin4", "postgresql"],
  ["deepseek", "deepseek"],
  ["deepseek-harness", "deepseek"],
  ["dsh", "deepseek"],
  ["gemini", "google-gemini"],
  ["google-gemini", "google-gemini"],
  ["claude", "claude"],
  ["claude-code", "claude"],
  ["opencode", "opencode"],
  ["opencode-desktop", "opencode"],
  ["opencode-cli", "opencode"],
  ["chatgpt", "chatgpt"],
  ["openai", "chatgpt"],
  ["codex", "chatgpt"],
  ["codex-desktop", "chatgpt"],
  ["codex-cli", "chatgpt"],
  ["ollama", "ollama"],
  ["ollama-app", "ollama"],
  ["lm-studio", "lm-studio"],
  ["lmstudio", "lm-studio"],
  ["bionic", "lm-studio"],
  ["perplexity", "perplexity"],
  ["antigravity", "antigravity"],
  ["google-antigravity", "antigravity"],
  ["obsidian", "obsidian"],
  ["notion", "notion"],
  ["discord", "discord"],
  ["discord-ptb", "discord"],
  ["discord-canary", "discord"],
  ["slack", "slack"],
  ["telegram", "telegram"],
  ["telegram-desktop", "telegram"],
  ["whatsapp", "whatsapp"],
  ["whatsapp-desktop", "whatsapp"],
  ["linear", "linear"],
  ["spotify", "spotify"],
  ["apple-music", "apple-music"],
  ["applemusic", "apple-music"],
  ["vlc", "vlc"],
  ["vlc-media-player", "vlc"],
  ["zen", "zen-browser"],
  ["zen-browser", "zen-browser"],
  ["chrome", "google-chrome"],
  ["google-chrome", "google-chrome"],
  ["firefox", "firefox"],
  ["mozilla-firefox", "firefox"],
  ["edge", "microsoft-edge"],
  ["msedge", "microsoft-edge"],
  ["microsoft-edge", "microsoft-edge"],
  ["brave", "brave"],
  ["brave-browser", "brave"],
  ["arc", "arc"],
  ["opera", "opera"],
  ["opera-gx", "opera"],
  ["steam", "steam"],
]);

const CURATED_PREFIX_SLUGS: ReadonlyArray<readonly [string, string]> = [
  ["blender-", "blender"],
  ["autocad-", "autocad"],
  ["autodesk-autocad-", "autocad"],
  ["revit-", "revit"],
  ["autodesk-revit-", "revit"],
  ["sketchup-", "sketchup"],
  ["godot-", "godot"],
  ["gimp-", "gimp"],
  ["photoshop-", "adobe-photoshop"],
  ["adobe-photoshop-", "adobe-photoshop"],
  ["illustrator-", "adobe-illustrator"],
  ["adobe-illustrator-", "adobe-illustrator"],
  ["premiere-pro-", "adobe-premiere-pro"],
  ["adobe-premiere-", "adobe-premiere-pro"],
  ["after-effects-", "adobe-after-effects"],
  ["adobe-after-effects-", "adobe-after-effects"],
  ["davinci-resolve-", "davinci-resolve"],
  ["visual-studio-code-", "vscode"],
  ["intellij-idea-", "intellij-idea"],
  ["android-studio-", "android-studio"],
  ["pycharm-", "pycharm"],
  ["webstorm-", "webstorm"],
  ["powershell-", "powershell"],
  ["mongodb-", "mongodb"],
  ["postgresql-", "postgresql"],
  ["deepseek-", "deepseek"],
  ["gemini-", "google-gemini"],
  ["google-gemini-", "google-gemini"],
  ["claude-", "claude"],
  ["opencode-", "opencode"],
  ["chatgpt-", "chatgpt"],
  ["codex-", "chatgpt"],
  ["ollama-", "ollama"],
  ["lm-studio-", "lm-studio"],
  ["perplexity-", "perplexity"],
  ["antigravity-", "antigravity"],
  ["zen-browser-", "zen-browser"],
  ["microsoft-edge-", "microsoft-edge"],
  ["opera-", "opera"],
  ["discord-", "discord"],
  ["telegram-", "telegram"],
  ["whatsapp-", "whatsapp"],
];

function normalizeIconSlug(raw: string): string {
  const lower = raw.trim().toLowerCase().replace(/\.exe$/, "");
  return lower.replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
}

function lookupAutoIconSlug(normalized: string): string | null {
  if (!normalized) return null;
  const direct = CURATED_AUTO_ICON_SLUGS.get(normalized);
  if (direct) return direct;
  for (const [prefix, slug] of CURATED_PREFIX_SLUGS) {
    if (normalized.startsWith(prefix)) return slug;
  }
  return null;
}

/**
 * Resolves the auto-detected CDN icon URL for a known app/executable name,
 * mirroring `signal_core::icon::resolve_auto_icon_slug`. Returns `null` when
 * no curated slug matches (caller falls back to neutral artwork).
 */
export function resolveAutoIconUrl(appName: string, exeName: string): string | null {
  const slug =
    lookupAutoIconSlug(normalizeIconSlug(appName)) ??
    lookupAutoIconSlug(normalizeIconSlug(exeName));
  return slug ? `${DASHBOARD_ICONS_BASE_URL}/${slug}.png` : null;
}

export const MAX_BUTTON_LABEL_LENGTH = 32;
export const MAX_BUTTON_URL_LENGTH = 512;
export const MAX_PRESENCE_BUTTONS = 2;

/**
 * Strictly validates an `https://` URL up to `maxLength` characters.
 * Mirrors `signal_core::icon::is_valid_https_url`.
 */
export function isValidHttpsUrl(value: unknown, maxLength: number): value is string {
  if (typeof value !== "string") return false;
  if (value.length === 0 || value.length > maxLength) return false;
  if (/[\s\x00-\x1f\x7f<>"'\\]/.test(value)) return false;
  if (!value.startsWith("https://")) return false;
  const rest = value.slice("https://".length);
  if (!rest) return false;
  const authority = rest.split(/[/?#]/, 1)[0] ?? "";
  if (!authority || authority.includes("@")) return false;
  const colonIdx = authority.lastIndexOf(":");
  let host = authority;
  if (colonIdx !== -1) {
    const portStr = authority.slice(colonIdx + 1);
    if (!/^\d+$/.test(portStr)) return false;
    const port = Number(portStr);
    if (!Number.isInteger(port) || port < 1 || port > 65535) return false;
    host = authority.slice(0, colonIdx);
  }
  if (!host || !host.includes(".") || host.startsWith(".") || host.endsWith(".") || host.includes("..")) {
    return false;
  }
  return host
    .split(".")
    .every((label) => label.length > 0 && !label.startsWith("-") && !label.endsWith("-") && /^[a-zA-Z0-9-]+$/.test(label));
}

/**
 * Strictly validates an optional HTTPS icon URL for previewing and saving.
 * Mirrors the Rust `signal_core::icon::is_valid_icon_url` rules.
 */
export function isValidHttpsIconUrl(value: unknown): value is string {
  return isValidHttpsUrl(value, MAX_ICON_URL_LENGTH);
}

/**
 * Strictly validates a Discord Rich Presence button URL (HTTPS, max 512 chars).
 */
export function isValidHttpsButtonUrl(value: unknown): value is string {
  return isValidHttpsUrl(value, MAX_BUTTON_URL_LENGTH);
}

/**
 * Validates a Discord Rich Presence button label (1..=32 chars, no control chars).
 */
export function isValidButtonLabel(value: string): boolean {
  const trimmed = value.trim();
  return (
    trimmed.length > 0 &&
    Array.from(trimmed).length <= MAX_BUTTON_LABEL_LENGTH &&
    !/[\x00-\x1f\x7f]/.test(value)
  );
}
