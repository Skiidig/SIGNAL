import { useState } from "react";
import type {
  ActivityRecapView,
  ConnectionInfo,
  PresenceSnapshot,
  SelectionMode,
} from "../../lib/types";
import type { SettingsGroup, UiRule, UiRunningApp, UiSettings, UiTrace } from "../types";
import { formatSessionClock, hasSessionStart } from "../sessionClock";
import { SessionClock } from "../sessionClockView";
import { AppIcon, Icon } from "../Icons";
import { DiscordPreviewCard, isActivityDelivered } from "../DiscordPreviewCard";
import { Button, EmptyState, IconButton, Segmented } from "../Primitives";
import { formatDuration } from "./Recap";
import { groupRecapAppsByLabel, resolveRecapIcon } from "../recapApps";
import { isSystemNoiseApp } from "./applications/systemApps";
import { findRuleForRunning } from "./applications/types";
import "../../styles/overview-wave3.css";

type QuickMode = "auto" | "pinned" | "paused";

function transportStatus(
  connection: ConnectionInfo | undefined,
  presence: PresenceSnapshot | null,
  mode: SelectionMode,
  isLiveMode: boolean,
): { label: string; dotClass: string; lineClass: string } {
  if (mode === "paused") {
    return { label: "Broadcasting paused", dotClass: "is-off", lineClass: "" };
  }
  if (!isLiveMode) {
    return { label: "Preview session", dotClass: "is-off", lineClass: "" };
  }
  if (!connection) {
    return { label: "Live · Disconnected", dotClass: "is-off", lineClass: "" };
  }
  switch (connection.state) {
    case "ready": {
      const delivered = isActivityDelivered(connection, presence, mode, false);
      return delivered
        ? { label: "Live · Delivered", dotClass: "is-live", lineClass: "is-live" }
        : { label: "Live · Update pending", dotClass: "is-live", lineClass: "" };
    }
    case "backoff":
      return { label: "Live · Waiting to retry", dotClass: "is-warn", lineClass: "is-warn" };
    case "connecting":
      return { label: "Live · Connecting", dotClass: "is-idle", lineClass: "" };
    case "error":
      return { label: "Live · Needs attention", dotClass: "is-danger", lineClass: "is-danger" };
    default:
      return { label: "Live · Disconnected", dotClass: "is-off", lineClass: "" };
  }
}

export function Overview({
  presence,
  connection,
  settings,
  rules,
  runningApps,
  trace,
  todayRecap = null,
  onSetMode,
  onPin,
  onResume,
  onEditApp,
  onConfigureRunning,
  onOpenApplications,
  onOpenSettings,
  onSetObservedAppMuted,
}: {
  presence: PresenceSnapshot | null;
  connection?: ConnectionInfo;
  settings: UiSettings;
  rules: UiRule[];
  runningApps: UiRunningApp[];
  trace: UiTrace;
  /** Real local recap for today, fetched by the shell; null renders the empty state. */
  todayRecap?: ActivityRecapView | null;
  onSetMode: (mode: SelectionMode) => void;
  onPin: (profileId: string | null) => void;
  onResume: () => void;
  onEditApp: (profileId: string) => void;
  onConfigureRunning: (app: UiRunningApp) => void;
  onOpenApplications: () => void;
  onOpenSettings: (group?: SettingsGroup) => void;
  onSetObservedAppMuted: (key: string, muted: boolean) => void;
}) {
  const quickMode: QuickMode =
    settings.selectionMode === "pinned"
      ? "pinned"
      : settings.selectionMode === "paused"
        ? "paused"
        : "auto";

  const availablePin = rules.find(
    (rule) =>
      rule.enabled &&
      (rule.running || runningApps.some((run) => run.key === rule.key)),
  );
  const hasPinTarget = Boolean(settings.pinnedProfileId || availablePin);
  const isLiveMode = connection ? connection.mode === "live" : settings.discordMode === "live";
  const status = transportStatus(connection, presence, settings.selectionMode, isLiveMode);
  const isAdvancedPolicy =
    settings.selectionMode === "activeAgent" || settings.selectionMode === "priority";
  const policyLabel = settings.selectionMode === "activeAgent" ? "Active agent" : "Priority";

  const handleQuickMode = (next: QuickMode) => {
    if (next === "paused") {
      onSetMode("paused");
    } else if (next === "pinned") {
      if (settings.pinnedProfileId) onSetMode("pinned");
      else if (availablePin) onPin(availablePin.id);
    } else {
      onSetMode("foreground");
    }
  };

  const sortedRunning = [...runningApps].sort((a, b) => {
    const aSelected = trace.selectedRunning?.key === a.key ? 1 : 0;
    const bSelected = trace.selectedRunning?.key === b.key ? 1 : 0;
    if (aSelected !== bSelected) return bSelected - aSelected;
    if (a.foreground !== b.foreground) return a.foreground ? -1 : 1;
    const aRule = rules.find((r) => r.key === a.key);
    const bRule = rules.find((r) => r.key === b.key);
    const aEnabled = aRule?.enabled ? 1 : 0;
    const bEnabled = bRule?.enabled ? 1 : 0;
    return bEnabled - aEnabled;
  });

  const [showHiddenApps, setShowHiddenApps] = useState(false);
  const mutedKeys = new Set(settings.mutedApps ?? []);
  const ruleForRunning = (app: UiRunningApp) => findRuleForRunning(rules, app);
  // Match the Applications Running tab: system noise (Discord itself, shell
  // helpers) stays out unless the user has a rule for it.
  const visibleRunning = sortedRunning.filter(
    (app) => ruleForRunning(app) !== null || !isSystemNoiseApp(app),
  );
  const hiddenRunning = visibleRunning.filter(
    (app) => !ruleForRunning(app) && mutedKeys.has(app.key),
  );
  const hiddenKeySet = new Set(hiddenRunning.map((app) => app.key));
  const displayedRunning = showHiddenApps
    ? visibleRunning
    : visibleRunning.filter((app) => !hiddenKeySet.has(app.key));

  const todayApps = groupRecapAppsByLabel(todayRecap?.appsToday ?? []);
  const todayTopApps = todayApps.slice(0, 3);
  const todayMaxSeconds = todayTopApps.reduce((max, app) => Math.max(max, app.seconds), 0);

  const activeRule = trace.selectedRule;
  const activeStartMs = trace.selectedSessionStartMs;
  const hasActiveSession = hasSessionStart(activeStartMs);
  const showReason =
    trace.reason.trim().length > 0 &&
    settings.selectionMode !== "paused" &&
    Boolean(activeRule || presence);
  const delivered = isActivityDelivered(connection, presence, settings.selectionMode, false);
  const isPendingDelivery =
    isLiveMode && Boolean(presence) && settings.selectionMode !== "paused" && !delivered;
  const pendingTitle = presence ? (presence.activity.name ?? presence.displayName) : null;
  const trimmedLastAckedName = connection?.lastAckedName?.trim();
  const lastAckedName = trimmedLastAckedName ? trimmedLastAckedName : null;
  const pendingDeliveryNote =
    isPendingDelivery &&
    lastAckedName &&
    pendingTitle &&
    lastAckedName !== pendingTitle
      ? `Discord still showing ${lastAckedName} · waiting for update`
      : null;

  return (
    <div className="overview-grid">
      {/* Column 1: One unified "Now showing on Discord" block */}
      <div className="overview-primary-col">
        <section className="now-block" aria-labelledby="overview-now-heading">
          <div className="now-head">
            <div className="now-head-copy">
              <h2 id="overview-now-heading" className="now-title">
                {isPendingDelivery ? "Updating Discord status" : "Now showing on Discord"}
              </h2>
              {showReason ? (
                <p className="now-sub">
                  <span>{trace.reason}</span>
                </p>
              ) : null}
              {pendingDeliveryNote ? (
                <p className="now-sub">
                  <span>{pendingDeliveryNote}</span>
                </p>
              ) : null}
            </div>
            <span className={`status-line now-status ${status.lineClass}`.trim()}>
              <span className={`status-dot ${status.dotClass}`} aria-hidden="true" />
              <span className="status-text">{status.label}</span>
            </span>
          </div>

          <div className="now-stage">
            <div className="now-preview">
              <DiscordPreviewCard
                presence={presence}
                appKey={activeRule?.key ?? trace.selectedRunning?.key ?? null}
                exeName={activeRule?.exeName ?? trace.selectedRunning?.exeName ?? null}
                connection={connection}
                startMs={activeStartMs}
                mode={settings.selectionMode}
                neutralKey={settings.neutralArtwork.largeImage ?? "signal_neutral"}
                live={isLiveMode}
                blockedReason={trace.previewBlockedReason}
                showHeader={false}
                showTimer={false}
                onResume={onResume}
                onConfigure={onOpenApplications}
              />
            </div>

            <div className="now-timer-block" aria-label="Session duration">
              <div className="discord-timer now-timer">
                <Icon name="clock" size={12} />
                <SessionClock
                  startMs={activeStartMs}
                  className="activity-hero-clock"
                  inactiveClassName="is-muted"
                />
              </div>
              <span className="activity-hero-clock-label now-timer-label">
                {hasActiveSession ? "Session elapsed" : "Inactive"}
              </span>
            </div>
          </div>

          <div className="now-controls">
            <div className="now-controls-left">
              {isAdvancedPolicy ? (
                <div className="policy-chip-row now-policy">
                  <span className="status-line">
                    <span className="status-dot is-active" aria-hidden="true" />
                    <span className="status-text">Policy: {policyLabel}</span>
                  </span>
                  <Button variant="ghost" size="sm" onClick={() => onOpenSettings("general")}>
                    Change policy
                  </Button>
                </div>
              ) : (
                <Segmented<QuickMode>
                  label="Selection mode"
                  value={quickMode}
                  options={[
                    { value: "auto", label: "Auto" },
                    { value: "pinned", label: "Pin" },
                    { value: "paused", label: "Pause" },
                  ]}
                  disabledValues={hasPinTarget ? [] : ["pinned"]}
                  onChange={handleQuickMode}
                />
              )}
            </div>

            <div className="now-controls-right">
              {settings.selectionMode === "pinned" && settings.pinnedProfileId ? (
                <Button variant="ghost" size="sm" onClick={() => onPin(null)}>
                  Unpin
                </Button>
              ) : null}
              {activeRule ? (
                <Button
                  variant="secondary"
                  size="sm"
                  icon="edit"
                  onClick={() => onEditApp(activeRule.id)}
                >
                  Edit appearance
                </Button>
              ) : null}
            </div>
          </div>
        </section>

        <section className="panel today-panel" aria-labelledby="overview-today-heading">
          <div className="panel-head">
            <div>
              <h2 id="overview-today-heading" className="panel-title">
                Today's activity
              </h2>
              <p className="panel-desc">Local tracking only — nothing here is sent to Discord.</p>
            </div>
          </div>

          {todayTopApps.length > 0 ? (
            <>
              <div className="today-total">
                <span className="today-total-value tabular">
                  {formatDuration(todayRecap?.todaySeconds ?? 0)}
                </span>
                <span className="today-total-label">
                  tracked today · {todayApps.length}{" "}
                  {todayApps.length === 1 ? "app" : "apps"}
                </span>
              </div>
              <ul className="today-apps" aria-label="Today's top applications">
                {todayTopApps.map((app) => {
                  const icon = resolveRecapIcon(app.appId, app.label, rules, runningApps);
                  return (
                    <li key={app.appId} className="today-app-row">
                      <AppIcon
                        profileId={icon.profileId}
                        appKey={icon.appKey}
                        exeName={icon.exeName}
                        name={app.label}
                        category={icon.category}
                        size={24}
                      />
                      <span className="today-app-name">{app.label}</span>
                      <span className="today-bar" aria-hidden="true">
                        <span
                          className="today-bar-fill"
                          style={{
                            width: `${todayMaxSeconds > 0 ? (app.seconds / todayMaxSeconds) * 100 : 0}%`,
                          }}
                        />
                      </span>
                      <span className="today-app-value tabular">{formatDuration(app.seconds)}</span>
                    </li>
                  );
                })}
              </ul>
            </>
          ) : (
            <p className="field-hint">
              No tracked activity yet today. Time appears here while SIGNAL is actively tracking
              a selected application.
            </p>
          )}
        </section>
      </div>

      {/* Column 2: Open apps */}
      <section className="panel open-apps-panel" aria-labelledby="overview-open-apps-heading">
        <div className="panel-head">
          <div>
            <h2 id="overview-open-apps-heading" className="panel-title">
              Open apps
            </h2>
            <p className="panel-desc">
              {!settings.showRunningApps
                ? "The running app list is off in Privacy settings."
                : runningApps.length === 0
                  ? "Apps with an open desktop window show up here."
                  : "Apps with an open desktop window."}
            </p>
          </div>
          <div className="open-apps-actions">
            {hiddenRunning.length > 0 ? (
              <Button
                variant="ghost"
                size="sm"
                icon={showHiddenApps ? "eyeOff" : "eye"}
                ariaPressed={showHiddenApps}
                ariaLabel={`${showHiddenApps ? "Hide hidden" : "Show hidden"} (${hiddenRunning.length})`}
                onClick={() => setShowHiddenApps((current) => !current)}
              >
                {showHiddenApps
                  ? `Hide hidden (${hiddenRunning.length})`
                  : `Show hidden (${hiddenRunning.length})`}
              </Button>
            ) : null}
            <Button variant="ghost" size="sm" onClick={onOpenApplications}>
              Manage all
            </Button>
          </div>
        </div>

        {!settings.showRunningApps ? (
          <EmptyState
            icon="shield"
            title="Running list hidden"
            body="Turn on Show running applications in Settings → Privacy to see open apps here."
            action={
              <Button variant="secondary" size="sm" onClick={() => onOpenSettings("privacy")}>
                Open Privacy settings
              </Button>
            }
          />
        ) : sortedRunning.length === 0 ? (
          <EmptyState
            icon="apps"
            title="No applications running"
            body="Open an application with a desktop window. SIGNAL reads window ownership only and never collects window titles."
            action={
              <Button variant="secondary" size="sm" icon="apps" onClick={onOpenApplications}>
                Browse installed apps
              </Button>
            }
          />
        ) : visibleRunning.length === 0 ? (
          <EmptyState
            icon="apps"
            title="No apps to show"
            body="System apps are hidden here. Search in Applications to find an app by name."
          />
        ) : displayedRunning.length === 0 ? (
          <EmptyState
            icon="eyeOff"
            title="All open apps are hidden"
            body="Use Show hidden to bring hidden apps back into this list."
          />
        ) : (
          <ul className="app-list open-apps-list" aria-label="Open apps">
            {displayedRunning.map((app) => {
              const rule = ruleForRunning(app);
              const isMuted = !rule && mutedKeys.has(app.key);
              const isSelected = trace.selectedRunning?.key === app.key;
              const isPinned = rule !== null && settings.pinnedProfileId === rule.id;
              const displayName = rule?.displayName ?? app.displayName;
              const rowStatus = isSelected
                ? { text: "Selected", dot: "is-active" }
                : rule && !rule.enabled
                  ? { text: "Not shown", dot: "is-off" }
                  : isPinned
                    ? { text: "Pinned", dot: "is-active" }
                    : null;

              return (
                <li
                  key={app.key}
                  className={`app-row open-app-row ${isSelected ? "is-selected" : ""}`.trim()}
                >
                  <button
                    type="button"
                    className="app-row-trigger"
                    onClick={() => (rule ? onEditApp(rule.id) : onConfigureRunning(app))}
                  >
                    <AppIcon
                      profileId={rule?.id}
                      appKey={rule?.key ?? app.key}
                      exeName={app.exeName}
                      name={displayName}
                      category={rule?.category ?? app.category}
                      size={32}
                    />
                    <div className="app-row-copy">
                      <div className="app-row-title-line">
                        <span className="app-row-name">{displayName}</span>
                        {rowStatus ? (
                          <span className="status-line app-row-status">
                            <span className={`status-dot ${rowStatus.dot}`} aria-hidden="true" />
                            <span className="status-text">{rowStatus.text}</span>
                          </span>
                        ) : null}
                      </div>
                      <span className="app-row-intent">
                        {app.foreground ? "In focus" : "Background"}
                      </span>
                    </div>
                  </button>

                  <div className="app-row-meta">
                    <SessionClock
                      startMs={app.sessionStartMs}
                      className="app-clock"
                      format={(elapsed) =>
                        elapsed !== null ? formatSessionClock(elapsed) : "—"
                      }
                    />
                    {rule ? (
                      <IconButton
                        icon="pin"
                        label={`${isPinned ? "Unpin" : "Pin"} ${rule.displayName}`}
                        active={isPinned}
                        disabled={!isPinned && !rule.enabled}
                        onClick={() => onPin(isPinned ? null : rule.id)}
                      />
                    ) : (
                      <>
                        <Button
                          variant="secondary"
                          size="sm"
                          onClick={() => onConfigureRunning(app)}
                        >
                          Customize
                        </Button>
                        <IconButton
                          icon={isMuted ? "eye" : "eyeOff"}
                          label={`${isMuted ? "Restore" : "Hide"} ${displayName}`}
                          onClick={() => onSetObservedAppMuted(app.key, !isMuted)}
                        />
                      </>
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </div>
  );
}
