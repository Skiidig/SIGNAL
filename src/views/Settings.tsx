import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import type {
  ArtworkConfig,
  DashboardState,
  LogLevel,
  LogsPayload,
  SelectionMode,
  TransportMode,
} from "../lib/types";
import type { SettingsTab } from "../lib/ui";
import type { SignalActions } from "../state/useSignal";
import {
  Badge,
  Button,
  CapabilityBadge,
  ConnectionPill,
  EmptyState,
  NumberField,
  Segmented,
  Switch,
  SwitchField,
  TextField,
  useNow,
  useToast,
} from "../components/ui";
import { Icon } from "../components/Icon";
import { errorMessage, getLogs } from "../lib/bridge";
import {
  bridgeStatusLabel,
  dynamicNameLabel,
  formatRelative,
  formatTime,
  maskId,
  transportUserLabel,
} from "../lib/format";

export type { SettingsTab };

type LevelFilter = "all" | "error" | "warn" | "info" | "debug";

const tabs: Array<{ id: SettingsTab; label: string }> = [
  { id: "connection", label: "Connection" },
  { id: "sharing", label: "Sharing" },
  { id: "privacy", label: "Privacy" },
  { id: "behavior", label: "Behavior" },
  { id: "advanced", label: "Advanced" },
];

export function Settings({
  state,
  actions,
  initialTab = "connection",
}: {
  state: DashboardState;
  actions: SignalActions;
  initialTab?: SettingsTab;
}) {
  const notify = useToast();
  const [tab, setTab] = useState<SettingsTab>(initialTab);
  const [appId, setAppId] = useState(state.config.discord.appId ?? "");
  const [appIdError, setAppIdError] = useState<string | null>(null);
  const [appIdSaving, setAppIdSaving] = useState(false);
  const [neutralArtwork, setNeutralArtwork] = useState<ArtworkConfig>(
    state.config.discord.neutralArtwork,
  );
  const [neutralError, setNeutralError] = useState<string | null>(null);
  const [neutralSaving, setNeutralSaving] = useState(false);
  const neutralKey = JSON.stringify(state.config.discord.neutralArtwork);
  const [diagnosticsOpen, setDiagnosticsOpen] = useState(false);
  const now = useNow(1000, tab === "advanced" && diagnosticsOpen);

  const [logs, setLogs] = useState<LogsPayload | null>(null);
  const [logsError, setLogsError] = useState<string | null>(null);
  const [level, setLevel] = useState<LevelFilter>("all");
  const [query, setQuery] = useState("");
  const [autoRefresh, setAutoRefresh] = useState(true);

  const tabRefs = useRef(new Map<SettingsTab, HTMLButtonElement>());
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setTab(initialTab);
  }, [initialTab]);

  useEffect(() => {
    const scroller = rootRef.current?.closest<HTMLElement>(".content-scroll");
    scroller?.scrollTo({ top: 0 });
  }, [tab]);

  useEffect(() => {
    setAppId(state.config.discord.appId ?? "");
  }, [state.config.discord.appId]);

  useEffect(() => {
    setNeutralArtwork(state.config.discord.neutralArtwork);
    // The JSON key changes only when the persisted artwork actually changes,
    // so a live state event cannot wipe an in-progress edit.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [neutralKey]);

  const loadLogs = useCallback(async () => {
    if (document.hidden) return;
    try {
      const payload = await getLogs(300);
      setLogs(payload);
      setLogsError(null);
    } catch (error) {
      setLogsError(errorMessage(error));
    }
  }, []);

  useEffect(() => {
    if (tab !== "advanced" || !diagnosticsOpen) return;
    void loadLogs();
    const timer = window.setInterval(() => {
      if (autoRefresh) void loadLogs();
    }, 2500);
    const onVisible = () => {
      if (!document.hidden) void loadLogs();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [autoRefresh, diagnosticsOpen, loadLogs, tab]);

  const filteredLogs = useMemo(() => {
    const entries = logs?.entries ?? [];
    const needle = query.trim().toLowerCase();
    return entries
      .filter((entry) => level === "all" || entry.level === level)
      .filter(
        (entry) =>
          !needle ||
          entry.message.toLowerCase().includes(needle) ||
          entry.scope.toLowerCase().includes(needle),
      )
      .slice()
      .reverse();
  }, [level, logs, query]);

  const patch = (mutate: (config: DashboardState["config"]) => void) => {
    const config = structuredClone(state.config);
    mutate(config);
    void actions.saveConfig(config);
  };

  const saveAppId = async () => {
    const trimmed = appId.trim();
    if (trimmed && !/^\d{17,20}$/.test(trimmed)) {
      setAppIdError("Use the 17-20 digit public application ID.");
      return;
    }
    if (state.config.discord.mode === "live" && !trimmed) {
      setAppIdError("Live mode requires an application ID.");
      return;
    }
    setAppIdError(null);
    const config = structuredClone(state.config);
    config.discord.appId = trimmed || null;
    setAppIdSaving(true);
    try {
      // The toast is emitted by the action only after the backend accepts the write.
      await actions.saveConfig(config, "Application ID saved");
    } finally {
      setAppIdSaving(false);
    }
  };

  const saveNeutralArtwork = async () => {
    const next: ArtworkConfig = {
      largeImage: neutralArtwork.largeImage?.trim() || null,
      largeText: neutralArtwork.largeText?.trim() || null,
      smallImage: neutralArtwork.smallImage?.trim() || null,
      smallText: neutralArtwork.smallText?.trim() || null,
    };
    for (const [label, key] of [
      ["Large image", next.largeImage],
      ["Small image", next.smallImage],
    ] as const) {
      if (key && !/^[A-Za-z0-9_.:-]{1,128}$/.test(key)) {
        setNeutralError(
          `${label} key may only use letters, digits, underscore, dash, colon, or dot.`,
        );
        return;
      }
    }
    for (const [label, text] of [
      ["Large image text", next.largeText],
      ["Small image text", next.smallText],
    ] as const) {
      if (text && text.length > 128) {
        setNeutralError(`${label} must be 128 characters or fewer.`);
        return;
      }
    }
    setNeutralError(null);
    const config = structuredClone(state.config);
    config.discord.neutralArtwork = next;
    setNeutralSaving(true);
    try {
      await actions.saveConfig(config, "Neutral fallback artwork saved");
    } finally {
      setNeutralSaving(false);
    }
  };

  const setTransportMode = (mode: TransportMode) => {
    if (mode === "live" && !state.environment.livePublicationAvailable) {
      notify("error", "Live publication is compiled out of this preview build.");
      return;
    }
    if (mode === "live" && !state.config.discord.appId) {
      notify("error", "Add and save a public application ID before switching to Live Discord.");
      return;
    }
    patch((config) => {
      config.discord.mode = mode;
    });
  };

  const copyLogs = async () => {
    const text = filteredLogs
      .map(
        (entry) =>
          `${new Date(entry.atMs).toISOString()} ${entry.level.toUpperCase()} ${entry.scope} ${entry.message}`,
      )
      .join("\n");
    try {
      await navigator.clipboard.writeText(text || "No log entries");
      notify("success", "Redacted logs copied");
    } catch {
      notify("error", "Clipboard access was denied.");
    }
  };

  const bridgeApps = state.detected.filter((app) => app.bridgeEnabled);
  const staleBridges = bridgeApps.filter((app) => app.bridgeStatus !== "fresh" && app.running);
  const clearBusy = !state.connection.clearUnconfirmed && state.connection.clearPending;
  const activityTitle =
    state.connection.mode === "mock"
      ? "Not checked in preview mode"
      : dynamicNameLabel(state.connection);

  const troubleshooting: Array<{ tone: "amber" | "red" | "neutral"; text: string }> = [];
  if (!state.config.discord.appId) {
    troubleshooting.push({
      tone: "amber",
      text: "No Discord application ID is configured. Add the public ID from the Developer Portal, or stay in Preview mode.",
    });
  }
  if (state.config.discord.mode === "mock") {
    troubleshooting.push({
      tone: "neutral",
      text: state.environment.livePublicationAvailable
        ? "Preview mode is active. Nothing is sent to Discord. Switch to Live Discord after adding and saving an application ID."
        : "Preview mode is active. Live publication is compiled out of this build; nothing is sent to Discord.",
    });
  }
  if (state.config.discord.mode === "live" && !state.environment.discordDetected) {
    troubleshooting.push({
      tone: "amber",
      text: "The Discord desktop process was not detected. Start Discord and use Reconnect.",
    });
  }
  if (state.connection.lastError) {
    troubleshooting.push({ tone: "red", text: state.connection.lastError });
  }
  if (staleBridges.length > 0) {
    troubleshooting.push({
      tone: "amber",
      text: `${staleBridges.length} enabled bridge${staleBridges.length === 1 ? "" : "s"} has no fresh report. Check the user-installed hook or plugin.`,
    });
  }
  if (troubleshooting.length === 0) {
    troubleshooting.push({
      tone: "neutral",
      text: "No actionable issues detected from current local state.",
    });
  }

  const onTabKeyDown = (
    event: ReactKeyboardEvent<HTMLButtonElement>,
    index: number,
  ) => {
    let nextIndex: number | null = null;
    if (event.key === "ArrowRight") nextIndex = (index + 1) % tabs.length;
    else if (event.key === "ArrowLeft") nextIndex = (index - 1 + tabs.length) % tabs.length;
    else if (event.key === "Home") nextIndex = 0;
    else if (event.key === "End") nextIndex = tabs.length - 1;
    if (nextIndex === null) return;
    event.preventDefault();
    const next = tabs[nextIndex];
    setTab(next.id);
    tabRefs.current.get(next.id)?.focus();
  };

  const connectionPanel = (
    <>
      <section className="as-card">
        <div className="as-card-head">
          <div>
            <h2>Discord connection</h2>
            <p>
              Connect SIGNAL&apos;s own Rich Presence with a public application ID. No Discord
              sign-in is required.
            </p>
          </div>
          <Badge
            tone={
              state.config.discord.mode === "mock"
                ? "outline"
                : state.connection.state === "ready"
                  ? "green"
                  : "amber"
            }
          >
            {transportUserLabel(state.config.discord.mode)}
          </Badge>
        </div>

        <div className="as-form-grid">
          <TextField
            id="settings-app-id"
            label="Public App ID"
            value={appId}
            onChange={setAppId}
            placeholder="17-20 digit public application ID"
            hint={`17–20 digits. Currently saved: ${maskId(state.config.discord.appId)}. Used unless an application overrides it.`}
            error={appIdError}
            mono
            maxLength={20}
          />
          <div className="field">
            <span className="field-label">Transport mode</span>
            <Segmented<TransportMode>
              label="Transport mode"
              value={state.config.discord.mode}
              options={[
                { value: "mock", label: "Preview mode" },
                { value: "live", label: "Live Discord" },
              ]}
              disabledValues={
                state.environment.livePublicationAvailable ? [] : ["live"]
              }
              onChange={setTransportMode}
            />
            <p className="field-hint">
              {state.environment.livePublicationAvailable
                ? "Preview mode stays completely offline. Live Discord uses the local desktop connection."
                : "Live publication is compiled out of this preview build. The transport is always mock; no settings file can change that."}
            </p>
          </div>
        </div>

        <div className="as-actions-row">
          <Button
            variant="secondary"
            size="sm"
            onClick={() => void saveAppId()}
            disabled={appIdSaving}
          >
            {appIdSaving ? "Saving…" : "Save App ID"}
          </Button>
          <Button variant="ghost" size="sm" icon="external" onClick={() => void actions.openPortal()}>
            Developer Portal
          </Button>
        </div>

        <div className="as-status-row">
          <div className="as-status-copy">
            <span className="as-eyebrow">Connection</span>
            <ConnectionPill connection={state.connection} />
          </div>
          <Button
            variant="secondary"
            size="sm"
            icon="refresh"
            onClick={() => void actions.reconnect()}
          >
            Reconnect
          </Button>
        </div>

        {state.connection.lastError ? (
          <div className="as-inline-alert" role="status">
            <Icon name="alert" size={15} />
            <span>{state.connection.lastError}</span>
          </div>
        ) : null}

        <div className="as-note">
          <Icon name="shield" size={15} />
          <p>
            Only the public application ID is needed. SIGNAL never asks for your Discord account
            token, password, or client secret.
          </p>
        </div>

        <SwitchField
          label="Clear SIGNAL activity on exit"
          description="Best-effort clear for SIGNAL's own connection only. Other applications are never touched."
          checked={state.config.discord.clearOnExit}
          onChange={(checked) =>
            patch((config) => {
              config.discord.clearOnExit = checked;
            })
          }
        />
      </section>
    </>
  );

  const sharingPanel = (
    <section className="as-card">
      <div className="as-card-head">
        <div>
          <h2>What gets shared</h2>
          <p>
            Optional details come only from a verified local bridge that you enable for an
            application. Nothing here reads prompts, responses, or files.
          </p>
        </div>
      </div>

      <SwitchField
        label="Allow local bridge metadata"
        description="Master switch. When off, local JSON bridge files are ignored across all agents."
        checked={state.config.privacy.allowBridgeMetadata}
        onChange={(checked) =>
          patch((config) => {
            config.privacy.allowBridgeMetadata = checked;
          })
        }
      />
      <SwitchField
        label="Show verified model names"
        description="Only when an enabled bridge report supplies a verified model."
        checked={state.config.privacy.showModelNames}
        onChange={(checked) =>
          patch((config) => {
            config.privacy.showModelNames = checked;
          })
        }
      />
      <SwitchField
        label="Show reasoning level"
        description="Only when a documented bridge reports it; never inferred."
        checked={state.config.privacy.showReasoning}
        onChange={(checked) =>
          patch((config) => {
            config.privacy.showReasoning = checked;
          })
        }
      />
      <SwitchField
        label="Show coarse agent state"
        description="For example Working or Waiting, only when explicitly reported."
        checked={state.config.privacy.showTaskState}
        onChange={(checked) =>
          patch((config) => {
            config.privacy.showTaskState = checked;
          })
        }
      />

      <div className="as-note">
        <Icon name="shield" size={15} />
        <p>
          These switches apply only to explicitly reported bridge metadata. SIGNAL never shares
          prompts, transcripts, conversation content, file paths, or project names.
        </p>
      </div>
    </section>
  );

  const privacyPanel = (
    <>
      <section className="as-card">
        <div className="as-card-head">
          <div>
            <h2>Local detection &amp; Discord sharing</h2>
            <p>
              Detection stays on this machine. Only the single selected activity can become
              visible to other people through Discord.
            </p>
          </div>
        </div>
        <div className="as-compare">
          <div className="as-compare-item">
            <span className="as-eyebrow">On this device</span>
            <h3>Process detection</h3>
            <p>
              SIGNAL checks which monitored applications are running and which one is focused.
              This information stays local.
            </p>
          </div>
          <div className="as-compare-item">
            <span className="as-eyebrow">On Discord</span>
            <h3>Your published activity</h3>
            <p>
              Only the app name, the text you configure, optional artwork, and an optional
              session timer are shared. Switching to Preview mode sends nothing.
            </p>
          </div>
        </div>
      </section>

      <section className="as-card">
        <div className="as-card-head">
          <div>
            <h2>SIGNAL-owned activity only</h2>
            <p>SIGNAL manages one local connection and its own activity payload.</p>
          </div>
          <Badge tone="accent">SIGNAL-owned only</Badge>
        </div>
        <ul className="as-safety-list">
          <li>
            <Icon name="check" size={15} />
            <span>Other local Rich Presence clients remain untouched and independent.</span>
          </li>
          <li>
            <Icon name="check" size={15} />
            <span>SIGNAL never clears another application&apos;s activity.</span>
          </li>
          <li>
            <Icon name="check" size={15} />
            <span>No Discord account tokens, client injection, or privilege changes.</span>
          </li>
        </ul>
        <p className="as-footnote">
          Clearing activity affects SIGNAL&apos;s own connection only. The Clear activity button
          lives in Advanced diagnostics; the clear-on-exit preference is in Connection.
        </p>
      </section>
    </>
  );

  const behaviorPanel = (
    <>
      <section className="as-card">
        <div className="as-card-head">
          <div>
            <h2>Selection</h2>
            <p>Choose which monitored application becomes your published activity.</p>
          </div>
        </div>

        <div className="as-span">
          <span className="as-field-label">Selection policy</span>
          <Segmented<SelectionMode>
            label="Selection policy"
            value={state.selection.mode}
            options={[
              { value: "foreground", label: "Auto-detect" },
              { value: "activeAgent", label: "Active agent" },
              { value: "priority", label: "Priority" },
              { value: "pinned", label: "Pinned" },
              { value: "paused", label: "Paused" },
            ]}
            onChange={(mode) => void actions.setMode(mode)}
          />
          <p className="field-hint">
            Auto-detect follows the foreground application. Active agent, Priority, Pinned, and
            Paused remain available here as explicit policies.
          </p>
        </div>

        <div className="as-form-grid">
          <div className="field">
            <label htmlFor="pinned-select">Pinned application</label>
            <select
              id="pinned-select"
              className="input"
              value={state.selection.pinnedProfileId ?? ""}
              onChange={(event) => {
                void actions.pin(event.target.value || null);
              }}
            >
              <option value="">No pin</option>
              {state.detected
                .filter((app) => app.enabled)
                .map((app) => (
                  <option key={app.profileId} value={app.profileId}>
                    {app.displayName}
                    {app.running ? " · running" : ""}
                  </option>
                ))}
            </select>
            <p className="field-hint">
              Pinning switches the policy to Pinned while broadcasting is running.
            </p>
          </div>
          <NumberField
            id="debounce"
            label="Switch settle time"
            value={state.config.selection.switchDebounceMs}
            onCommit={(value) =>
              patch((config) => {
                config.selection.switchDebounceMs = value;
              })
            }
            min={250}
            max={10000}
            step={50}
            suffix="ms"
            hint="How long a foreground switch must remain stable."
          />
        </div>

        <SwitchField
          label="Priority fallback"
          description="Use the highest-priority running app when nothing monitored is focused."
          checked={state.config.selection.fallbackToPriority}
          onChange={(checked) =>
            patch((config) => {
              config.selection.fallbackToPriority = checked;
            })
          }
        />
      </section>

      <section className="as-card">
        <div className="as-card-head">
          <div>
            <h2>Detection</h2>
            <p>
              Local bounds for observed applications and the installed catalog.
              Discovery never grants publication permission.
            </p>
          </div>
        </div>
        <SwitchField
          label="Show running applications"
          description="Lists user-facing windows in Applications → Running. This is a local view preference, not consent."
          checked={state.config.discovery.showRunningApps}
          onChange={(checked) =>
            patch((config) => {
              config.discovery.showRunningApps = checked;
            })
          }
        />
        <div className="as-form-grid">
          <NumberField
            id="max-running-apps"
            label="Running application limit"
            value={state.config.discovery.maxRunningApps}
            onCommit={(value) =>
              patch((config) => {
                config.discovery.maxRunningApps = value;
              })
            }
            min={10}
            max={60}
            hint="Bounds one observation pass. Hidden helpers are folded, not listed."
          />
          <NumberField
            id="max-catalog-entries"
            label="Installed catalog limit"
            value={state.config.discovery.maxCatalogEntries}
            onCommit={(value) =>
              patch((config) => {
                config.discovery.maxCatalogEntries = value;
              })
            }
            min={50}
            max={1000}
            hint="Bounds the read-only Start Menu and registration scan."
          />
        </div>
        <p className="as-footnote">
          SIGNAL reads process names, visible window ownership, and version
          metadata for candidates. It does not read window titles, command lines,
          file contents, URLs, or keystrokes. Applications with only an
          executable-name identity are marked for review.
        </p>
      </section>

      <section className="as-card">
        <div className="as-card-head">
          <div>
            <h2>Idle</h2>
            <p>Stop publishing when you step away, then resume when input returns.</p>
          </div>
        </div>
        <SwitchField
          label="Clear activity when idle"
          description="Detection continues; the next eligible activity is selected when input resumes."
          checked={state.config.idle.enabled}
          onChange={(checked) =>
            patch((config) => {
              config.idle.enabled = checked;
            })
          }
        />
        <NumberField
          id="idle-minutes"
          label="Idle timeout"
          value={Math.round(state.config.idle.timeoutSecs / 60)}
          onCommit={(minutes) =>
            patch((config) => {
              config.idle.timeoutSecs = minutes * 60;
            })
          }
          min={1}
          max={1440}
          suffix="min"
          hint="Measured from local system input, never from application content."
          disabled={!state.config.idle.enabled}
        />
        {state.selection.idle ? (
          <div className="as-inline-alert">
            <Icon name="clock" size={15} />
            <span>System input is idle; SIGNAL is not publishing.</span>
          </div>
        ) : null}
      </section>

      <section className="as-card">
        <div className="as-card-head">
          <div>
            <h2>Tray &amp; startup</h2>
            <p>Keep SIGNAL available in the background without changing other applications.</p>
          </div>
        </div>
        <SwitchField
          label="Close to tray"
          description={
            state.environment.trayAvailable
              ? "Closing the dashboard keeps monitoring active. Use Quit from the tray to exit."
              : "Tray registration is disabled in this preview build. Closing the window quits SIGNAL."
          }
          checked={state.config.tray.closeToTray}
          disabled={!state.environment.trayAvailable}
          onChange={(checked) =>
            patch((config) => {
              config.tray.closeToTray = checked;
            })
          }
        />
        <SwitchField
          label="Start minimized"
          description="Open to the tray instead of showing the dashboard at launch."
          checked={state.config.tray.startMinimized}
          disabled={!state.environment.trayAvailable}
          onChange={(checked) =>
            patch((config) => {
              config.tray.startMinimized = checked;
            })
          }
        />
        <SwitchField
          label="Start SIGNAL with Windows"
          description={
            state.environment.startupChangeAllowed
              ? "Writes one HKCU Run entry named SIGNAL V2.1 Preview (reserved; distinct from v1). Disable at any time; the v1 entry is never changed."
              : "UI preview only. This build makes no registry change and leaves the existing SIGNAL v1 startup entry untouched."
          }
          checked={state.config.startup.enabled}
          disabled={!state.environment.startupChangeAllowed}
          onChange={(enabled) => void actions.setStartup(enabled)}
          badge={
            state.environment.startupRegistered ? (
              <Badge tone="green">Registered</Badge>
            ) : (
              <Badge tone="outline">Off</Badge>
            )
          }
        />
        {state.environment.startupChangeAllowed &&
        state.config.startup.enabled !== state.environment.startupRegistered ? (
          <div className="as-inline-alert">
            <Icon name="alert" size={15} />
            <span>
              Startup preference and the Windows registry entry differ. Toggle startup again to
              re-apply it.
            </span>
          </div>
        ) : null}
      </section>

      <section className="as-card">
        <div className="as-card-head">
          <div>
            <h2>Appearance</h2>
            <p>Density and motion are local display preferences.</p>
          </div>
        </div>
        <div className="as-form-grid">
          <div className="field">
            <span className="field-label">Density</span>
            <Segmented
              label="Density"
              value={state.config.appearance.density}
              options={[
                { value: "compact", label: "Compact" },
                { value: "comfortable", label: "Comfortable" },
              ]}
              onChange={(density) =>
                patch((config) => {
                  config.appearance.density = density;
                })
              }
            />
          </div>
          <div className="field">
            <span className="field-label">Motion</span>
            <Segmented
              label="Motion"
              value={state.config.appearance.motion}
              options={[
                { value: "system", label: "Follow Windows" },
                { value: "reduced", label: "Reduced" },
              ]}
              onChange={(motion) =>
                patch((config) => {
                  config.appearance.motion = motion;
                })
              }
            />
            <p className="field-hint">
              Reduced motion also honors the Windows accessibility setting.
            </p>
          </div>
        </div>
      </section>
    </>
  );

  const advancedPanel = (
    <>
      <section className="as-card">
        <div className="as-card-head">
          <div>
            <h2>Diagnostics</h2>
            <p>Connection health, adapter status, and locally redacted logs.</p>
          </div>
          <Badge tone="outline">Local only</Badge>
        </div>

        <details
          className="as-disclosure as-diag-disclosure"
          open={diagnosticsOpen}
          onToggle={(event) => setDiagnosticsOpen(event.currentTarget.open)}
        >
          <summary>
            <span>Advanced diagnostics</span>
            <Icon name="chevronDown" size={15} className="as-chevron" />
          </summary>
          <div className="as-diag-body">
            <div className="as-subhead">
              <div>
                <h3>Health summary</h3>
                <p>Current local runtime state.</p>
              </div>
              <div className="as-inline-actions">
                <ConnectionPill connection={state.connection} />
                <Button
                  variant="secondary"
                  size="sm"
                  icon="refresh"
                  onClick={() => void actions.reconnect()}
                >
                  Reconnect
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  icon="link"
                  onClick={() => void actions.openBridgeFolder()}
                >
                  Bridge folder
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  icon="clear"
                  onClick={() => void actions.clearActivity()}
                  disabled={clearBusy}
                  ariaBusy={clearBusy}
                  title={
                    state.connection.clearUnconfirmed
                      ? "The last clear was not acknowledged. Retry it."
                      : undefined
                  }
                >
                  {clearBusy
                    ? "Clearing…"
                    : state.connection.clearUnconfirmed
                      ? "Retry clear"
                      : "Clear activity"}
                </Button>
              </div>
            </div>

            <dl className="as-kv-grid">
              <div className="as-kv">
                <dt>Transport</dt>
                <dd>{state.connection.mode === "mock" ? "Preview mode" : "Local IPC"}</dd>
              </div>
              <div className="as-kv">
                <dt>Application ID</dt>
                <dd className="mono">{maskId(state.config.discord.appId)}</dd>
              </div>
              <div className="as-kv">
                <dt>Activity title</dt>
                <dd>{activityTitle}</dd>
              </div>
              <div className="as-kv">
                <dt>Last sent</dt>
                <dd>
                  {formatRelative(state.connection.lastSentAt, now)}
                  {state.connection.rateLimited
                    ? " · Rate limited"
                    : state.connection.queued
                      ? " · Queued"
                      : ""}
                </dd>
              </div>
              <div className="as-kv">
                <dt>Reconnect</dt>
                <dd>
                  {state.connection.state === "backoff"
                    ? `Attempt ${state.connection.reconnectAttempt}`
                    : "Standby"}
                  {state.connection.nextAttemptAt
                    ? ` · ${formatTime(state.connection.nextAttemptAt)}`
                    : ""}
                </dd>
              </div>
              <div className="as-kv">
                <dt>Discord process</dt>
                <dd>{state.environment.discordDetected ? "Detected" : "Not detected"}</dd>
              </div>
              <div className="as-kv">
                <dt>Activity ownership</dt>
                <dd>SIGNAL-owned only</dd>
              </div>
              <div className="as-kv">
                <dt>Last detection</dt>
                <dd className="mono">
                  {formatRelative(state.timestamps.lastDetectionAt, now)}
                </dd>
              </div>
              <div className="as-kv">
                <dt>Last update</dt>
                <dd className="mono">{formatRelative(state.timestamps.lastUpdateAt, now)}</dd>
              </div>
              <div className="as-kv">
                <dt>Version</dt>
                <dd className="mono">{state.environment.version}</dd>
              </div>
              <div className="as-kv">
                <dt>Startup</dt>
                <dd>{state.environment.startupRegistered ? "Registered" : "Off"}</dd>
              </div>
              <div className="as-kv">
                <dt>Bridge directory</dt>
                <dd className="mono">{state.environment.bridgeDirectoryDisplay}</dd>
              </div>
            </dl>

            <div className="as-subsection">
              <div className="as-subhead">
                <div>
                  <h3>Adapter status</h3>
                  <p>Capability reflects verified local metadata right now.</p>
                </div>
              </div>
              <div className="as-table-wrap">
                <table className="as-table">
                  <thead>
                    <tr>
                      <th scope="col">Application</th>
                      <th scope="col">State</th>
                      <th scope="col">Level</th>
                      <th scope="col">Bridge</th>
                      <th scope="col">Integration</th>
                    </tr>
                  </thead>
                  <tbody>
                    {state.detected.map((app) => (
                      <tr key={app.profileId}>
                        <td>{app.displayName}</td>
                        <td>
                          {app.running ? (
                            <span>
                              Running · {app.processCount} process
                              {app.processCount === 1 ? "" : "es"}
                            </span>
                          ) : (
                            <span className="muted">Not running</span>
                          )}
                        </td>
                        <td>
                          <CapabilityBadge level={app.capability} bridged={app.bridged} />
                        </td>
                        <td>
                          {app.bridgeSupported ? (
                            <Badge
                              tone={
                                app.bridgeStatus === "fresh"
                                  ? "accent"
                                  : app.bridgeEnabled
                                    ? "amber"
                                    : "outline"
                              }
                            >
                              {bridgeStatusLabel(app.bridgeStatus, app.bridgeEnabled)}
                            </Badge>
                          ) : (
                            <span className="muted">Not available</span>
                          )}
                        </td>
                        <td className="muted">{app.integration}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>

            <div className="as-subsection">
              <div className="as-subhead">
                <div>
                  <h3>Troubleshooting</h3>
                  <p>Guidance is derived from current local state.</p>
                </div>
              </div>
              <ul className="as-troubleshoot">
                {troubleshooting.map((item, index) => (
                  <li key={index} className={`as-trouble as-trouble-${item.tone}`}>
                    <Icon name={item.tone === "red" ? "alert" : "shield"} size={15} />
                    <span>{item.text}</span>
                  </li>
                ))}
              </ul>
            </div>

            <div className="as-subsection">
              <div className="as-subhead">
                <div>
                  <h3>Redacted local logs</h3>
                  <p>Stored on this machine only with paths and tokens removed.</p>
                </div>
                <div className="as-inline-actions">
                  <span className="as-inline-switch">
                    <Switch
                      checked={autoRefresh}
                      onChange={setAutoRefresh}
                      label="Auto-refresh logs"
                    />
                    <span>Auto-refresh</span>
                  </span>
                  <Button variant="ghost" size="sm" icon="refresh" onClick={() => void loadLogs()}>
                    Refresh
                  </Button>
                  <Button variant="ghost" size="sm" icon="copy" onClick={() => void copyLogs()}>
                    Copy
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    icon="external"
                    onClick={() => void actions.openLogFolder()}
                  >
                    Log folder
                  </Button>
                </div>
              </div>

              <div className="as-log-toolbar">
                <select
                  className="input as-log-filter"
                  aria-label="Level"
                  value={level}
                  onChange={(event) => setLevel(event.target.value as LevelFilter)}
                >
                  <option value="all">All levels</option>
                  <option value="error">Error</option>
                  <option value="warn">Warning</option>
                  <option value="info">Info</option>
                  <option value="debug">Debug</option>
                </select>
                <div className="search-box as-log-search">
                  <Icon name="search" size={14} />
                  <input
                    type="search"
                    placeholder="Filter log entries"
                    value={query}
                    onChange={(event) => setQuery(event.target.value)}
                    aria-label="Filter log entries"
                  />
                </div>
                <span className="as-log-path mono">
                  {logs?.fileDisplay ?? "%LOCALAPPDATA%\\SIGNAL\\logs\\signal.log"}
                </span>
              </div>

              {logsError ? (
                <div className="as-inline-alert" role="alert">
                  <Icon name="alert" size={15} />
                  <span>{logsError}</span>
                </div>
              ) : null}

              {logs === null && !logsError ? (
                <p className="as-helper">Loading local logs…</p>
              ) : filteredLogs.length === 0 ? (
                <EmptyState
                  icon="terminal"
                  title="No log entries match"
                  body="Change the level filter or perform an action. Logs are written locally with paths and token-shaped strings removed."
                />
              ) : (
                <div
                  className="as-log-box"
                  role="log"
                  aria-label="Redacted application logs"
                  tabIndex={0}
                >
                  {filteredLogs.map((entry, index) => (
                    <div className="as-log-line" key={`${entry.atMs}-${index}`}>
                      <span className="as-log-time mono">{formatTime(entry.atMs)}</span>
                      <span className={`as-log-level level-${entry.level}`}>{entry.level}</span>
                      <span className="as-log-scope mono">{entry.scope}</span>
                      <span className="as-log-message">{entry.message}</span>
                    </div>
                  ))}
                </div>
              )}

              <div className="as-form-grid">
                <div className="field">
                  <label htmlFor="log-level">Log level</label>
                  <select
                    id="log-level"
                    className="input"
                    value={state.config.diagnostics.logLevel}
                    onChange={(event) =>
                      patch((config) => {
                        config.diagnostics.logLevel = event.target.value as LogLevel;
                      })
                    }
                  >
                    <option value="error">Error</option>
                    <option value="warn">Warning</option>
                    <option value="info">Info</option>
                    <option value="debug">Debug</option>
                  </select>
                </div>
                <NumberField
                  id="retain-entries"
                  label="Retained log entries"
                  value={state.config.diagnostics.retainEntries}
                  onCommit={(value) =>
                    patch((config) => {
                      config.diagnostics.retainEntries = value;
                    })
                  }
                  min={50}
                  max={1000}
                  step={50}
                />
              </div>
            </div>
          </div>
        </details>
      </section>

      <section className="as-card">
        <div className="as-card-head">
          <div>
            <h2>Neutral fallback artwork</h2>
            <p>
              Used when a profile has no artwork of its own. Upload asset keys in the Discord
              Developer Portal first.
            </p>
          </div>
        </div>
        <div className="as-form-grid">
          <TextField
            id="neutral-large-image"
            label="Large image key"
            value={neutralArtwork.largeImage ?? ""}
            onChange={(value) =>
              setNeutralArtwork((current) => ({ ...current, largeImage: value || null }))
            }
            placeholder="signal_neutral"
            mono
            maxLength={128}
          />
          <TextField
            id="neutral-large-text"
            label="Large image text"
            value={neutralArtwork.largeText ?? ""}
            onChange={(value) =>
              setNeutralArtwork((current) => ({ ...current, largeText: value || null }))
            }
            placeholder="SIGNAL"
            maxLength={128}
          />
          <TextField
            id="neutral-small-image"
            label="Small image key"
            value={neutralArtwork.smallImage ?? ""}
            onChange={(value) =>
              setNeutralArtwork((current) => ({ ...current, smallImage: value || null }))
            }
            placeholder="optional"
            mono
            maxLength={128}
          />
          <TextField
            id="neutral-small-text"
            label="Small image text"
            value={neutralArtwork.smallText ?? ""}
            onChange={(value) =>
              setNeutralArtwork((current) => ({ ...current, smallText: value || null }))
            }
            placeholder="optional"
            maxLength={128}
          />
        </div>
        {neutralError ? (
          <div className="as-inline-alert" role="alert">
            <Icon name="alert" size={15} />
            <span>{neutralError}</span>
          </div>
        ) : null}
        <div className="as-actions-row">
          <Button
            variant="secondary"
            size="sm"
            onClick={() => void saveNeutralArtwork()}
            disabled={neutralSaving}
          >
            Save fallback artwork
          </Button>
        </div>
      </section>

      <details className="as-disclosure">
        <summary>
          <span>Reconnection backoff</span>
          <Icon name="chevronDown" size={15} className="as-chevron" />
        </summary>
        <div className="as-disclosure-body">
          <p className="as-helper">
            Bounded exponential backoff for the local Discord connection. These limits prevent
            retry storms while Discord is unavailable.
          </p>
          <div className="as-form-grid">
            <NumberField
              id="reconnect-initial"
              label="Initial delay"
              value={state.config.reconnect.initialDelayMs}
              onCommit={(value) =>
                patch((config) => {
                  config.reconnect.initialDelayMs = value;
                })
              }
              min={250}
              max={120000}
              step={250}
              suffix="ms"
            />
            <NumberField
              id="reconnect-max"
              label="Maximum delay"
              value={state.config.reconnect.maxDelayMs}
              onCommit={(value) =>
                patch((config) => {
                  config.reconnect.maxDelayMs = value;
                })
              }
              min={1000}
              max={300000}
              step={1000}
              suffix="ms"
            />
            <NumberField
              id="reconnect-jitter"
              label="Jitter"
              value={state.config.reconnect.jitterPercent}
              onCommit={(value) =>
                patch((config) => {
                  config.reconnect.jitterPercent = value;
                })
              }
              min={0}
              max={50}
              suffix="%"
            />
          </div>
        </div>
      </details>

    </>
  );

  return (
    <div className="settings-wrap view-enter" ref={rootRef}>
      <div className="as-tabs" role="tablist" aria-label="Settings sections">
        {tabs.map((item, index) => (
          <button
            key={item.id}
            ref={(node) => {
              if (node) tabRefs.current.set(item.id, node);
              else tabRefs.current.delete(item.id);
            }}
            type="button"
            role="tab"
            id={`settings-tab-${item.id}`}
            className={`as-tab ${tab === item.id ? "is-active" : ""}`.trim()}
            aria-selected={tab === item.id}
            aria-controls={`settings-panel-${item.id}`}
            tabIndex={tab === item.id ? 0 : -1}
            onClick={() => setTab(item.id)}
            onKeyDown={(event) => onTabKeyDown(event, index)}
          >
            {item.label}
          </button>
        ))}
      </div>

      <div
        className="as-panel"
        role="tabpanel"
        id="settings-panel-connection"
        aria-labelledby="settings-tab-connection"
        tabIndex={0}
        hidden={tab !== "connection"}
      >
        {connectionPanel}
      </div>
      <div
        className="as-panel"
        role="tabpanel"
        id="settings-panel-sharing"
        aria-labelledby="settings-tab-sharing"
        tabIndex={0}
        hidden={tab !== "sharing"}
      >
        {sharingPanel}
      </div>
      <div
        className="as-panel"
        role="tabpanel"
        id="settings-panel-privacy"
        aria-labelledby="settings-tab-privacy"
        tabIndex={0}
        hidden={tab !== "privacy"}
      >
        {privacyPanel}
      </div>
      <div
        className="as-panel"
        role="tabpanel"
        id="settings-panel-behavior"
        aria-labelledby="settings-tab-behavior"
        tabIndex={0}
        hidden={tab !== "behavior"}
      >
        {behaviorPanel}
      </div>
      <div
        className="as-panel"
        role="tabpanel"
        id="settings-panel-advanced"
        aria-labelledby="settings-tab-advanced"
        tabIndex={0}
        hidden={tab !== "advanced"}
      >
        {advancedPanel}
      </div>
    </div>
  );
}
