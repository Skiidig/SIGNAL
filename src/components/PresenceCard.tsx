import type {
  ArtworkConfig,
  Category,
  ConnectionInfo,
  PresenceSnapshot,
} from "../lib/types";
import { getAuthorizedAssetPreview } from "../lib/appArtwork";
import { formatClock } from "../lib/format";
import { AppGlyph, Badge, useNow } from "./ui";

export interface PresencePreviewOverride {
  details: string;
  state: string;
  showTimer: boolean;
  artwork: ArtworkConfig;
  displayName?: string;
  title?: string;
  profileId?: string;
  category?: Category;
}

type PreviewTone = "green" | "amber" | "warn" | "red" | "outline";

function previewStatus(connection: ConnectionInfo): { label: string; tone: PreviewTone } {
  if (connection.mode === "mock") {
    return connection.state === "error"
      ? { label: "Preview needs attention", tone: "red" }
      : { label: "Preview mode", tone: "amber" };
  }
  switch (connection.state) {
    case "ready":
      return { label: "Live", tone: "green" };
    case "connecting":
    case "handshaking":
      return { label: "Connecting", tone: "warn" };
    case "backoff":
      return { label: "Reconnecting", tone: "warn" };
    case "error":
      return { label: "Connection error", tone: "red" };
    default:
      return {
        label: connection.appIdConfigured ? "Discord offline" : "App ID required",
        tone: "outline",
      };
  }
}

export function PresenceCard({
  presence,
  connection,
  override,
  compact = false,
  className = "",
}: {
  presence: PresenceSnapshot | null;
  connection: ConnectionInfo;
  override?: PresencePreviewOverride;
  compact?: boolean;
  className?: string;
}) {
  const now = useNow(1000, Boolean(presence || override));
  const active = presence ?? null;
  const dynamicTitle = override?.title ?? active?.activity.name;
  const displayName = override?.displayName ?? active?.displayName ?? "SIGNAL";
  const title = dynamicTitle ?? displayName;
  const visibleDetails = override?.details ?? active?.activity.details ?? active?.displayName;
  const visibleState = override?.state ?? active?.activity.state;
  const artwork = override?.artwork ?? active?.activity.assets;
  const largeKey =
    typeof artwork?.largeImage === "string" && artwork.largeImage.trim()
      ? artwork.largeImage.trim()
      : null;
  const smallKey =
    typeof artwork?.smallImage === "string" && artwork.smallImage.trim()
      ? artwork.smallImage.trim()
      : null;
  const smallLabel = typeof artwork?.smallText === "string" ? artwork.smallText : undefined;
  const showTimer = override?.showTimer ?? Boolean(active?.activity.timestamps?.start);
  const startMs =
    active?.sessionStartMs ??
    (active?.activity.timestamps?.start ? active.activity.timestamps.start * 1000 : null);
  const elapsed = showTimer && startMs ? now - startMs : null;
  const artworkPreview = getAuthorizedAssetPreview(largeKey);
  const smallPreview = getAuthorizedAssetPreview(smallKey);
  const status = previewStatus(connection);
  const emptyStatus =
    connection.mode === "live" && connection.state === "ready"
      ? { label: "Connected", tone: "green" as const }
      : status;
  const isDraft = Boolean(override);

  if (!active && !override) {
    return (
      <div
        className={`presence-card presence-empty ${compact ? "is-compact" : ""} ${className}`.trim()}
      >
        <div className="presence-empty-copy">
          <h3>No presence published</h3>
          <p>
            Detection continues locally. Your activity appears here when an app is selected and
            sharing is on.
          </p>
        </div>
        <Badge tone={emptyStatus.tone}>{emptyStatus.label}</Badge>
      </div>
    );
  }

  return (
    <article
      className={`presence-card ${compact ? "is-compact" : "is-standalone"} ${className}`.trim()}
      aria-label="Rich Presence preview"
    >
      {!compact ? (
        <header className="presence-header">
          <span className="presence-header-title">Rich Presence preview</span>
          <span className="presence-header-badges">
            {isDraft ? (
              <Badge tone="outline">Draft</Badge>
            ) : (
              <Badge tone={status.tone}>{status.label}</Badge>
            )}
          </span>
        </header>
      ) : null}

      <div className="presence-stage">
        <div className="presence-main">
          <div className="presence-art-wrap">
            {artworkPreview ? (
              <img
                src={artworkPreview}
                alt=""
                className="app-art presence-art"
                width={88}
                height={88}
              />
            ) : (
              <AppGlyph
                name={displayName}
                category={active?.category ?? override?.category ?? "other"}
                profileId={active?.profileId ?? override?.profileId}
                size={88}
              />
            )}
            {smallPreview ? (
              <img
                src={smallPreview}
                alt=""
                className="presence-small-art"
                title={smallLabel}
                width={26}
                height={26}
              />
            ) : null}
          </div>

          <div className="presence-copy">
            <div className="presence-title-row">
              <span
                className="presence-app-title"
                title={dynamicTitle ? "Dynamic activity title" : undefined}
              >
                {title}
              </span>
              {compact && (!isDraft || connection.mode === "mock") ? (
                <Badge tone={status.tone}>{status.label}</Badge>
              ) : null}
              {compact && isDraft ? <Badge tone="outline">Draft</Badge> : null}
              {!compact && active ? <Badge tone="neutral">{sourceLabel(active.source)}</Badge> : null}
            </div>
            <div className="presence-details">{visibleDetails || "No details configured"}</div>
            {visibleState ? <div className="presence-state">{visibleState}</div> : null}
          </div>
        </div>

        <div className="presence-timer-block">
          {elapsed !== null ? (
            <>
              <span className="presence-timer-value">{formatClock(elapsed)}</span>
              <span className="presence-timer-label">Session elapsed</span>
            </>
          ) : (
            <>
              <span className="presence-timer-value">—</span>
              <span className="presence-timer-label">
                {showTimer ? "Timer starts when running" : "Timer hidden"}
              </span>
            </>
          )}
        </div>
      </div>

      {!compact ? (
        <footer className="presence-footer">
          <span>
            {active
              ? active.source === "pinned"
                ? "Pinned by you"
                : active.source === "foreground"
                  ? "Selected automatically"
                  : active.source === "activeAgent"
                    ? "Active agent selection"
                    : "Automatic selection"
              : "Unsaved draft"}
          </span>
          {isDraft ? (
            <span className="presence-note">Not sent to Discord</span>
          ) : connection.publicationPending ? (
            <span className="presence-note">Update pending</span>
          ) : connection.mode === "mock" ? (
            <span className="presence-note">Not sent to Discord</span>
          ) : connection.dynamicName === "unsupported" ? (
            <span className="presence-note">Registered Discord application title</span>
          ) : dynamicTitle ? (
            <span className="presence-note">
              {connection.dynamicName === "acknowledged"
                ? "Dynamic title acknowledged"
                : "Dynamic title requested"}
            </span>
          ) : (
            <span className="presence-note">Registered Discord application title</span>
          )}
        </footer>
      ) : null}
    </article>
  );
}

function sourceLabel(source: PresenceSnapshot["source"]): string {
  switch (source) {
    case "pinned":
      return "Pinned";
    case "foreground":
      return "Auto-detect";
    case "activeAgent":
      return "Active agent";
    case "priority":
      return "Priority";
    case "paused":
      return "Paused";
  }
}
