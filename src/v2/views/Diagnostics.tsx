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
import { Button, Disclosure, EmptyState, NumberField } from "../Primitives";

type LevelFilter = "all" | LogLevel;

function automaticIntentLabel(intent: UiSettings["automaticConnectionIntent"]): string {
  switch (intent) {
    case "unavailable":
      return "Unavailable in this build";
    case "withheld":
      return "Paused for now";
    case "waitingForObservation":
      return "Waiting for the first app check";
    case "eligible":
      return "Ready on a later launch";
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
  onNotify,
  onRefreshLogs,
  onOpenTarget,
  onReconnect,
  onUpdateSettings,
}: {
  state: DashboardState;
  settings: UiSettings;
  rules: UiRule[];
  runningApps: UiRunningApp[];
  logs: LogEntry[];
  logsError: string | null;
  onNotify: (tone: "default" | "accent" | "warn" | "danger", message: string) => void;
  onRefreshLogs: () => void;
  onOpenTarget: (target: "portal" | "bridge" | "logs") => void;
  onReconnect: () => void;
  onUpdateSettings: (mutate: (draft: UiSettings) => void, toast?: string) => void;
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
  const live = state.connection.mode === "live";
  const liveCapable = state.environment.livePublicationAvailable;

  const discordStatus = live
    ? state.connection.state === "ready"
      ? {
          label: "Live · Connected",
          dot: "is-live",
          line: "is-live",
          detail: "Live Discord is on for this session and connected.",
        }
      : state.connection.state === "connecting"
        ? {
            label: "Live · Connecting",
            dot: "is-active",
            line: "",
            detail: "Opening a local Discord connection for this session.",
          }
        : state.connection.state === "backoff"
          ? {
              label: "Live · Waiting to retry",
              dot: "is-warn",
              line: "is-warn",
              detail: `Attempt ${state.connection.reconnectAttempt || 1}${
                state.connection.nextAttemptAt
                  ? ` · next ${formatTime(state.connection.nextAttemptAt)}`
                  : ""
              }`,
            }
          : state.connection.state === "error"
            ? {
                label: "Live · Needs attention",
                dot: "is-danger",
                line: "is-danger",
                detail: state.connection.lastError?.trim() || "Live Discord reported an error.",
              }
            : {
                label: "Live · Disconnected",
                dot: "is-idle",
                line: "",
                detail: "Live Discord is on for this session but not connected.",
              }
    : liveCapable
      ? {
          label: "Live · Off",
          dot: "is-off",
          line: "",
          detail: state.environment.discordDetected
            ? "Live Discord stays off until you turn it on. Discord Desktop detected."
            : "Live Discord stays off until you turn it on for a session.",
        }
      : {
          label: "Preview only",
          dot: "is-off",
          line: "",
          detail: "Live Discord is not available in this build.",
        };

  const summaryNote = live
    ? "Live Discord is on for this session. No window titles, URLs, or command lines are read."
    : liveCapable
      ? "Live Discord stays off until you turn it on for a session. No window titles, URLs, or command lines are read."
      : "This build previews locally and cannot send to Discord. No window titles, URLs, or command lines are read.";

  const copyReport = async () => {
    const text = [
      `SIGNAL ${state.environment.version}`,
      `Discord: ${discordStatus.label} — ${discordStatus.detail}`,
      `Connection: ${state.connection.mode} / ${connectionLabel(state.connection)}`,
      `Public App ID: ${state.config.discord.appId ? "custom configured" : "built-in SIGNAL"}`,
      `Live Discord available: ${liveCapable}`,
      `Active apps: ${runningApps.length} open, ${runningConfigured} shown on Discord, ${enabledCount}/${rules.length} apps enabled`,
      `Selection mode: ${settings.selectionMode}`,
      `Idle: ${state.selection.idle}`,
      `Last detection: ${state.timestamps.lastDetectionAt ?? "never"}`,
      `Last update: ${state.timestamps.lastUpdateAt ?? "never"}`,
      `Tray available: ${settings.trayAvailable}`,
      `Startup changes allowed: ${settings.startupChangeAllowed}`,
      `Log entries retained: ${logs.length}`,
    ].join("\n");
    try {
      await navigator.clipboard.writeText(text);
      onNotify("accent", "Redacted diagnostics report copied");
    } catch {
      onNotify("warn", "Clipboard unavailable; copy the visible log text instead.");
    }
  };

  const copyFilteredLogs = async () => {
    if (filteredLogs.length === 0) {
      onNotify("warn", "No filtered logs to copy");
      return;
    }
    const text = filteredLogs
      .slice()
      .reverse()
      .map(
        (entry) =>
          `${formatTime(entry.atMs)} ${entry.level.toUpperCase()} ${entry.scope}: ${entry.message}`,
      )
      .join("\n");
    try {
      await navigator.clipboard.writeText(text);
      onNotify(
        "accent",
        `Copied ${filteredLogs.length} filtered log ${filteredLogs.length === 1 ? "entry" : "entries"}`,
      );
    } catch {
      onNotify("warn", "Clipboard unavailable; copy the visible log text instead.");
    }
  };

  return (
    <div className="diag-layout">
      <section className="panel diag-summary" aria-label="Runtime summary">
        <div className="diag-summary-top">
          <div className="diag-summary-grid">
            <div className="diag-metric">
              <span className="diag-metric-label">Discord status</span>
              <span className={`status-line ${discordStatus.line}`.trim()}>
                <span className={`status-dot ${discordStatus.dot}`} aria-hidden="true" />
                <span className="status-text">{discordStatus.label}</span>
              </span>
              <span className="diag-metric-meta">{discordStatus.detail}</span>
            </div>
            <div className="diag-metric">
              <span className="diag-metric-label">Active apps</span>
              <span className="diag-metric-value tabular">
                {runningApps.length} open
              </span>
              <span className="diag-metric-meta">
                {runningConfigured} shown on Discord · {enabledCount} of {rules.length} apps
                turned on
              </span>
            </div>
            <div className="diag-metric">
              <span className="diag-metric-label">Version</span>
              <span className="diag-metric-value mono tabular">v{state.environment.version}</span>
              <span className="diag-metric-meta">
                Last update {formatRelative(state.timestamps.lastUpdateAt)}
              </span>
            </div>
          </div>
          <div className="diag-summary-actions">
            <Button variant="ghost" size="sm" icon="copy" onClick={() => void copyReport()}>
              Copy report
            </Button>
            <Button variant="secondary" size="sm" icon="refresh" onClick={onReconnect}>
              Reconnect
            </Button>
          </div>
        </div>
        <p className="diag-summary-note">{summaryNote}</p>
      </section>

      <div className="diag-technical">
        <Disclosure title="Technical details">
          <div className="diag-detail-section">
            <h3 className="diag-detail-heading">Connection &amp; permissions</h3>
            <dl className="kv-list">
              <div className="kv-item">
                <dt>Build mode</dt>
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
                <dt>Discord Desktop</dt>
                <dd>
                  {state.environment.discordDetected
                    ? live
                      ? "Detected"
                      : "Detected (pipe unopened)"
                    : "Not detected"}
                </dd>
              </div>
              <div className="kv-item">
                <dt>Public App ID</dt>
                <dd>
                  {state.config.discord.appId
                    ? "Custom (public)"
                    : "Built-in SIGNAL (public)"}
                </dd>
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
                <dt>Auto-connect permission</dt>
                <dd>{settings.liveConsentGranted ? "Granted" : "Not granted"}</dd>
              </div>
              <div className="kv-item">
                <dt>Automatic connection</dt>
                <dd>{automaticIntentLabel(settings.automaticConnectionIntent)}</dd>
              </div>
              <div className="kv-item">
                <dt>Active connection owner</dt>
                <dd>
                  {settings.competingPublisherDetected
                    ? "Another copy"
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
                    {state.connection.nextAttemptAt
                      ? ` · next ${formatTime(state.connection.nextAttemptAt)}`
                      : ""}
                  </dd>
                </div>
              ) : null}
            </dl>
          </div>

          <div className="diag-detail-section">
            <h3 className="diag-detail-heading">Discovery</h3>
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
          </div>

          <div className="diag-detail-section">
            <h3 className="diag-detail-heading">App sources</h3>
            {rules.length === 0 ? (
              <EmptyState
                icon="apps"
                title="No apps set up yet"
                body="Add an app in Applications to see its connection details here."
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
          </div>

          <div className="diag-detail-section">
            <h3 className="diag-detail-heading">Runtime</h3>
            <dl className="kv-list">
              <div className="kv-item">
                <dt>Version</dt>
                <dd className="mono">{state.environment.version}</dd>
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
                    ? settings.startupRegistered
                      ? "Registered"
                      : "Not registered"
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
              <div className="kv-item kv-item-wide">
                <dt>Data directory</dt>
                <dd className="mono">{state.environment.dataDirectoryDisplay}</dd>
              </div>
            </dl>
            <div className="diag-retain-field">
              <NumberField
                id="diag-retain-entries"
                label="Retained log entries"
                value={settings.retainEntries}
                min={50}
                max={1000}
                step={50}
                hint="Older entries are dropped past this limit."
                onChange={(value) =>
                  onUpdateSettings((draft) => {
                    draft.retainEntries = value;
                  })
                }
              />
            </div>
          </div>
        </Disclosure>
      </div>

      <section className="log-panel diag-log-panel" aria-label="Redacted local logs">
        <div className="panel-head">
          <div>
            <h2 className="panel-title">Redacted local logs</h2>
            <p className="panel-desc">Paths and token-shaped strings are redacted before display.</p>
          </div>
          <div className="diag-log-actions">
            <Button variant="ghost" size="sm" icon="refresh" onClick={onRefreshLogs}>
              Refresh
            </Button>
            <Button
              variant="ghost"
              size="sm"
              icon="external"
              onClick={() => onOpenTarget("logs")}
            >
              Open log folder
            </Button>
          </div>
        </div>

        <div className="log-toolbar diag-log-toolbar">
          <div className="diag-inline-field">
            <label className="diag-inline-label" htmlFor="diag-log-verbosity">
              Log verbosity
            </label>
            <select
              id="diag-log-verbosity"
              className="select diag-inline-select"
              value={settings.logLevel}
              onChange={(event) =>
                onUpdateSettings((draft) => {
                  draft.logLevel = event.target.value as LogLevel;
                })
              }
            >
              <option value="error">Error</option>
              <option value="warn">Warn</option>
              <option value="info">Info</option>
              <option value="debug">Debug</option>
            </select>
          </div>
          <div className="diag-log-filters">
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
          <Button
            variant="ghost"
            size="sm"
            icon="copy"
            onClick={() => void copyFilteredLogs()}
          >
            Copy filtered logs
          </Button>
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
  );
}
