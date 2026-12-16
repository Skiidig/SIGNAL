import { useState } from "react";
import type { ConnectionInfo, PresenceSnapshot, SelectionMode } from "../../lib/types";
import type { SettingsGroup, UiRule, UiRunningApp, UiSettings, UiTrace } from "../types";
import { formatSessionClock } from "../sessionClock";
import { AppIcon } from "../Icons";
import { DiscordPreviewCard } from "../DiscordPreviewCard";
import {
  Button,
  Disclosure,
  EmptyState,
  IconButton,
  Segmented,
  StatusPill,
} from "../Primitives";

type QuickMode = "auto" | "pinned" | "paused";

export function Overview({
  presence,
  connection,
  settings,
  rules,
  runningApps,
  trace,
  onSetMode,
  onPin,
  onResume,
  onEditApp,
  onConfigureRunning,
  onOpenApplications,
  onOpenSettings,
  onMuteObservedApp,
  onUnmuteObservedApp,
}: {
  presence: PresenceSnapshot | null;
  connection?: ConnectionInfo;
  settings: UiSettings;
  rules: UiRule[];
  runningApps: UiRunningApp[];
  trace: UiTrace;
  onSetMode: (mode: SelectionMode) => void;
  onPin: (profileId: string | null) => void;
  onResume: () => void;
  onEditApp: (profileId: string) => void;
  onConfigureRunning: (app: UiRunningApp) => void;
  onOpenApplications: () => void;
  onOpenSettings: (group?: SettingsGroup) => void;
  onMuteObservedApp: (key: string) => void;
  onUnmuteObservedApp: (key: string) => void;
}) {
  const quickMode: QuickMode =
    settings.selectionMode === "pinned"
      ? "pinned"
      : settings.selectionMode === "paused"
        ? "paused"
        : "auto";

  const availablePin = rules.find((rule) =>
    rule.enabled && (rule.running || runningApps.some((run) => run.key === rule.key)) &&
    (!settings.approvedAppAutomation || rule.approvedPackageRule),
  );
  const hasPinTarget = Boolean(settings.pinnedProfileId || availablePin);
  const isLiveMode = connection ? connection.mode === "live" : settings.discordMode === "live";
  const isLiveReady = connection ? connection.mode === "live" && connection.state === "ready" : false;
  const sessionBadgeLabel = !isLiveMode
    ? "Preview session"
    : isLiveReady
      ? "Live session"
      : connection?.state === "backoff"
        ? "Live · Waiting to retry"
        : connection?.state === "connecting" || connection?.state === "handshaking"
          ? "Live · Connecting"
          : connection?.state === "error"
            ? "Live · Needs attention"
            : "Live · Disconnected";
  const sessionBadgeTone = isLiveReady ? "accent" : isLiveMode ? "warn" : "muted";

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

  const sharedRunningCount = runningApps.filter((run) =>
    rules.some((r) => r.key === run.key && r.enabled),
  ).length;

  const [showHiddenApps, setShowHiddenApps] = useState(false);
  const mutedKeys = new Set(settings.mutedApps ?? []);
  const ruleForRunning = (app: UiRunningApp) =>
    rules.find((r) => r.key === app.key || r.id === app.profileId) ?? null;
  const hiddenRunning = sortedRunning.filter(
    (app) => !ruleForRunning(app) && mutedKeys.has(app.key),
  );
  const hiddenKeySet = new Set(hiddenRunning.map((app) => app.key));
  const displayedRunning = showHiddenApps
    ? sortedRunning
    : sortedRunning.filter((app) => !hiddenKeySet.has(app.key));

  const activeRule = trace.selectedRule;
  const activeElapsed = trace.selectedElapsedMs;

  return (
    <div className="overview-grid">
      {/* Column 1: Selected Activity Hero -> Discord Appearance -> Collapsed Selection Details */}
      <div className="overview-primary-col">
        <section className="activity-hero" aria-label="Selected activity">
          <div className="activity-hero-top">
            <div className="activity-hero-id">
              {activeRule ? (
                <AppIcon
                  profileId={activeRule.id}
                  appKey={activeRule.key}
                  name={activeRule.displayName}
                  category={activeRule.category}
                  size={44}
                />
              ) : (
                <AppIcon name="SIGNAL" category="other" size={44} />
              )}
              <div className="activity-hero-copy">
                <h2 className="activity-hero-name">
                  {activeRule
                    ? activeRule.displayName
                    : settings.selectionMode === "paused"
                      ? "Broadcasting paused"
                      : trace.previewBlockedReason ?? "No active selection"}
                </h2>
                <p className="activity-hero-reason">{trace.reason}</p>
              </div>
            </div>

            <div className="activity-hero-timer" aria-label="Session duration">
              <span
                className={`activity-hero-clock ${activeElapsed === null ? "is-muted" : ""}`.trim()}
              >
                {formatSessionClock(activeElapsed)}
              </span>
              <span className="activity-hero-clock-label">
                {activeElapsed !== null ? "Session elapsed" : "Inactive"}
              </span>
            </div>
          </div>

          <div className="activity-hero-controls">
            {settings.approvedAppAutomation ? (
              <StatusPill tone="neutral">
                {connection?.publicationPending ? "Approved-app preview · Applying" : "Automatic (approved apps)"}
              </StatusPill>
            ) : null}
            {settings.selectionMode === "activeAgent" || settings.selectionMode === "priority" ? (
              <div className="policy-chip-row">
                <StatusPill tone="accent" dot>
                  Policy: {settings.selectionMode === "activeAgent" ? "Active agent" : "Priority"}
                </StatusPill>
                <Button variant="ghost" size="sm" onClick={() => onOpenSettings("general")}>
                  Change policy
                </Button>
              </div>
            ) : (
              <Segmented<QuickMode>
                label="Selection mode"
                value={quickMode}
                options={[
                  { value: "auto", label: "Auto-detect" },
                  { value: "pinned", label: "Pinned" },
                  { value: "paused", label: "Paused" },
                ]}
                disabledValues={hasPinTarget ? [] : ["pinned"]}
                onChange={handleQuickMode}
              />
            )}

            <div style={{ display: "flex", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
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

        <DiscordPreviewCard
          presence={presence}
          connection={connection}
          elapsedMs={activeElapsed}
          mode={settings.selectionMode}
          neutralKey={settings.neutralArtwork.largeImage ?? "signal_neutral"}
          live={isLiveMode}
          blockedReason={trace.previewBlockedReason}
          onResume={onResume}
          onConfigure={onOpenApplications}
        />

        <Disclosure
          title="Selection details"
          badge={<StatusPill tone={sessionBadgeTone}>{sessionBadgeLabel}</StatusPill>}
        >
          <dl className="kv-list">
            <div className="kv-item">
              <dt>Policy</dt>
              <dd>
                {settings.selectionMode === "foreground"
                  ? "Auto-detect (foreground)"
                  : settings.selectionMode === "activeAgent"
                    ? "Active coding agent"
                    : settings.selectionMode === "priority"
                      ? "Priority"
                      : settings.selectionMode === "pinned"
                        ? "Pinned"
                        : "Paused"}
              </dd>
            </div>
            <div className="kv-item">
              <dt>Switch settle time</dt>
              <dd className="mono tabular">{settings.switchDebounceMs} ms</dd>
            </div>
            <div className="kv-item">
              <dt>Next fallback</dt>
              <dd>{trace.fallbackName ?? "None"}</dd>
            </div>
            <div className="kv-item">
              <dt>Idle pause</dt>
              <dd>{settings.smartAfkEnabled ? `After ${settings.smartAfkTimeoutMinutes} min` : "Off"}</dd>
            </div>
            <div className="kv-item">
              <dt>Transport boundary</dt>
              <dd>
                {isLiveMode
                  ? isLiveReady
                    ? "Live Discord · connected"
                    : connection?.state === "backoff"
                      ? "Live Discord · waiting to retry"
                      : connection?.state === "connecting" || connection?.state === "handshaking"
                        ? "Live Discord · connecting"
                        : connection?.state === "error"
                          ? "Live Discord · error"
                          : "Live Discord · disconnected"
                  : settings.livePublicationAvailable
                    ? "Live capable · inactive (mock default)"
                    : "Offline mock (live publication disabled)"}
              </dd>
            </div>
          </dl>
        </Disclosure>
      </div>

      {/* Column 2: Concise Running Now List */}
      <section className="panel" aria-labelledby="overview-running-heading">
        <div className="panel-head">
          <div>
            <h2 id="overview-running-heading" className="panel-title">
              Running now
            </h2>
            <p className="panel-desc">
              {!settings.showRunningApps
                ? "Running application list is turned off in Privacy settings."
                : runningApps.length === 0
                  ? "No user-facing application windows observed."
                  : `${runningApps.length} observed · ${sharedRunningCount} eligible for sharing`}
            </p>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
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
            body="Enable Running applications in Settings → Privacy to view active desktop windows here."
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
        ) : displayedRunning.length === 0 ? (
          <EmptyState
            icon="eyeOff"
            title="All observed applications are hidden"
            body="Hidden observed apps can be restored at any time with Show hidden."
          />
        ) : (
          <ul className="app-list" aria-label="Running applications">
            {displayedRunning.map((app) => {
              const rule = rules.find((r) => r.key === app.key || r.id === app.profileId) ?? null;
              const isMuted = !rule && mutedKeys.has(app.key);
              const isSelected = trace.selectedRunning?.key === app.key;
              const isPinned = rule !== null && settings.pinnedProfileId === rule.id;

              const statusPill = isSelected ? (
                <StatusPill tone="accent" dot>
                  {isLiveMode ? "Active · Live" : "Selected"}
                </StatusPill>
              ) : rule?.enabled ? (
                <StatusPill tone="accent">Sharing enabled</StatusPill>
              ) : rule ? (
                <StatusPill tone="muted">Sharing disabled</StatusPill>
              ) : (
                <StatusPill tone="neutral">Detected</StatusPill>
              );

              return (
                <li
                  key={app.key}
                  className={`app-row ${isSelected ? "is-selected" : ""}`.trim()}
                >
                  <button
                    type="button"
                    className="app-row-trigger"
                    onClick={() => (rule ? onEditApp(rule.id) : onConfigureRunning(app))}
                  >
                    <AppIcon
                      profileId={rule?.id}
                      appKey={rule?.key ?? app.key}
                      name={rule?.displayName ?? app.displayName}
                      category={rule?.category ?? app.category}
                      size={32}
                    />
                    <div className="app-row-copy">
                      <div className="app-row-title-line">
                        <span className="app-row-name">
                          {rule?.displayName ?? app.displayName}
                        </span>
                        {statusPill}
                      </div>
                      <span className="app-row-intent">
                        {app.foreground ? "In focus" : "Background"}
                      </span>
                    </div>
                  </button>

                  <div className="app-row-meta">
                    <span className="app-clock">
                      {app.elapsedMs !== null ? formatSessionClock(app.elapsedMs) : "—"}
                    </span>
                    {rule ? (
                      <IconButton
                        icon="pin"
                        label={`${isPinned ? "Unpin" : "Pin"} ${rule.displayName}`}
                        active={isPinned}
                        disabled={!isPinned &&
                          (!rule.enabled || (settings.approvedAppAutomation && !rule.approvedPackageRule))}
                        onClick={() => onPin(isPinned ? null : rule.id)}
                      />
                    ) : (
                      <>
                        <Button
                          variant="secondary"
                          size="sm"
                          onClick={() => onConfigureRunning(app)}
                        >
                          Configure
                        </Button>
                        {isMuted ? (
                          <Button
                            variant="ghost"
                            size="sm"
                            icon="eye"
                            ariaLabel={`Restore ${app.displayName}`}
                            onClick={() => onUnmuteObservedApp(app.key)}
                          >
                            Restore
                          </Button>
                        ) : (
                          <Button
                            variant="ghost"
                            size="sm"
                            icon="eyeOff"
                            ariaLabel={`Hide ${app.displayName}`}
                            onClick={() => onMuteObservedApp(app.key)}
                          >
                            Hide
                          </Button>
                        )}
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
