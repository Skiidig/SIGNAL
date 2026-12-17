// Diagnostics: every value comes from the native dashboard snapshot or the
// bounded redacted log command. No fixture health, no fake acknowledgements.

import { useMemo, useState } from "react";
import type {
  ConnectionInfo,
  DashboardState,
  LogEntry,
  LogLevel,
} from "../../lib/types";
import type { UiRule, UiRunningApp, UiSettings } from "../types";
import { formatRelative, formatTime } from "../../lib/format";
import { Button, Disclosure, EmptyState, StatusPill } from "../Primitives";
import { Icon } from "../Icons";

type LevelFilter = "all" | LogLevel;

function automaticIntentLabel(intent: UiSettings["automaticConnectionIntent"]): string {
  switch (intent) {
    case "unavailable":
      return "Unavailable in this build";
    case "withheld":
      return "Withheld";
    case "waitingForObservation":
      return "Waiting for first observation";
    case "eligible":
      return "Ready — automatic connection may arm";
    default:
      return "Off";
  }
}

function connectionLabel(connection: ConnectionInfo): string {
  if (connection.mode === "mock") {
    switch (connection.state) {
      case "mockReady":
      case "ready":
        return "Preview ready";
      case "connecting":
      case "handshaking":
        return "Starting preview";
      case "backoff":
        return "Waiting to retry";
      case "error":
        return "Error";
      default:
        return "Disconnected";
    }
  }
  switch (connection.state) {
    case "ready":
      return "Connected";
    case "connecting":
      return "Connecting";
    case "handshaking":
      return "Handshaking";
    case "backoff":
      return "Waiting to retry";
    case "error":
      return "Error";
    default:
      return "Disconnected";
  }
}

export function Diagnostics({
  state,
  settings,
  rules,
  runningApps,
  logs,
  logsError,
  amwinDetected,
  onOpenAdvancedSettings,
  onNotify,
  onRefreshLogs,
  onOpenLogFolder,
  onReconnect,
}: {
  state: DashboardState;
  settings: UiSettings;
  rules: UiRule[];
  runningApps: UiRunningApp[];
  logs: LogEntry[];
  logsError: string | null;
  amwinDetected: boolean;
  onOpenAdvancedSettings: () => void;
  onNotify: (tone: "default" | "accent" | "warn" | "danger", message: string) => void;
  onRefreshLogs: () => void;
  onOpenLogFolder: () => void;
  onReconnect: () => void;
}) {
  const [levelFilter, setLevelFilter] = useState<LevelFilter>("all");
  const [logQuery, setLogQuery] = useState("");

  const filteredLogs = useMemo(() => {
    const query = logQuery.trim().toLowerCase();
    return logs.filter((entry) => {
      if (levelFilter !== "all" && entry.level !== levelFilter) return false;
      if (!query) return true;
      return (
        entry.message.toLowerCase().includes(query) ||
        entry.scope.toLowerCase().includes(query)
      );
    });
  }, [levelFilter, logQuery, logs]);

  const enabledCount = rules.filter((rule) => rule.enabled).length;
  const runningConfigured = runningApps.filter((app) => app.configured && app.enabled).length;

  const copySummary = async () => {
    const text = [
      `SIGNAL ${state.environment.version}`,
      `scope: ${state.environment.publicationScope}`,
      `transport: ${state.connection.mode} / ${settings.discordAppId ? "public id configured" : "no public id"} / ${connectionLabel(state.connection)}`,
      `live publication available: ${state.environment.livePublicationAvailable}`,
      `running observed: ${runningApps.length}`,
      `configured enabled: ${enabledCount}/${rules.length}`,
      `configured + running: ${runningConfigured}`,
      `selection policy: ${settings.selectionMode}`,
      `idle: ${state.selection.idle}`,
      `AMWin-RP detected: ${amwinDetected}`,
      `last detection: ${state.timestamps.lastDetectionAt ?? "never"}`,
      `last update: ${state.timestamps.lastUpdateAt ?? "never"}`,
      `tray available: ${settings.trayAvailable}`,
      `startup changes allowed: ${settings.startupChangeAllowed}`,
      `log entries retained: ${logs.length}`,
    ].join("\n");
    try {
      await navigator.clipboard.writeText(text);
      onNotify("accent", "Redacted diagnostics summary copied");
    } catch {
      onNotify("warn", "Clipboard unavailable; copy the visible log text instead.");
    }
  };

  const live = state.connection.mode === "live";
  const liveCapable = state.environment.livePublicationAvailable;

  return (
    <div className="diag-layout">
      <div className="sim-notice" role="note">
        <Icon name="info" size={14} />
        <span>
          {live
            ? "Live publication is armed for this session. Discord Desktop is a local process; the transport panel below reflects IPC state. No window titles, URLs, or command lines are read."
            : liveCapable
              ? "Live-capable build — live publication is inactive until explicitly armed for this session. The safe mock path is active now. No window titles, URLs, or command lines are read."
              : "Preview / mock build — live Discord publication is compiled out. Detected Discord is a running process, not an IPC acknowledgement. No window titles, URLs, or command lines are read."}
        </span>
      </div>

      <section className="health-strip" aria-label="Runtime health summary">
        <div className="health-item">
          <span className="health-label">Publication transport</span>
          <span className="health-value">
            {live ? (
              <StatusPill tone={state.connection.state === "ready" ? "accent" : "warn"}>
                Live · {connectionLabel(state.connection)}
              </StatusPill>
            ) : liveCapable ? (
              <StatusPill tone="warn">Live capable · inactive</StatusPill>
            ) : (
              <StatusPill tone="warn">Preview only · Mock</StatusPill>
            )}
          </span>
        </div>
        <div className="health-item">
          <span className="health-label">Local discovery</span>
          <span className="health-value">
            <StatusPill tone={state.timestamps.lastDetectionAt ? "accent" : "muted"} dot>
              {state.timestamps.lastDetectionAt ? `Active (${runningApps.length} observed)` : "Waiting"}
            </StatusPill>
          </span>
        </div>
        <div className="health-item">
          <span className="health-label">Discord Desktop</span>
          <span className="health-value">
            {state.environment.discordDetected
              ? live
                ? "Detected"
                : "Detected (pipe unopened)"
              : "Not detected"}
          </span>
        </div>
        <div className="health-item">
          <span className="health-label">Isolation boundary</span>
          <span className="health-value">SIGNAL {state.environment.version}</span>
        </div>
        <div className="health-actions">
          <Button variant="ghost" size="sm" icon="copy" onClick={() => void copySummary()}>
            Copy summary
          </Button>
          <Button variant="secondary" size="sm" icon="refresh" onClick={onReconnect}>
            {live ? "Reconnect Discord" : "Reconnect mock"}
          </Button>
        </div>
      </section>

      <div className="diag-body-grid">
        <div className="diag-disclosures">
          <Disclosure
            title="Publication transport"
            badge={
              <StatusPill tone={live ? "accent" : "warn"}>
                {live ? "Live Discord" : liveCapable ? "Live capable · inactive" : "Offline mock"}
              </StatusPill>
            }
            defaultOpen
          >
            <dl className="kv-list">
              <div className="kv-item">
                <dt>Build capability</dt>
                <dd>{state.environment.publicationScope}</dd>
              </div>
              <div className="kv-item">
                <dt>Active transport</dt>
                <dd>{state.connection.mode === "mock" ? "Mock / preview" : "Live Discord"}</dd>
              </div>
              <div className="kv-item">
                <dt>Connection state</dt>
                <dd>{connectionLabel(state.connection)}</dd>
              </div>
              <div className="kv-item">
                <dt>Public App ID</dt>
                <dd>{state.connection.appIdConfigured ? "Configured (public)" : "Not configured"}</dd>
              </div>
              <div className="kv-item">
                <dt>Dynamic title</dt>
                <dd>{state.connection.dynamicName}</dd>
              </div>
              <div className="kv-item">
                <dt>Publication pending</dt>
                <dd>{state.connection.publicationPending ? "Yes" : "No"}</dd>
              </div>
              <div className="kv-item">
                <dt>Clear pending</dt>
                <dd>
                  {state.connection.clearUnconfirmed
                    ? "Unconfirmed — retry needed"
                    : state.connection.clearPending
                      ? "Yes"
                      : "No"}
                </dd>
              </div>
              <div className="kv-item">
                <dt>Durable consent</dt>
                <dd>{settings.liveConsentGranted ? "Granted" : "Not granted"}</dd>
              </div>
              <div className="kv-item">
                <dt>Automatic connection</dt>
                <dd>{automaticIntentLabel(settings.automaticConnectionIntent)}</dd>
              </div>
              <div className="kv-item">
                <dt>Publisher lease</dt>
                <dd>
                  {settings.competingPublisherDetected
                    ? "Competing publisher detected"
                    : settings.publisherLeaseHeld
                      ? "Held by this instance"
                      : "Not held"}
                </dd>
              </div>
              <div className="kv-item">
                <dt>Owns runtime</dt>
                <dd>{settings.ownsRuntime ? "Yes" : "No"}</dd>
              </div>
              {state.connection.state === "backoff" || state.connection.reconnectAttempt > 0 ? (
                <div className="kv-item">
                  <dt>Reconnect backoff</dt>
                  <dd className="mono tabular">
                    Attempt {state.connection.reconnectAttempt}
                    {state.connection.nextAttemptAt ? ` · next ${formatTime(state.connection.nextAttemptAt)}` : ""}
                  </dd>
                </div>
              ) : null}
            </dl>
          </Disclosure>

          <Disclosure
            title="Discovery"
            badge={<StatusPill tone="accent">{runningApps.length} observed</StatusPill>}
          >
            <dl className="kv-list">
              <div className="kv-item">
                <dt>Running window owners</dt>
                <dd className="mono tabular">{runningApps.length}</dd>
              </div>
              <div className="kv-item">
                <dt>Configured &amp; enabled</dt>
                <dd className="mono tabular">
                  {enabledCount} / {rules.length}
                </dd>
              </div>
              <div className="kv-item">
                <dt>Scan bounds</dt>
                <dd className="mono tabular">
                  {settings.maxRunningApps} running · {settings.maxCatalogEntries} catalog
                </dd>
              </div>
              <div className="kv-item">
                <dt>Last detection</dt>
                <dd>{formatRelative(state.timestamps.lastDetectionAt)}</dd>
              </div>
              <div className="kv-item">
                <dt>Data minimization</dt>
                <dd>No titles, URLs, or command lines; paths stay local</dd>
              </div>
            </dl>
          </Disclosure>

          <Disclosure
            title="Application adapters"
            badge={<StatusPill tone="neutral">{rules.length} profiles</StatusPill>}
          >
            {rules.length === 0 ? (
              <EmptyState
                icon="apps"
                title="No configured adapters"
                body="Add an application to see its adapter and capability state here."
              />
            ) : (
              <div className="adapter-list">
                {rules.map((rule) => (
                  <div className="adapter-row" key={rule.id}>
                    <span className="adapter-name">{rule.displayName}</span>
                    <span className="adapter-meta">
                      {rule.capability} · {rule.source} · {rule.enabled ? "enabled" : "disabled"} ·{" "}
                      {rule.running ||
                      runningApps.some((app) => app.key === rule.key || app.profileId === rule.id)
                        ? "running"
                        : "idle"}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </Disclosure>

          <Disclosure title="Runtime health" badge={<StatusPill tone="neutral">{state.environment.version}</StatusPill>}>
            <dl className="kv-list">
              <div className="kv-item">
                <dt>Version</dt>
                <dd className="mono">{state.environment.version}</dd>
              </div>
              <div className="kv-item">
                <dt>Data directory</dt>
                <dd className="mono">{state.environment.dataDirectoryDisplay}</dd>
              </div>
              <div className="kv-item">
                <dt>Tray</dt>
                <dd>
                  {settings.trayAvailable
                    ? "Available"
                    : "Not registered — dashboard stays visible; closing quits"}
                </dd>
              </div>
              <div className="kv-item">
                <dt>Startup registration</dt>
                <dd>
                  {settings.startupChangeAllowed
                    ? settings.startupRegistered ? "Registered" : "Not registered"
                    : "Unavailable in preview"}
                </dd>
              </div>
              <div className="kv-item">
                <dt>Last update</dt>
                <dd>{formatRelative(state.timestamps.lastUpdateAt)}</dd>
              </div>
              <div className="kv-item">
                <dt>Selected activity</dt>
                <dd className="mono">{state.selection.currentProfileId ?? "None"}</dd>
              </div>
            </dl>
          </Disclosure>

          <Disclosure
            title="Compatibility — AMWin-RP"
            badge={
              <StatusPill tone={amwinDetected ? "accent" : "muted"}>
                {amwinDetected ? "Detected" : "Not detected"}
              </StatusPill>
            }
          >
            <dl className="kv-list">
              <div className="kv-item">
                <dt>Detection</dt>
                <dd>Process name only; SIGNAL never reads its configuration.</dd>
              </div>
              <div className="kv-item">
                <dt>Auto-pause</dt>
                <dd>{settings.autoPauseWithAmwin ? "Enabled" : "Off"}</dd>
              </div>
              <div className="kv-item">
                <dt>Discord arbitration</dt>
                <dd>Undocumented; SIGNAL owns only its own activity.</dd>
              </div>
            </dl>
            <Button variant="ghost" size="sm" onClick={onOpenAdvancedSettings}>
              Open Advanced settings
            </Button>
          </Disclosure>
        </div>

        <section className="log-panel" aria-label="Redacted local logs">
          <div className="panel-head">
            <div>
              <h2 className="panel-title">Redacted local logs</h2>
              <p className="panel-desc">Paths and token-shaped strings are redacted before display.</p>
            </div>
            <div style={{ display: "flex", gap: "8px", flexWrap: "wrap", justifyContent: "flex-end" }}>
              <Button variant="ghost" size="sm" icon="refresh" onClick={onRefreshLogs}>
                Refresh
              </Button>
              <Button variant="ghost" size="sm" icon="external" onClick={onOpenLogFolder}>
                Open log folder
              </Button>
            </div>
          </div>

          <div className="log-toolbar">
            <select
              className="select"
              aria-label="Filter by log level"
              value={levelFilter}
              onChange={(event) => setLevelFilter(event.target.value as LevelFilter)}
            >
              <option value="all">All levels</option>
              <option value="error">Error</option>
              <option value="warn">Warn</option>
              <option value="info">Info</option>
              <option value="debug">Debug</option>
            </select>
            <input
              type="search"
              className="input"
              aria-label="Filter logs"
              placeholder="Filter logs"
              value={logQuery}
              onChange={(event) => setLogQuery(event.target.value)}
            />
          </div>

          {logsError ? (
            <div className="inline-alert is-danger" role="alert">
              <span>{logsError}</span>
            </div>
          ) : null}

          {filteredLogs.length === 0 ? (
            <EmptyState
              icon="terminal"
              title="No log entries"
              body="Nothing has been recorded at this level yet."
            />
          ) : (
            <div role="log" aria-label="Redacted application logs">
              <ul className="log-box">
                {filteredLogs
                  .slice()
                  .reverse()
                  .map((entry, index) => (
                    <li key={`${entry.atMs}-${index}`} className={`log-line is-${entry.level}`}>
                      <span className="log-time">{formatTime(entry.atMs)}</span>
                      <span className="log-level">{entry.level}</span>
                      <span className="log-scope">{entry.scope}</span>
                      <span className="log-message">{entry.message}</span>
                    </li>
                  ))}
              </ul>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
