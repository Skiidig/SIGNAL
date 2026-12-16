// Diagnostics: bounded local evidence, no fabricated health. Every label here
// describes backend state that the native runtime actually reported.
import { useCallback, useEffect, useMemo, useState } from "react";
import type { DashboardState, LogEntry, LogLevel } from "../lib/types";
import type { SignalActions } from "../state/useSignal";
import { errorMessage, getLogs } from "../lib/bridge";
import { Badge, Button, EmptyState, Section, useToast } from "../components/ui";
import { formatRelative, formatTime } from "../lib/format";

type LevelFilter = "all" | LogLevel;

export function Diagnostics({
  state,
  actions,
}: {
  state: DashboardState;
  actions: SignalActions;
}) {
  const [entries, setEntries] = useState<LogEntry[]>([]);
  const [fileDisplay, setFileDisplay] = useState("");
  const [level, setLevel] = useState<LevelFilter>("all");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const notify = useToast();

  const refresh = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const payload = await getLogs(300);
      setEntries(payload.entries);
      setFileDisplay(payload.fileDisplay);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const filtered = useMemo(
    () => (level === "all" ? entries : entries.filter((entry) => entry.level === level)),
    [entries, level],
  );

  const configured = state.detected.filter((app) => app.enabled).length;
  const runningConfigured = state.detected.filter((app) => app.running && app.enabled).length;
  const bridges = state.detected.filter((app) => app.bridged);

  const copySummary = async () => {
    const summary = [
      `SIGNAL ${state.environment.version}`,
      `scope: ${state.environment.publicationScope}`,
      `transport: ${state.connection.mode}`,
      `connection: ${stateLabel(state.connection.state)}`,
      `live publication available: ${state.environment.livePublicationAvailable}`,
      `running apps: ${state.running.length}`,
      `configured apps: ${configured}`,
      `configured + running: ${runningConfigured}`,
      `bridges supplying metadata: ${bridges.length}`,
      `last detection: ${state.timestamps.lastDetectionAt ?? "never"}`,
      `last update: ${state.timestamps.lastUpdateAt ?? "never"}`,
      `tray: ${state.environment.trayAvailable ? "enabled" : "disabled"}`,
      `startup writes allowed: ${state.environment.startupChangeAllowed}`,
      `log entries retained: ${entries.length}`,
    ].join("\n");
    try {
      await navigator.clipboard.writeText(summary);
      notify("success", "Redacted diagnostics summary copied");
    } catch {
      notify("error", "Clipboard is unavailable. Select and copy the log text instead.");
    }
  };

  return (
    <div className="diagnostics view-enter">
      <Section
        title="Publication"
        description="The transport boundary is compiled into this build. A settings file cannot lift it."
        actions={
          <div className="diagnostic-actions">
            <Button variant="ghost" size="sm" icon="copy" onClick={() => void copySummary()}>
              Copy summary
            </Button>
            <Button variant="secondary" size="sm" icon="refresh" onClick={() => void actions.reconnect()}>
              Reconnect transport
            </Button>
          </div>
        }
      >
        <div className="diagnostic-grid">
          <Fact label="Scope" value={state.environment.publicationScope} />
          <Fact
            label="Transport"
            value={state.connection.mode === "mock" ? "Mock / preview" : "Live Discord"}
            tone={state.connection.mode === "mock" ? "warn" : "accent"}
          />
          <Fact label="Connection state" value={stateLabel(state.connection.state)} />
          <Fact
            label="Application ID"
            value={state.connection.appIdConfigured ? "Configured (public ID only)" : "Not configured"}
          />
          <Fact label="Publication pending" value={yesNo(state.connection.publicationPending)} />
          <Fact label="Clear pending" value={yesNo(state.connection.clearPending)} />
          <Fact label="Last acknowledgement" value={formatRelative(state.connection.lastSentAt)} />
          <Fact label="Dynamic title" value={state.connection.dynamicName} />
        </div>
      </Section>

      <Section
        title="Discovery"
        description="Windows process and window ownership only. No titles, command lines, file contents, or keystrokes."
      >
        <div className="diagnostic-grid">
          <Fact label="Running applications" value={String(state.running.length)} />
          <Fact label="Configured applications" value={String(configured)} />
          <Fact label="Configured and running" value={String(runningConfigured)} />
          <Fact label="Last detection" value={formatRelative(state.timestamps.lastDetectionAt)} />
          <Fact label="Discord process" value={state.environment.discordDetected ? "Detected" : "Not detected"} />
          <Fact label="AMWin-RP process" value={state.environment.amwinDetected ? "Detected" : "Not detected"} />
          <Fact label="Bridges supplying metadata" value={String(bridges.length)} />
          <Fact label="Data directory" value={state.environment.dataDirectoryDisplay} mono />
        </div>
        {state.environment.amwinDetected ? (
          <p className="diagnostic-note">
            AMWin-RP is running independently. SIGNAL never terminates, reconfigures,
            or clears another publisher. Discord's multi-client arbitration is not
            guaranteed; use Pause if you need only one publisher visible.
          </p>
        ) : null}
      </Section>

      <Section
        title="Application adapters"
        description="Capability levels are claims about verified surfaces, not about the current session."
      >
        {state.detected.length === 0 ? (
          <EmptyState
            icon="apps"
            title="No configured adapters"
            body="Add an application to see its adapter and capability state here."
          />
        ) : (
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th scope="col">Application</th>
                  <th scope="col">State</th>
                  <th scope="col">Capability</th>
                  <th scope="col">Bridge</th>
                  <th scope="col">Priority</th>
                </tr>
              </thead>
              <tbody>
                {state.detected.map((app) => (
                  <tr key={app.profileId}>
                    <td>{app.displayName}</td>
                    <td>{app.running ? (app.enabled ? "Running" : "Running · disabled") : app.enabled ? "Idle" : "Disabled"}</td>
                    <td>{app.capability}</td>
                    <td>{app.bridgeSupported ? app.bridgeStatus : "Not available"}</td>
                    <td className="mono">{app.priority}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Section>

      <Section
        title="Recent local logs"
        description="Bounded in-memory entries. Paths and token-shaped strings are redacted before they reach this list."
        actions={
          <div className="diagnostic-actions">
            <label className="apps-filter">
              <span className="sr-only">Filter log level</span>
              <select value={level} onChange={(event) => setLevel(event.target.value as LevelFilter)}>
                <option value="all">All levels</option>
                <option value="error">Error</option>
                <option value="warn">Warn</option>
                <option value="info">Info</option>
                <option value="debug">Debug</option>
              </select>
            </label>
            <Button variant="secondary" size="sm" icon="refresh" onClick={() => void refresh()} disabled={loading} ariaBusy={loading}>
              {loading ? "Reading…" : "Refresh"}
            </Button>
            <Button variant="ghost" size="sm" icon="external" onClick={() => void actions.openLogFolder()}>
              Open folder
            </Button>
          </div>
        }
      >
        {error ? (
          <div className="notice-banner is-bad" role="alert">
            <span className="notice-copy">{error}</span>
          </div>
        ) : null}
        {filtered.length === 0 ? (
          <EmptyState icon="terminal" title="No log entries" body={loading ? "Reading local logs…" : "Nothing has been recorded at this level yet."} />
        ) : (
          <ul className="log-list" aria-label="Recent log entries">
            {filtered
              .slice()
              .reverse()
              .map((entry, index) => (
                <li key={`${entry.atMs}-${index}`} className={`log-row is-${entry.level}`}>
                  <span className="log-time">{formatTime(entry.atMs)}</span>
                  <span className="log-level">{entry.level}</span>
                  <span className="log-scope">{entry.scope}</span>
                  <span className="log-message">{entry.message}</span>
                </li>
              ))}
          </ul>
        )}
        <p className="apps-scan-meta">
          Log file: <span className="mono">{fileDisplay || "…"}</span> · {entries.length} entries retained
        </p>
      </Section>

      <Section title="Environment" description="Read-only facts reported by the native runtime.">
        <div className="diagnostic-grid">
          <Fact label="Version" value={state.environment.version} mono />
          <Fact label="Tray" value={state.environment.trayAvailable ? "Registered" : "Not registered (preview isolation)"} />
          <Fact label="Startup registration" value={state.environment.startupRegistered ? "Present (v1 entry)" : "Not registered"} />
          <Fact label="Bridge directory" value={state.environment.bridgeDirectoryDisplay} mono />
          <Fact label="Selected policy" value={state.selection.mode} />
          <Fact label="Current selection" value={state.selection.currentProfileId ?? "None"} mono />
        </div>
      </Section>
    </div>
  );
}

function Fact({
  label,
  value,
  tone,
  mono = false,
}: {
  label: string;
  value: string;
  tone?: "accent" | "warn";
  mono?: boolean;
}) {
  return (
    <div className="diagnostic-fact">
      <span className="diagnostic-label">{label}</span>
      {tone ? (
        <Badge tone={tone}>{value}</Badge>
      ) : (
        <span className={`diagnostic-value ${mono ? "mono" : ""}`.trim()}>{value}</span>
      )}
    </div>
  );
}

function yesNo(value: boolean): string {
  return value ? "Yes" : "No";
}

function stateLabel(value: string): string {
  switch (value) {
    case "mockReady":
      return "Preview ready";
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
