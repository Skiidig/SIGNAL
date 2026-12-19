// Discord appearance preview for the production UI.
//
// The selected-activity card renders the authoritative sanitized PresenceSnapshot.
// The inspector card renders draft text that has already passed through the
// native sanitizer; it never implements a second privacy algorithm and never
// claims to be a live Discord message.

import { useState } from "react";
import type { ConnectionInfo, PresenceSnapshot, SelectionMode } from "../lib/types";
import type { UiRule } from "./types";
import {
  AUTHORIZED_ARTWORK_LABELS,
  isValidButtonLabel,
  isValidHttpsButtonUrl,
  isValidHttpsIconUrl,
  MAX_PRESENCE_BUTTONS,
  resolveAutoIconUrl,
  resolveLocalFirstPreviewUrl,
} from "../lib/appArtwork";
import { formatSessionClock } from "./sessionClock";
import { SessionClock } from "./sessionClockView";
import { Icon, AppIcon } from "./Icons";
import { Button } from "./Primitives";

function liveStatePill(connection: ConnectionInfo): string {
  switch (connection.state) {
    case "ready":
      return "Live · Connected";
    case "backoff":
      return "Live · Waiting to retry";
    case "connecting":
      return "Live · Connecting";
    case "error":
      return "Live · Needs attention";
    default:
      return "Live · Disconnected";
  }
}

function connectionDotClass(connection: ConnectionInfo): string {
  switch (connection.state) {
    case "ready":
      return "is-live";
    case "backoff":
      return "is-warn";
    case "connecting":
      return "is-idle";
    case "error":
      return "is-danger";
    default:
      return "is-off";
  }
}

function connectionLineClass(connection: ConnectionInfo): string {
  switch (connection.state) {
    case "ready":
      return "is-live";
    case "backoff":
      return "is-warn";
    case "error":
      return "is-danger";
    default:
      return "";
  }
}

function authorizedArtworkLabel(key: string): string | null {
  return Object.prototype.hasOwnProperty.call(AUTHORIZED_ARTWORK_LABELS, key)
    ? AUTHORIZED_ARTWORK_LABELS[key]
    : null;
}

export function isActivityDelivered(
  connection: ConnectionInfo | undefined,
  presence: PresenceSnapshot | null,
  mode: SelectionMode,
  isDraft: boolean,
): boolean {
  if (!connection || isDraft || mode === "paused" || !presence) return false;
  if (connection.mode !== "live" || connection.state !== "ready") return false;
  if (
    connection.publicationPending ||
    connection.queued ||
    connection.rateLimited ||
    connection.clearPending
  )
    return false;
  if (connection.lastSentAt === null || connection.connectedAppId === null) return false;
  if (presence.discordAppId !== null && connection.connectedAppId !== presence.discordAppId) {
    return false;
  }
  if (presence.updatedAtMs > 0 && connection.lastSentAt < presence.updatedAtMs) {
    return false;
  }
  return true;
}

export function DiscordPreviewCard({
  presence = null,
  rule = null,
  connection,
  startMs,
  mode,
  neutralKey = "signal_neutral",
  isDraft = false,
  updatePending = false,
  live = false,
  blockedReason = null,
  showHeader = true,
  showTimer = true,
  onResume,
  onConfigure,
  appKey = null,
  exeName = null,
}: {
  presence?: PresenceSnapshot | null;
  rule?: UiRule | null;
  /** Canonical app key for the extracted-exe-icon fallback (presence snapshots
   * carry none, so callers that know it — Overview, inspector — pass it). */
  appKey?: string | null;
  /** Executable name for the bundled-icon fallback, by exe name. */
  exeName?: string | null;
  connection?: ConnectionInfo;
  /** Authoritative Unix-ms session start, or null when no timer exists. */
  startMs: number | null;
  mode: SelectionMode;
  neutralKey?: string;
  isDraft?: boolean;
  /** Draft-only: show "Live · Update pending" instead of "Draft preview" when
   * unsaved edits or a real publication update are outstanding. */
  updatePending?: boolean;
  live?: boolean;
  blockedReason?: string | null;
  /** Set false when the host section already supplies its title and delivery status. */
  showHeader?: boolean;
  /** Set false when the host surface renders the single session clock itself. */
  showTimer?: boolean;
  onResume?: () => void;
  onConfigure?: () => void;
}) {
  const isLiveMode = connection ? connection.mode === "live" : live;
  const isLiveConnected = connection
    ? connection.mode === "live" && connection.state === "ready"
    : false;
  const delivered = isActivityDelivered(connection, presence, mode, isDraft);

  // Derive artwork keys and run hooks unconditionally, before any early return,
  // so switching between empty/paused and active views keeps hook order stable.
  const title = presence
    ? presence.activity.name ?? presence.displayName
    : rule?.displayName ?? "SIGNAL";
  const details = presence
    ? presence.activity.details ?? presence.displayName
    : rule?.details ?? rule?.activityLabel ?? "Active on desktop";
  const state = presence ? presence.activity.state ?? null : rule?.state ?? null;
  const validRuleIconUrl =
    !presence && rule?.iconUrl && isValidHttpsIconUrl(rule.iconUrl.trim())
      ? rule.iconUrl.trim()
      : null;
  const rawRuleAssetKey = !presence ? rule?.artwork.largeImage?.trim() || null : null;
  const explicitRuleAssetKey =
    rawRuleAssetKey && rawRuleAssetKey !== "signal_neutral" ? rawRuleAssetKey : null;
  const autoResolvedRuleUrl =
    !presence &&
    rule &&
    rule.source !== "builtin" &&
    !validRuleIconUrl &&
    !explicitRuleAssetKey
      ? resolveAutoIconUrl(rule.displayName, rule.exeName)
      : null;
  const requestedLarge = presence
    ? presence.activity.assets?.largeImage ?? null
    : validRuleIconUrl ?? explicitRuleAssetKey ?? autoResolvedRuleUrl ?? null;
  const requestedSmall = presence
    ? presence.activity.assets?.smallImage ?? null
    : rule?.artwork.smallImage ?? null;
  const largeKey = requestedLarge?.trim() || neutralKey;
  const isHttpsLarge = isValidHttpsIconUrl(largeKey);
  const requestedSmallKey = requestedSmall?.trim() || null;
  // Keyed by the requested artwork so a failure never suppresses a different
  // URL: changing largeKey retries immediately, with no reset-effect flash.
  const [failedLargeKey, setFailedLargeKey] = useState<string | null>(null);
  const largeLoadFailed = failedLargeKey !== null && failedLargeKey === largeKey;
  const [failedSmallKey, setFailedSmallKey] = useState<string | null>(null);
  const smallLoadFailed = failedSmallKey !== null && failedSmallKey === requestedSmallKey;

  if ((!presence && !rule) || (mode === "paused" && !isDraft)) {
    const emptyStatusLabel =
      isLiveMode && connection ? liveStatePill(connection) : "Simulated preview";
    const emptyTone =
      isLiveMode && connection
        ? {
            dot: connectionDotClass(connection),
            line: connectionLineClass(connection),
          }
        : { dot: "is-off", line: "" };
    return (
      <div className="discord-wrap">
        {showHeader ? (
          <div className="discord-section-head">
            <h3 className="discord-section-title">Discord appearance</h3>
            <span className={`status-line ${emptyTone.line}`.trim()}>
              <span className={`status-dot ${emptyTone.dot}`} aria-hidden="true" />
              <span className="status-text">{emptyStatusLabel}</span>
            </span>
          </div>
        ) : null}
        <div className="discord-empty" aria-label="Discord Rich Presence preview">
          <h3>
            {mode === "paused"
              ? "Preview paused"
              : blockedReason ?? "No application selected for preview"}
          </h3>
          <p>
            {mode === "paused"
              ? "Local activity continues. Resume to preview the active application."
              : "Turn on an app in Applications to preview how it will appear on Discord."}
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

  // Local-first: built-in Tier-2/dashboard CDN art resolves to its bundled
  // local copy; arbitrary custom HTTPS art passes through unchanged.
  const largeSrc = largeLoadFailed ? null : resolveLocalFirstPreviewUrl(largeKey);
  const bundledArtworkLabel = isHttpsLarge ? null : authorizedArtworkLabel(largeKey);
  const smallArtworkLabel =
    requestedSmallKey && !isValidHttpsIconUrl(requestedSmallKey)
      ? authorizedArtworkLabel(requestedSmallKey)
      : null;
  const smallSrc =
    requestedSmallKey && !smallLoadFailed
      ? resolveLocalFirstPreviewUrl(requestedSmallKey)
      : null;
  const largeIsRemote = largeSrc !== null && largeSrc.startsWith("https://");
  const smallIsRemote = smallSrc !== null && smallSrc.startsWith("https://");
  const timerVisible =
    showTimer &&
    (presence
      ? Boolean(presence.activity.timestamps?.start)
      : (rule?.showSessionTimer ?? true));
  const largeTooltip = presence
    ? presence.activity.assets?.largeText ?? presence.displayName
    : rule?.artwork.largeText ?? title;
  const smallTooltip = presence
    ? presence.activity.assets?.smallText ?? null
    : rule?.artwork.smallText ?? null;

  const previewButtons = presence
    ? (presence.activity.buttons ?? []).slice(0, MAX_PRESENCE_BUTTONS)
    : (rule?.buttons ?? [])
        .map((button) => ({ label: button.label.trim(), url: button.url.trim() }))
        .filter((button) => isValidButtonLabel(button.label) && isValidHttpsButtonUrl(button.url))
        .slice(0, MAX_PRESENCE_BUTTONS);

  const sectionPillLabel = isDraft
    ? updatePending && isLiveConnected
      ? "Live · Update pending"
      : "Draft preview"
    : isLiveMode && connection
      ? delivered
        ? "Live · Delivered"
        : isLiveConnected
          ? "Live · Update pending"
          : liveStatePill(connection)
      : "Simulated preview";
  const sectionTone = isDraft
    ? updatePending && isLiveConnected
      ? { dot: "is-live", line: "" }
      : { dot: "is-idle", line: "" }
    : isLiveMode && connection
      ? delivered
        ? { dot: "is-live", line: "is-live" }
        : isLiveConnected
          ? { dot: "is-live", line: "" }
          : {
              dot: connectionDotClass(connection),
              line: connectionLineClass(connection),
            }
      : { dot: "is-off", line: "" };

  return (
    <div className="discord-wrap">
      {showHeader ? (
        <div className="discord-section-head">
          <h3 className="discord-section-title">Discord appearance</h3>
          <span className={`status-line ${sectionTone.line}`.trim()}>
            <span className={`status-dot ${sectionTone.dot}`} aria-hidden="true" />
            <span className="status-text">{sectionPillLabel}</span>
          </span>
        </div>
      ) : null}

      <article className="discord-card" aria-label="Discord Rich Presence preview">
        <div className="discord-card-body">
          <div className="discord-art-frame">
            {largeSrc ? (
              <img
                src={largeSrc}
                alt=""
                title={largeTooltip || bundledArtworkLabel || undefined}
                className="discord-large-art"
                width={68}
                height={68}
                draggable={false}
                referrerPolicy={largeIsRemote ? "no-referrer" : undefined}
                onError={() => setFailedLargeKey(largeKey)}
              />
            ) : rule ? (
              <AppIcon
                profileId={rule.source === "builtin" ? rule.id : undefined}
                appKey={appKey ?? rule.key}
                exeName={exeName ?? rule.exeName}
                name={rule.displayName}
                category={rule.category}
                size={68}
              />
            ) : presence ? (
              // Presence snapshots carry no app key/exe name, so callers pass
              // them via props; AppIcon degrades to its bundled profile
              // artwork or a clean monogram instead of a broken image.
              <AppIcon
                profileId={presence.profileId}
                appKey={appKey ?? undefined}
                exeName={exeName ?? undefined}
                name={presence.displayName}
                category={presence.category}
                size={68}
              />
            ) : (
              <Icon name="presence" size={34} />
            )}
            {smallSrc ? (
              <img
                src={smallSrc}
                alt=""
                title={smallTooltip || smallArtworkLabel || undefined}
                className="discord-small-art"
                width={22}
                height={22}
                draggable={false}
                referrerPolicy={smallIsRemote ? "no-referrer" : undefined}
                onError={() => setFailedSmallKey(requestedSmallKey)}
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
                <SessionClock
                  startMs={startMs}
                  format={(elapsed) =>
                    elapsed !== null
                      ? `${formatSessionClock(elapsed)} elapsed`
                      : "Timer starts when running"
                  }
                />
              </div>
            ) : null}
          </div>
        </div>

        {previewButtons.length > 0 ? (
          <div className="discord-buttons" aria-label="Discord presence buttons preview">
            {previewButtons.map((button, index) => (
              <div
                key={`${button.label}-${index}`}
                className="discord-btn-pill"
                title={button.url}
              >
                <span>{button.label}</span>
              </div>
            ))}
          </div>
        ) : null}
      </article>
    </div>
  );
}
