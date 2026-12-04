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

// Local dashboard UI icons for built-in profiles (transparent RGBA PNGs).
export function getProfileIcon(profileId: unknown): string | null {
  return typeof profileId === "string" ? (profileIcons.get(profileId.trim()) ?? null) : null;
}
