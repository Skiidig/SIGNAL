// Discord appearance preview for the production UI.
//
// The selected-activity card renders the authoritative sanitized PresenceSnapshot.
// The inspector card renders draft text that has already passed through the
// native sanitizer; it never implements a second privacy algorithm and never
// claims to be a live Discord message.

import type { ConnectionInfo, PresenceSnapshot, SelectionMode } from "../lib/types";
import type { UiRule } from "./types";
import { getAuthorizedAssetPreview } from "../lib/appArtwork";
import { formatSessionClock } from "./sessionClock";
import { Icon, AppIcon } from "./Icons";
import { Button, StatusPill } from "./Primitives";

function liveStatePill(connection: ConnectionInfo): string {
  switch (connection.state) {
    case "ready":
      return "Live · Connected";
    case "backoff":
      return "Live · Waiting to retry";
    case "connecting":
    case "handshaking":
      return "Live · Connecting";
    case "error":
      return "Live · Needs attention";
    default:
      return "Live · Disconnected";
  }
}

function liveStateKicker(connection: ConnectionInfo): string {
  switch (connection.state) {
    case "ready":
      return "Live · Connected";
    case "backoff":
      return "Retrying";
    case "connecting":
    case "handshaking":
      return "Connecting";
    case "error":
      return "Error";
    default:
      return "Disconnected";
  }
}

function isActivityDelivered(
  connection: ConnectionInfo | undefined,
  presence: PresenceSnapshot | null,
  mode: SelectionMode,
  isDraft: boolean,
): boolean {
  if (!connection || isDraft || mode === "paused" || !presence) return false;
  if (connection.mode !== "live" || connection.state !== "ready") return false;
  if (connection.publicationPending || connection.queued || connection.clearPending) return false;
  if (connection.lastSentAt === null || connection.connectedAppId === null) return false;
  if (presence.discordAppId !== null && connection.connectedAppId !== presence.discordAppId) {
    return false;
  }
  if (presence.updatedAtMs > 0 && connection.lastSentAt < presence.updatedAtMs) {
    return false;
  }
  return true;
}

const artworkLabels: Record<string, string> = {
  signal_neutral: "SIGNAL neutral",
  app_opencode: "OpenCode (authorized)",
  app_codex: "Codex (authorized)",
  app_antigravity: "Antigravity (authorized)",
  app_command_code: "Command Code (authorized)",
  app_hermes: "Hermes Agent (authorized)",
  app_deepseek: "DeepSeek Harness (authorized)",
  app_claude: "Claude Code (authorized)",
  app_orca: "Orca (authorized)",
  app_vscode: "Visual Studio Code (authorized)",
  app_blender: "Blender (authorized)",
  app_figma: "Figma (authorized)",
  app_github_desktop: "GitHub Desktop (authorized)",
  app_comet: "Comet (authorized)",
};

export function DiscordPreviewCard({
  presence = null,
  rule = null,
  connection,
  elapsedMs,
  mode,
  neutralKey = "signal_neutral",
  isDraft = false,
  live = false,
  blockedReason = null,
  onResume,
  onConfigure,
}: {
  presence?: PresenceSnapshot | null;
  rule?: UiRule | null;
  connection?: ConnectionInfo;
  /** Elapsed milliseconds since the authoritative session start, or null. */
  elapsedMs: number | null;
  mode: SelectionMode;
  neutralKey?: string;
  isDraft?: boolean;
  live?: boolean;
  blockedReason?: string | null;
  onResume?: () => void;
  onConfigure?: () => void;
}) {
  const isLiveMode = connection ? connection.mode === "live" : live;
  const isLiveConnected = connection
    ? connection.mode === "live" && connection.state === "ready"
    : false;
  const delivered = isActivityDelivered(connection, presence, mode, isDraft);

  if ((!presence && !rule) || (mode === "paused" && !isDraft)) {
    return (
      <div className="discord-wrap">
        <div className="discord-section-head">
          <h3 className="discord-section-title">Discord appearance</h3>
          <StatusPill tone="muted">
            {isLiveMode && connection ? liveStatePill(connection) : "Simulated preview"}
          </StatusPill>
        </div>
        <div className="discord-empty" aria-label="Discord Rich Presence preview">
          <h3>
            {mode === "paused"
              ? "Preview paused"
              : blockedReason ?? "No application selected for preview"}
          </h3>
          <p>
            {mode === "paused"
              ? "Local detection continues. Resume to preview the active application."
              : "Enable sharing on a running application to preview how it will appear on Discord."}
          </p>
          {mode === "paused" && onResume ? (
            <div>
              <Button variant="primary" size="sm" icon="play" onClick={onResume}>
                Resume preview
              </Button>
            </div>
          ) : onConfigure ? (
            <div>
              <Button variant="secondary" size="sm" icon="apps" onClick={onConfigure}>
                Open Applications
              </Button>
            </div>
          ) : null}
        </div>
      </div>
    );
  }

  const title = presence
    ? presence.activity.name ?? presence.displayName
    : rule?.displayName ?? "SIGNAL";
  const details = presence
    ? presence.activity.details ?? presence.displayName
    : rule?.details ?? rule?.activityLabel ?? "Active on desktop";
  const state = presence ? presence.activity.state ?? null : rule?.state ?? null;
  const requestedLarge = presence
    ? presence.activity.assets?.largeImage ?? null
    : rule?.artwork.largeImage ?? null;
  const requestedSmall = presence
    ? presence.activity.assets?.smallImage ?? null
    : rule?.artwork.smallImage ?? null;
  const largeKey = requestedLarge?.trim() || neutralKey;
  const largeSrc = getAuthorizedAssetPreview(largeKey);
  const usingFallback = largeSrc === null && requestedLarge !== null;
  const smallSrc = requestedSmall ? getAuthorizedAssetPreview(requestedSmall) : null;
  const timerVisible = presence
    ? Boolean(presence.activity.timestamps?.start)
    : (rule?.showSessionTimer ?? true);
  const artworkName = largeSrc
    ? artworkLabels[largeKey] ?? largeKey
    : requestedLarge
      ? `${requestedLarge} (not bundled)`
      : artworkLabels[neutralKey] ?? neutralKey;
  const largeTooltip = presence
    ? presence.activity.assets?.largeText ?? presence.displayName
    : rule?.artwork.largeText ?? title;
  const smallTooltip = presence
    ? presence.activity.assets?.smallText ?? null
    : rule?.artwork.smallText ?? null;

  const sectionPillLabel = isDraft
    ? "Draft preview"
    : isLiveMode && connection
      ? delivered
        ? "Live · Delivered"
        : isLiveConnected
          ? "Live · Update pending"
          : liveStatePill(connection)
      : "Simulated preview";
  const kickerLabel = isLiveMode && connection
    ? isDraft
      ? isLiveConnected
        ? "Live draft"
        : liveStateKicker(connection)
      : delivered
        ? "Live · Connected"
        : isLiveConnected
          ? "Connected · Pending"
          : liveStateKicker(connection)
    : "Offline mock";

  return (
    <div className="discord-wrap">
      <div className="discord-section-head">
        <h3 className="discord-section-title">Discord appearance</h3>
        <StatusPill tone="muted">{sectionPillLabel}</StatusPill>
      </div>

      <article className="discord-card" aria-label="Discord Rich Presence preview">
        <div className="discord-card-top">
          <span className="discord-card-kicker">Playing</span>
          <span className="discord-card-kicker">{kickerLabel}</span>
        </div>

        <div className="discord-card-body">
          <div className="discord-art-frame">
            {largeSrc ? (
              <img
                src={largeSrc}
                alt=""
                title={largeTooltip || undefined}
                className="discord-large-art"
                width={68}
                height={68}
                draggable={false}
              />
            ) : rule ? (
              <AppIcon
                profileId={rule.source === "builtin" ? rule.id : undefined}
                appKey={rule.key}
                name={rule.displayName}
                category={rule.category}
                size={68}
              />
            ) : (
              <Icon name="presence" size={34} />
            )}
            {smallSrc ? (
              <img
                src={smallSrc}
                alt=""
                title={smallTooltip || undefined}
                className="discord-small-art"
                width={22}
                height={22}
                draggable={false}
              />
            ) : null}
          </div>

          <div className="discord-copy">
            <div className="discord-app-name">{title}</div>
            <div className="discord-line">{details}</div>
            {state ? <div className="discord-line is-secondary">{state}</div> : null}
            {timerVisible ? (
              <div className="discord-timer">
                <Icon name="clock" size={12} />
                <span>
                  {elapsedMs !== null
                    ? `${formatSessionClock(elapsedMs)} elapsed`
                    : "Timer starts when running"}
                </span>
              </div>
            ) : null}
          </div>
        </div>
      </article>

      <div className="discord-honesty-bar">
        <span className="discord-artwork-source">
          <Icon name="info" size={13} />
          <span>Local app icon: desktop UI only</span>
        </span>
        <span>
          Discord artwork: {artworkName}
          {usingFallback ? " (fallback)" : ""}
        </span>
      </div>
    </div>
  );
}
