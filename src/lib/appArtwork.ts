import { DEFAULT_DISCORD_APPLICATION_ID } from "./types";

const NEUTRAL_ARTWORK_URL = "/assets/artwork/signal_neutral.png";

/** Must match `signal_core::icon::TIER2_ICON_BASE_URL`. */
export const TIER2_ICON_BASE_URL =
  "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons";

/** Tier-1 Portal keys (plus neutral) mirrored in assets/discord-icons/. */
export const TIER1_CDN_ICON_KEYS = [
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
  "signal_neutral",
] as const;

const TIER1_CDN_KEY_SET = new Set<string>(TIER1_CDN_ICON_KEYS);

export function tier1CdnIconUrl(assetKey: unknown): string | null {
  if (typeof assetKey !== "string") return null;
  const key = assetKey.trim();
  return TIER1_CDN_KEY_SET.has(key) ? `${TIER2_ICON_BASE_URL}/${key}.png` : null;
}

/**
 * Mirror `signal_core::icon::resolve_asset_for_app_id`: built-in app ID keeps
 * Tier-1 Portal keys; a custom app ID maps them (and `signal_neutral`) to the
 * mirrored jsDelivr CDN PNG so custom-ID users do not get blank icons.
 */
export function resolveAssetForAppId(
  assetKey: string,
  appId: string | null | undefined,
): string {
  const trimmed = typeof appId === "string" ? appId.trim() : "";
  const custom = trimmed.length > 0 && trimmed !== DEFAULT_DISCORD_APPLICATION_ID;
  if (custom) {
    const url = tier1CdnIconUrl(assetKey);
    if (url) return url;
  }
  return assetKey;
}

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
  // Tier-2 built-ins: bundled 128px copies emitted by
  // scripts/build-discord-icons.py (offline-safe list icons).
  ["t3-code", "/assets/icons/t3-code.png"],
  ["claude-desktop", "/assets/icons/claude-desktop.png"],
  ["cursor", "/assets/icons/cursor.png"],
  ["windsurf", "/assets/icons/windsurf.png"],
  ["vscode-insiders", "/assets/icons/vscode-insiders.png"],
  ["zed", "/assets/icons/zed.png"],
  ["intellij-idea", "/assets/icons/intellij-idea.png"],
  ["webstorm", "/assets/icons/webstorm.png"],
  ["pycharm", "/assets/icons/pycharm.png"],
  ["android-studio", "/assets/icons/android-studio.png"],
  ["visual-studio", "/assets/icons/visual-studio.png"],
  ["windows-terminal", "/assets/icons/windows-terminal.png"],
  ["warp", "/assets/icons/warp.png"],
  ["postman", "/assets/icons/postman.png"],
  ["docker-desktop", "/assets/icons/docker-desktop.png"],
  ["dbeaver", "/assets/icons/dbeaver.png"],
  ["bruno", "/assets/icons/bruno.png"],
  ["sublime-text", "/assets/icons/sublime-text.png"],
  ["neovim", "/assets/icons/neovim.png"],
  ["photoshop", "/assets/icons/photoshop.png"],
  ["illustrator", "/assets/icons/illustrator.png"],
  ["premiere-pro", "/assets/icons/premiere-pro.png"],
  ["after-effects", "/assets/icons/after-effects.png"],
  ["davinci-resolve", "/assets/icons/davinci-resolve.png"],
  ["autocad", "/assets/icons/autocad.png"],
  ["sketchup", "/assets/icons/sketchup.png"],
  ["revit", "/assets/icons/revit.png"],
  ["unreal-engine", "/assets/icons/unreal-engine.png"],
  ["unity", "/assets/icons/unity.png"],
  ["aseprite", "/assets/icons/aseprite.png"],
  ["krita", "/assets/icons/krita.png"],
  ["gimp", "/assets/icons/gimp.png"],
  ["obs-studio", "/assets/icons/obs-studio.png"],
  ["fl-studio", "/assets/icons/fl-studio.png"],
  ["ableton-live", "/assets/icons/ableton-live.png"],
  ["audacity", "/assets/icons/audacity.png"],
  ["obsidian", "/assets/icons/obsidian.png"],
  ["notion", "/assets/icons/notion.png"],
  ["microsoft-word", "/assets/icons/microsoft-word.png"],
  ["microsoft-excel", "/assets/icons/microsoft-excel.png"],
  ["microsoft-powerpoint", "/assets/icons/microsoft-powerpoint.png"],
  ["libreoffice", "/assets/icons/libreoffice.png"],
  ["zen-browser", "/assets/icons/zen-browser.png"],
  ["arc", "/assets/icons/arc.png"],
  ["chrome", "/assets/icons/chrome.png"],
  ["brave", "/assets/icons/brave.png"],
  ["firefox", "/assets/icons/firefox.png"],
  ["microsoft-edge", "/assets/icons/microsoft-edge.png"],
  ["vivaldi", "/assets/icons/vivaldi.png"],
  ["opera", "/assets/icons/opera.png"],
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

/**
 * Built-in profile id by lowercased exe basename. Mirrors the primary
 * executable of every `BUILTIN_PROFILES` entry in
 * `crates/signal-core/src/registry.rs` (plus known aliases). Lets list rows
 * resolve a bundled icon even when no rule/profileId is attached — e.g.
 * Installed-tab catalog entries, which carry only a canonical app key.
 */
export const BUILTIN_PROFILE_ID_BY_EXE = new Map<string, string>([
  ["opencode.exe", "opencode"],
  ["opencode-desktop.exe", "opencode"],
  ["chatgpt.exe", "codex-desktop"],
  ["codex.exe", "codex-cli"],
  ["antigravity.exe", "antigravity"],
  ["command code.exe", "commandcode"],
  ["hermes agent.exe", "hermes"],
  ["deepseek harness.exe", "deepseek-harness"],
  ["claude.exe", "claude-code"],
  ["orca.exe", "orca"],
  ["code.exe", "vscode"],
  ["code - insiders.exe", "vscode-insiders"],
  ["blender.exe", "blender"],
  ["figma.exe", "figma"],
  ["githubdesktop.exe", "github-desktop"],
  ["comet.exe", "comet"],
  ["t3 code.exe", "t3-code"],
  ["t3 code (beta).exe", "t3-code"],
  ["cursor.exe", "cursor"],
  ["windsurf.exe", "windsurf"],
  ["zed.exe", "zed"],
  ["idea64.exe", "intellij-idea"],
  ["webstorm64.exe", "webstorm"],
  ["pycharm64.exe", "pycharm"],
  ["rustrover64.exe", "rustrover"],
  ["studio64.exe", "android-studio"],
  ["devenv.exe", "visual-studio"],
  ["windowsterminal.exe", "windows-terminal"],
  ["warp.exe", "warp"],
  ["postman.exe", "postman"],
  ["docker desktop.exe", "docker-desktop"],
  ["dbeaver.exe", "dbeaver"],
  ["bruno.exe", "bruno"],
  ["sublime_text.exe", "sublime-text"],
  ["nvim.exe", "neovim"],
  ["neovide.exe", "neovim"],
  ["photoshop.exe", "photoshop"],
  ["illustrator.exe", "illustrator"],
  ["adobe premiere pro.exe", "premiere-pro"],
  ["afterfx.exe", "after-effects"],
  ["resolve.exe", "davinci-resolve"],
  ["acad.exe", "autocad"],
  ["sketchup.exe", "sketchup"],
  ["revit.exe", "revit"],
  ["unrealeditor.exe", "unreal-engine"],
  ["unity.exe", "unity"],
  ["aseprite.exe", "aseprite"],
  ["krita.exe", "krita"],
  ["gimp.exe", "gimp"],
  ["gimp-2.10.exe", "gimp"],
  ["gimp-3.0.exe", "gimp"],
  ["obs64.exe", "obs-studio"],
  ["fl64.exe", "fl-studio"],
  ["fl.exe", "fl-studio"],
  ["ableton live 12 suite.exe", "ableton-live"],
  ["ableton live 11 suite.exe", "ableton-live"],
  ["audacity.exe", "audacity"],
  ["obsidian.exe", "obsidian"],
  ["notion.exe", "notion"],
  ["winword.exe", "microsoft-word"],
  ["excel.exe", "microsoft-excel"],
  ["powerpnt.exe", "microsoft-powerpoint"],
  ["soffice.exe", "libreoffice"],
  ["zen.exe", "zen-browser"],
  ["arc.exe", "arc"],
  ["chrome.exe", "chrome"],
  ["brave.exe", "brave"],
  ["firefox.exe", "firefox"],
  ["msedge.exe", "microsoft-edge"],
  ["vivaldi.exe", "vivaldi"],
  ["opera.exe", "opera"],
]);

const BUILTIN_EXES_BY_PROFILE_ID: ReadonlyMap<string, readonly string[]> = (() => {
  const reverse = new Map<string, string[]>();
  for (const [exe, profileId] of BUILTIN_PROFILE_ID_BY_EXE) {
    const names = reverse.get(profileId) ?? [];
    if (!names.includes(exe)) names.push(exe);
    reverse.set(profileId, names);
  }
  return reverse;
})();

/** Known executable basenames (lowercased) owned by a built-in profile. */
export function getBuiltinExeNamesByProfileId(profileId: unknown): string[] {
  if (typeof profileId !== "string") return [];
  return [...(BUILTIN_EXES_BY_PROFILE_ID.get(profileId.trim()) ?? [])];
}

/** Built-in profile id owning an executable basename/path, or null. */
export function getBuiltinProfileIdForExe(exeName: unknown): string | null {
  if (typeof exeName !== "string") return null;
  const exe = exeName.trim().toLowerCase().split(/[\\/]/).pop() ?? "";
  return BUILTIN_PROFILE_ID_BY_EXE.get(exe) ?? null;
}

/** Bundled list icon for an exe basename (and display name, for the shared
 * `claude.exe` stem). Returns null when the exe maps to no bundled icon —
 * including `rustrover`, which has no verified icon anywhere. */
export function getBundledProfileIconForExe(
  exeName: unknown,
  displayName?: unknown,
): string | null {
  if (typeof exeName !== "string") return null;
  const exe = exeName.trim().toLowerCase();
  if (
    exe === "claude.exe" &&
    typeof displayName === "string" &&
    /desktop/i.test(displayName)
  ) {
    return getProfileIcon("claude-desktop");
  }
  const profileId = BUILTIN_PROFILE_ID_BY_EXE.get(exe);
  return profileId ? getProfileIcon(profileId) : null;
}

/** Bundled icon for a list row: by profile id first, then by exe name. */
export function resolveBundledProfileIcon(
  profileId: unknown,
  exeName: unknown,
  displayName?: unknown,
): string | null {
  return getProfileIcon(profileId) ?? getBundledProfileIconForExe(exeName, displayName);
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

/**
 * Curated Tier-2 repo icons (`assets/discord-icons/<id>.png`) for known apps
 * that are not covered by the homarr dashboard-icons pack. These resolve to
 * the SIGNAL repository CDN instead of the homarr CDN.
 */
const CURATED_TIER2_ICON_IDS = new Map<string, string>([
  ["t3-code", "t3-code"],
  ["t3-code-beta", "t3-code"],
  ["visual-studio", "visual-studio"],
  ["devenv", "visual-studio"],
  ["bruno", "bruno"],
  ["aseprite", "aseprite"],
  ["fl-studio", "fl-studio"],
  ["fl64", "fl-studio"],
  ["fl", "fl-studio"],
  ["ableton-live", "ableton-live"],
  ["ableton", "ableton-live"],
  ["audacity", "audacity"],
  ["microsoft-word", "microsoft-word"],
  ["winword", "microsoft-word"],
  ["microsoft-excel", "microsoft-excel"],
  ["excel", "microsoft-excel"],
  ["microsoft-powerpoint", "microsoft-powerpoint"],
  ["powerpnt", "microsoft-powerpoint"],
  ["libreoffice", "libreoffice"],
  ["soffice", "libreoffice"],
  ["vivaldi", "vivaldi"],
]);

const CURATED_TIER2_ICON_PREFIXES: ReadonlyArray<readonly [string, string]> = [
  ["t3-code-", "t3-code"],
  ["ableton-live-", "ableton-live"],
];

/**
 * Curated Tier-1 CDN icon keys for known apps not covered by the homarr
 * dashboard-icons pack. Normalized app/exe identifiers map to mirrored
 * `app_*.png` asset keys served from the Tier-2 repo CDN.
 */
const CURATED_TIER1_ICON_KEYS = new Map<string, string>([
  ["command-code", "app_command_code"],
  ["commandcode", "app_command_code"],
  ["hermes-agent", "app_hermes"],
  ["hermes", "app_hermes"],
  ["orca", "app_orca"],
  ["comet", "app_comet"],
]);

function lookupTier1IconKey(normalized: string): string | null {
  return CURATED_TIER1_ICON_KEYS.get(normalized) ?? null;
}

function lookupTier2IconId(normalized: string): string | null {
  if (!normalized) return null;
  const direct = CURATED_TIER2_ICON_IDS.get(normalized);
  if (direct) return direct;
  for (const [prefix, id] of CURATED_TIER2_ICON_PREFIXES) {
    if (normalized.startsWith(prefix)) return id;
  }
  return null;
}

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
 * mirroring `signal_core::icon::resolve_app_icon`. Curated Tier-2 repo icons
 * resolve to `TIER2_ICON_BASE_URL`, curated Tier-1 keys resolve to their
 * mirrored repo CDN PNG, and curated homarr slugs resolve to the
 * dashboard-icons CDN. Returns `null` when nothing matches (caller falls back
 * to neutral artwork).
 */
export function resolveAutoIconUrl(appName: string, exeName: string): string | null {
  const tier2Id =
    lookupTier2IconId(normalizeIconSlug(appName)) ??
    lookupTier2IconId(normalizeIconSlug(exeName));
  if (tier2Id) return `${TIER2_ICON_BASE_URL}/${tier2Id}.png`;
  const tier1Key =
    lookupTier1IconKey(normalizeIconSlug(appName)) ??
    lookupTier1IconKey(normalizeIconSlug(exeName));
  if (tier1Key) {
    const url = tier1CdnIconUrl(tier1Key);
    if (url) return url;
  }
  const slug =
    lookupAutoIconSlug(normalizeIconSlug(appName)) ??
    lookupAutoIconSlug(normalizeIconSlug(exeName));
  return slug ? `${DASHBOARD_ICONS_BASE_URL}/${slug}.png` : null;
}

// Reverse lookup for dashboard-icons slugs: slug -> canonical app/exe names
// that curated-map to it, in insertion order. Lets a homarr slug such as
// `adobe-photoshop` or `google-chrome` resolve to its bundled local PNG
// (`photoshop`, `chrome`) instead of the CDN original.
const AUTO_SLUG_CANONICALS = new Map<string, string[]>();
for (const [canonical, slug] of CURATED_AUTO_ICON_SLUGS) {
  const existing = AUTO_SLUG_CANONICALS.get(slug);
  if (existing) existing.push(canonical);
  else AUTO_SLUG_CANONICALS.set(slug, [canonical]);
}

function localPathForIconSlug(slug: string): string | null {
  const direct = getProfileIcon(slug) ?? bundledArtwork.get(slug) ?? null;
  if (direct) return direct;
  for (const canonical of AUTO_SLUG_CANONICALS.get(slug) ?? []) {
    const local = getProfileIcon(canonical) ?? bundledArtwork.get(canonical) ?? null;
    if (local) return local;
  }
  const tier2Id = lookupTier2IconId(slug);
  if (tier2Id) {
    const local = getProfileIcon(tier2Id) ?? bundledArtwork.get(tier2Id) ?? null;
    if (local) return local;
  }
  const tier1Key = lookupTier1IconKey(slug);
  return tier1Key ? (bundledArtwork.get(tier1Key) ?? null) : null;
}

/**
 * Local-first preview resolver for artwork URLs shown in the desktop UI
 * (Discord preview card, icon-URL field thumbnails). Built-in art served from
 * the Tier-2 repo CDN (`TIER2_ICON_BASE_URL/<id|app_*>.png`) or the bundled
 * dashboard-icons CDN (`DASHBOARD_ICONS_BASE_URL/<slug>.png`) is mapped to its
 * bundled local copy under `/assets/{agents,icons,artwork}/` whenever one
 * exists, so Preview/offline mode never depends on jsDelivr (and never shows
 * stale CDN art). Authorized bundled keys map the same way, already-local
 * `/assets/` paths pass through, and arbitrary valid HTTPS URLs (a user's own
 * custom icon) pass through unchanged. CDN ids with no local copy fall through
 * to their original URL; anything else (non-HTTPS, path traversal, nested CDN
 * paths) resolves to `null` so callers fall back to a bundled icon/monogram.
 */
export function resolveLocalFirstPreviewUrl(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed) return null;

  const tier2Prefix = `${TIER2_ICON_BASE_URL}/`;
  if (trimmed.startsWith(tier2Prefix)) {
    const match = /^([a-z0-9][a-z0-9_-]*)\.png$/i.exec(trimmed.slice(tier2Prefix.length));
    if (!match) return null;
    const id = match[1]!.toLowerCase();
    return bundledArtwork.get(id) ?? localPathForIconSlug(id) ?? trimmed;
  }

  const dashboardPrefix = `${DASHBOARD_ICONS_BASE_URL}/`;
  if (trimmed.startsWith(dashboardPrefix)) {
    const match = /^([a-z0-9][a-z0-9-]*)\.png$/i.exec(trimmed.slice(dashboardPrefix.length));
    if (!match) return null;
    const slug = match[1]!.toLowerCase();
    return localPathForIconSlug(slug) ?? trimmed;
  }

  const authorized = getAuthorizedAssetPreview(trimmed);
  if (authorized) return authorized;
  if (
    trimmed.startsWith("/assets/") &&
    !trimmed.includes("..") &&
    !trimmed.includes("\\") &&
    !/[?#]/.test(trimmed)
  ) {
    return trimmed;
  }
  return isValidHttpsIconUrl(trimmed) ? trimmed : null;
}

export const MAX_BUTTON_LABEL_LENGTH = 32;
export const MAX_BUTTON_URL_LENGTH = 512;
export const MAX_PRESENCE_BUTTONS = 2;

function stripTrailingDots(host: string): string {
  return host.replace(/\.+$/, "");
}

/**
 * Strict dotted-quad IPv4 parse (mirrors Rust `Ipv4Addr`): exactly four
 * decimal octets `0`–`255`, no leading zeros, no shorthand/hex/octal forms.
 */
function parseDottedQuadIPv4(
  host: string,
): readonly [number, number, number, number] | null {
  const parts = host.split(".");
  if (parts.length !== 4) return null;
  const octets: number[] = [];
  for (const part of parts) {
    if (!/^\d+$/.test(part)) return null;
    if (part.length > 1 && part.startsWith("0")) return null;
    const octet = Number(part);
    if (!Number.isInteger(octet) || octet < 0 || octet > 255) return null;
    octets.push(octet);
  }
  return [octets[0]!, octets[1]!, octets[2]!, octets[3]!];
}

/** Non-public IPv4 ranges (superset of Rust `is_non_public_ipv4`). */
function isNonPublicIPv4Octets(octets: readonly [number, number, number, number]): boolean {
  const [a, b, c, d] = octets;
  return (
    a === 0 || // 0.0.0.0/8 unspecified
    a === 10 || // 10.0.0.0/8 RFC1918 private
    a === 127 || // 127.0.0.0/8 loopback
    (a === 169 && b === 254) || // 169.254.0.0/16 link-local
    (a === 172 && b >= 16 && b <= 31) || // 172.16.0.0/12 RFC1918 private
    (a === 192 && b === 168) || // 192.168.0.0/16 RFC1918 private
    (a >= 224 && a <= 239) || // 224.0.0.0/4 multicast
    (a === 255 && b === 255 && c === 255 && d === 255) // broadcast
  );
}

/**
 * Whether a hostname candidate (raw authority host or WHATWG-normalized
 * `parsed.hostname`, trailing dots stripped, case-insensitive) is one that
 * must never be treated as a public HTTPS host: `localhost` / `*.localhost`
 * / `*.local`, a bracketed IPv6 literal, a non-public IPv4 literal, or an
 * all-numeric host that is not a valid dotted-quad IPv4.
 */
function isBlockedHostCandidate(candidate: string): boolean {
  const normalized = stripTrailingDots(candidate.toLowerCase());
  if (!normalized) return true;
  if (normalized.startsWith("[")) return true;
  if (
    normalized === "localhost" ||
    normalized.endsWith(".localhost") ||
    normalized.endsWith(".local")
  ) {
    return true;
  }
  const octets = parseDottedQuadIPv4(normalized);
  if (octets && isNonPublicIPv4Octets(octets)) return true;
  const labels = normalized.split(".");
  const allNumeric = labels.every((label) => /^\d+$/.test(label));
  if (allNumeric && !octets) return true;
  return false;
}

/**
 * Strictly validates an `https://` URL up to `maxLength` characters.
 * Mirrors `signal_core::icon::is_valid_https_url`, plus a WHATWG `URL`
 * normalization pass so shorthand (`127.1`), hex (`0x7f000001`), octal
 * (`0177.0.0.1`), and 32-bit integer (`2130706433`) IPv4 spellings — which
 * `URL` normalizes to dotted-quad (`127.0.0.1`) — are rejected as well.
 * Both the raw authority host and `parsed.hostname` (trailing dots
 * stripped) are inspected for reserved names and non-public IPv4 ranges.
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
  // Bracketed IPv6 literals are never an accepted hostname form here
  // (loopback, link-local, unique-local, IPv4-mapped, and every other
  // spelling), matching the Rust validator.
  if (authority.startsWith("[")) return false;
  const colonIdx = authority.lastIndexOf(":");
  let host = authority;
  if (colonIdx !== -1) {
    const portStr = authority.slice(colonIdx + 1);
    if (!/^\d+$/.test(portStr)) return false;
    const port = Number(portStr);
    if (!Number.isInteger(port) || port < 1 || port > 65535) return false;
    host = authority.slice(0, colonIdx);
  }
  if (!host || host.includes(":")) return false;
  if (!host || !host.includes(".") || host.startsWith(".") || host.endsWith(".") || host.includes("..")) {
    return false;
  }
  // WHATWG normalization: reject anything `URL` cannot parse (e.g.
  // `999.1.1.1`), non-HTTPS schemes, embedded credentials, and `:0` ports.
  // Shorthand/hex/octal/integer IPv4 spellings normalize to dotted-quad in
  // `parsed.hostname` and are caught by the candidate checks below.
  let parsed: URL;
  try {
    parsed = new URL(value);
  } catch {
    return false;
  }
  if (parsed.protocol !== "https:") return false;
  if (parsed.username || parsed.password) return false;
  if (parsed.port !== "") {
    const parsedPort = Number(parsed.port);
    if (!Number.isInteger(parsedPort) || parsedPort < 1 || parsedPort > 65535) return false;
  }
  if (isBlockedHostCandidate(host) || isBlockedHostCandidate(parsed.hostname)) {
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
