import { useCallback, useEffect, useRef, useState } from "react";
import { useSignal, type SaveStatus } from "./state/useSignal";
import type { DashboardState, UpdateCheckResult } from "./lib/types";
import { ToastProvider } from "./components/ui";
import { commands, getLogs } from "./lib/bridge";
import { BrandMark, Icon } from "./v2/Icons";
import { Button, StatusPill, ToastRegion, type ToastItem } from "./v2/Primitives";
import { Overview } from "./v2/views/Overview";
import { ApplicationsView as Applications } from "./v2/views/Applications";
import { SettingsView as Settings } from "./v2/views/Settings";
import { Diagnostics } from "./v2/views/Diagnostics";
import { Recap } from "./v2/views/Recap";
import { Onboarding } from "./v2/Onboarding";
import { useUiModel } from "./v2/useUiModel";
import type { LogEntry } from "./lib/types";
import type { SettingsGroup } from "./v2/types";

type ViewId = "overview" | "applications" | "settings" | "diagnostics" | "recap";
type ClearNotice = "cleared" | "empty";

const navigation: Array<{
  id: ViewId;
  label: string;
  subtitle: string;
  icon: "overview" | "apps" | "settings" | "diagnostics" | "recap";
  shortcut: string;
}> = [
  {
    id: "overview",
    label: "Overview",
    subtitle: "Active presence preview and running applications.",
    icon: "overview",
    shortcut: "1",
  },
  {
    id: "applications",
    label: "Applications",
    subtitle: "Observed, installed, and explicitly shared applications.",
    icon: "apps",
    shortcut: "2",
  },
  {
    id: "settings",
    label: "Settings",
    subtitle: "Selection, Discord boundary, privacy, and compatibility.",
    icon: "settings",
    shortcut: "3",
  },
  {
    id: "diagnostics",
    label: "Diagnostics",
    subtitle: "Truthful runtime health, adapters, and redacted logs.",
    icon: "diagnostics",
    shortcut: "4",
  },
  {
    id: "recap",
    label: "Recap",
    subtitle: "Offline local activity totals by application and day.",
    icon: "recap",
    shortcut: "5",
  },
];

export function App() {
  return (
    <ToastProvider>
      <Shell />
    </ToastProvider>
  );
}

function Shell() {
  const signal = useSignal();
  if (signal.loading) return <LoadingShell />;
  if (!signal.state) {
    return <FatalShell error={signal.loadError} onRetry={() => void signal.refresh()} />;
  }
  return <ReadyShell signal={signal} />;
}

function ReadyShell({ signal }: { signal: ReturnType<typeof useSignal> }) {
  const { actions, saveStatus, saveError, devPreview } = signal;
  const state = signal.state as DashboardState;
  const ui = useUiModel(state, actions);
  const [view, setView] = useState<ViewId>("overview");
  const [settingsGroup, setSettingsGroup] = useState<SettingsGroup>("general");
  const [inspectId, setInspectId] = useState<string | null>(null);
  const [railCollapsed, setRailCollapsed] = useState(false);
  const [clearNotice, setClearNotice] = useState<ClearNotice | null>(null);
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [logsError, setLogsError] = useState<string | null>(null);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(null);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [updateDismissed, setUpdateDismissed] = useState(false);
  const passiveUpdateChecked = useRef(false);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const clearNoticeTimer = useRef<number | null>(null);
  const lastClearAck = useRef(-1);
  const lastClearNoop = useRef(-1);
  const activeClearRequestedAt = useRef<number | null>(null);
  const pendingUserClearAt = useRef<number | null>(null);
  const resumeSupersededClear = useRef(false);
  const catalogRequested = useRef(false);
  const toastId = useRef(1);
  const toastTimers = useRef<Set<number>>(new Set());

  const notify = useCallback(
    (tone: UiToastTone, message: string) => {
      const id = toastId.current++;
      setToasts((current) => [...current.slice(-2), { id, tone, message }]);
      const timer = window.setTimeout(() => {
        toastTimers.current.delete(timer);
        setToasts((current) => current.filter((item) => item.id !== id));
      }, 3000);
      toastTimers.current.add(timer);
    },
    [],
  );

  useEffect(
    () => () => {
      toastTimers.current.forEach((timer) => window.clearTimeout(timer));
      toastTimers.current.clear();
    },
    [],
  );

  const loadLogs = useCallback(async () => {
    try {
      const payload = await getLogs(300);
      setLogs(payload.entries);
      setLogsError(null);
    } catch (error) {
      setLogsError(error instanceof Error ? error.message : "Local logs are unavailable.");
    }
  }, []);

  const checkForUpdates = useCallback(async (force = false) => {
    setCheckingUpdates(true);
    try {
      const result = await commands.checkForUpdates(force);
      setUpdateResult(result);
      if (result.status === "updateAvailable") {
        setUpdateDismissed(false);
      }
    } catch {
      // Passive/manual update checks fail closed without disrupting the app.
    } finally {
      setCheckingUpdates(false);
    }
  }, []);

  useEffect(() => {
    if (passiveUpdateChecked.current) return;
    passiveUpdateChecked.current = true;
    if (state.config.checkForUpdates) {
      void checkForUpdates(false);
    }
  }, [checkForUpdates, state.config.checkForUpdates]);

  useEffect(() => {
    if (view === "diagnostics") void loadLogs();
  }, [view, loadLogs]);

  useEffect(() => {
    if (view !== "applications" || catalogRequested.current) return;
    catalogRequested.current = true;
    void ui.rescanCatalog(false);
  }, [view, ui]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (!event.altKey || event.ctrlKey || event.metaKey) return;
      const index = Number(event.key) - 1;
      if (index >= 0 && index < navigation.length) {
        event.preventDefault();
        setView(navigation[index].id);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    scrollRef.current?.scrollTo({ top: 0 });
    headingRef.current?.focus({ preventScroll: true });
  }, [view]);

  useEffect(() => {
    const connection = state.connection;
    if (connection.clearPending || connection.clearUnconfirmed) {
      if (!resumeSupersededClear.current && connection.clearRequestedAt !== null) {
        activeClearRequestedAt.current = Math.max(
          connection.clearRequestedAt,
          activeClearRequestedAt.current ?? connection.clearRequestedAt,
          pendingUserClearAt.current ?? connection.clearRequestedAt,
        );
      }
      setClearNotice(null);
    } else {
      const observedPending = activeClearRequestedAt.current !== null;
      // A fast no-op or ACK can arrive without a pending snapshot. The click
      // still provides a lower bound for accepting a terminal timestamp.
      const requestedAt = activeClearRequestedAt.current ?? pendingUserClearAt.current;
      if (requestedAt !== null) {
        const ackAt = connection.clearAckAt;
        const noopAt = connection.clearNoopAt;
        const currentAck = ackAt !== null && ackAt >= requestedAt && ackAt > lastClearAck.current;
        const currentNoop = noopAt !== null && noopAt >= requestedAt && noopAt > lastClearNoop.current;
        let settled = false;
        if (currentNoop && (!currentAck || noopAt >= ackAt)) {
          setClearNotice("empty");
          clearTimeoutNotice();
          settled = true;
        } else if (currentAck) {
          setClearNotice("cleared");
          clearTimeoutNotice();
          settled = true;
        } else if (observedPending) {
          setClearNotice(null);
        }
        if (settled || observedPending) {
          activeClearRequestedAt.current = null;
          pendingUserClearAt.current = null;
        }
      }
    }
    if (connection.clearAckAt !== null && connection.clearAckAt > lastClearAck.current) {
      lastClearAck.current = connection.clearAckAt;
    }
    if (connection.clearNoopAt !== null && connection.clearNoopAt > lastClearNoop.current) {
      lastClearNoop.current = connection.clearNoopAt;
    }
  }, [state.connection]);

  function clearTimeoutNotice() {
    if (clearNoticeTimer.current !== null) window.clearTimeout(clearNoticeTimer.current);
    clearNoticeTimer.current = window.setTimeout(() => {
      clearNoticeTimer.current = null;
      setClearNotice(null);
    }, 2800);
  }

  useEffect(
    () => () => {
      if (clearNoticeTimer.current !== null) window.clearTimeout(clearNoticeTimer.current);
    },
    [],
  );

  const paused = state.selection.mode === "paused";
  const live = state.connection.mode === "live";
  const clearPending = state.connection.clearPending;
  const clearUnconfirmed = state.connection.clearUnconfirmed;
  const clearBusy = !clearUnconfirmed && clearPending;
  const clearLabel = clearUnconfirmed
    ? "Retry clear"
    : clearBusy
      ? "Clearing…"
      : clearNotice === "cleared"
        ? "Cleared"
        : "Clear";
  const clearStatus = clearUnconfirmed
    ? "Clear unconfirmed — retry"
    : clearBusy
      ? "Clearing activity…"
      : clearNotice === "cleared"
        ? "Activity cleared"
        : clearNotice === "empty"
          ? "No published activity to clear"
          : "";
  const meta = navigation.find((item) => item.id === view) ?? navigation[0];
  const statusPill = devPreview ? (
    <StatusPill tone="warn" dot>
      Browser simulation
    </StatusPill>
  ) : live ? (
    paused ? (
      <StatusPill tone="warn" dot>
        Paused · Live armed
      </StatusPill>
    ) : state.connection.state === "ready" ? (
      <StatusPill tone="accent" dot>
        Live · Connected
      </StatusPill>
    ) : state.connection.state === "error" || state.connection.state === "backoff" ? (
      <StatusPill tone="danger" dot>
        Live · Needs attention
      </StatusPill>
    ) : (
      <StatusPill tone="warn" dot>
        Live · Connecting
      </StatusPill>
    )
  ) : paused ? (
    <StatusPill tone="warn" dot>
      Paused · Preview only
    </StatusPill>
  ) : state.connection.state === "error" ? (
    <StatusPill tone="danger" dot>
      Preview needs attention
    </StatusPill>
  ) : state.environment.livePublicationAvailable ? (
    <StatusPill tone="warn" dot>
      Live capable · inactive
    </StatusPill>
  ) : (
    <StatusPill tone="warn" dot>
      Preview only · Offline
    </StatusPill>
  );

  const requestClear = async () => {
    if (clearBusy) return;
    setClearNotice(null);
    const clickedAt = Date.now();
    resumeSupersededClear.current = false;
    pendingUserClearAt.current = clickedAt;
    activeClearRequestedAt.current = null;
    const result = await actions.clearActivity();
    if (!result && pendingUserClearAt.current === clickedAt) {
      pendingUserClearAt.current = null;
    }
  };

  const resume = () => {
    activeClearRequestedAt.current = null;
    pendingUserClearAt.current = null;
    resumeSupersededClear.current = true;
    setClearNotice(null);
    void actions.resume();
  };

  const openSettings = (group?: SettingsGroup) => {
    if (group) setSettingsGroup(group);
    setView("settings");
  };
  const openApplications = (profileId?: string) => {
    if (profileId) setInspectId(profileId);
    setView("applications");
  };

  return (
    <div
      className={`app-shell density-${state.config.appearance.density} ${
        state.config.appearance.motion === "reduced" ? "motion-reduced" : ""
      } ${railCollapsed ? "is-rail-collapsed" : ""}`.trim()}
    >
      <a className="skip-link" href="#main-workspace">
        Skip to workspace
      </a>

      <aside className="nav-rail" aria-label="SIGNAL navigation">
        <div className="rail-brand">
          <div className="rail-brand-id">
            <BrandMark size={26} className="rail-brand-mark" />
            <div className="rail-brand-copy">
              <span className="rail-brand-name">SIGNAL</span>
              <span className="rail-brand-sub">v{state.environment.version}</span>
            </div>
          </div>
          <button
            type="button"
            className="rail-collapse-btn"
            aria-label={railCollapsed ? "Expand sidebar" : "Collapse sidebar"}
            title={railCollapsed ? "Expand sidebar" : "Collapse sidebar"}
            onClick={() => setRailCollapsed((value) => !value)}
          >
            <Icon name="sidebar" size={14} />
          </button>
        </div>

        <nav className="rail-nav" aria-label="Primary">
          {navigation.map((item) => {
            const active = view === item.id;
            const count =
              item.id === "overview"
                ? state.presence
                  ? 1
                  : 0
                : item.id === "applications"
                  ? ui.runningApps.length
                  : 0;
            return (
              <button
                key={item.id}
                type="button"
                className={`rail-nav-btn ${active ? "is-active" : ""}`.trim()}
                aria-current={active ? "page" : undefined}
                title={`${item.label} (Alt+${item.shortcut})`}
                onClick={() => setView(item.id)}
              >
                <span className="rail-nav-icon">
                  <Icon name={item.icon} size={16} />
                </span>
                <span className="rail-nav-label">{item.label}</span>
                {count > 0 ? (
                  <span
                    className={`rail-nav-count ${item.id === "applications" ? "is-accent" : ""}`.trim()}
                    aria-hidden="true"
                  >
                    {count}
                  </span>
                ) : null}
              </button>
            );
          })}
        </nav>

        <div className="rail-spacer" />
        <div className="rail-footer">
          <p className="rail-version rail-foot-label">v{state.environment.version}</p>
        </div>
      </aside>

      <main className={`workspace view-${view}`} id="main-workspace" tabIndex={-1}>
        <header className="topbar">
          <div className="topbar-inner">
            <div className="topbar-title-wrap">
              <h1 ref={headingRef} tabIndex={-1} className="topbar-title">
                {meta.label}
              </h1>
              <p className="topbar-subtitle">{meta.subtitle}</p>
            </div>

            <div className="topbar-actions">
              {updateResult?.status === "updateAvailable" &&
              updateResult.releaseUrl &&
              !updateDismissed ? (
                <div className="update-pill" role="status">
                  <a
                    href={updateResult.releaseUrl}
                    target="_blank"
                    rel="noreferrer"
                    className="update-pill-link"
                    title={`Open SIGNAL v${updateResult.latestVersion ?? ""} release on GitHub`}
                  >
                    Update v{updateResult.latestVersion}
                  </a>
                  <button
                    type="button"
                    className="update-pill-dismiss"
                    aria-label="Dismiss update notice"
                    onClick={() => setUpdateDismissed(true)}
                  >
                    <Icon name="close" size={12} />
                  </button>
                </div>
              ) : null}
              <SaveChip status={saveStatus} error={saveError} />
              {statusPill}
              <Button
                variant={paused ? "primary" : "secondary"}
                size="sm"
                icon={paused ? "play" : "pause"}
                onClick={paused ? resume : () => void actions.pause()}
                title={paused ? "Resume presence" : "Pause presence"}
              >
                {paused ? "Resume" : "Pause"}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                icon="clear"
                onClick={() => void requestClear()}
                disabled={clearBusy}
                ariaBusy={clearBusy}
                title="Clear SIGNAL's own Discord activity and pause"
              >
                {clearLabel}
              </Button>
              <span className="sr-only" role="status">
                {clearStatus}
              </span>
            </div>
          </div>
        </header>

        <div className="workspace-scroll" ref={scrollRef}>
          <div className="workspace-inner">
            {devPreview ? (
              <div className="sim-notice" role="note">
                <Icon name="info" size={14} />
                <span>
                  Browser UI simulation — the sample backend is test-only. This is
                  not Windows discovery and not Discord.
                </span>
              </div>
            ) : null}

            {state.configIssues.length > 0 ? (
              <div className="inline-alert" role="status">
                <span>
                  {state.configIssues[0].message}
                  {state.configIssues.length > 1
                    ? ` · ${state.configIssues.length - 1} more note(s)`
                    : ""}
                </span>
              </div>
            ) : null}

            {state.connection.state === "error" && state.connection.lastError ? (
              <div className="inline-alert is-danger" role="alert">
                <span>{state.connection.lastError}</span>
              </div>
            ) : null}

            {view === "overview" ? (
              <Overview
                presence={state.presence}
                connection={state.connection}
                settings={ui.settings}
                rules={ui.rules}
                runningApps={ui.runningApps}
                trace={ui.trace}
                onSetMode={(mode) => void actions.setMode(mode)}
                onPin={(id) => void actions.pin(id)}
                onResume={resume}
                onEditApp={(id) => openApplications(id)}
                onConfigureRunning={(app) => {
                  const rule = ui.addUniversalRule(app);
                  setInspectId(rule.id);
                  setView("applications");
                }}
                onOpenApplications={() => openApplications()}
                onOpenSettings={openSettings}
                onMuteObservedApp={(key) => void ui.muteObservedApp(key)}
                onUnmuteObservedApp={(key) => void ui.unmuteObservedApp(key)}
              />
            ) : null}

            {view === "applications" ? (
              <Applications
                connection={state.connection}
                settings={ui.settings}
                rules={ui.rules}
                runningApps={ui.runningApps}
                catalog={ui.catalog}
                catalogScanning={ui.catalogScanning}
                catalogPartial={ui.catalogRaw?.partial ?? false}
                catalogError={ui.catalogError}
                trace={ui.trace}
                initialRuleId={inspectId}
                onClearInitialRule={() => setInspectId(null)}
                onToggleEnabled={ui.toggleRuleEnabled}
                onSetAutomaticExclusion={async (key, excluded) =>
                  Boolean(await actions.setAutomaticExclusion(key, excluded))
                }
                onSaveRule={(rule) => ui.saveRule(rule)}
                onSaveNewRule={(rule) => ui.saveRule(rule)}
                onResetRule={(id) => void ui.resetRule(id)}
                onAddAppRule={(source) =>
                  ui.addUniversalRule({ ...source, company: source.company || null })
                }
                onCreateCustomRule={ui.createCustomRule}
                onDeleteRule={(id) => void ui.deleteRule(id)}
                onPin={(id) => void actions.pin(id)}
                onMuteObservedApp={(key) => void ui.muteObservedApp(key)}
                onUnmuteObservedApp={(key) => void ui.unmuteObservedApp(key)}
                onMoveProfilePriority={(id, direction) => void ui.moveRulePriority(id, direction)}
                onRescanCatalog={() => void ui.rescanCatalog(true)}
              />
            ) : null}

            {view === "settings" ? (
              <Settings
                group={settingsGroup}
                settings={ui.settings}
                rules={ui.rules}
                amwinDetected={state.environment.amwinDetected}
                appVersion={state.environment.version}
                updateResult={updateResult}
                checkingUpdates={checkingUpdates}
                onCheckForUpdates={(force) => void checkForUpdates(force)}
                onSelectGroup={setSettingsGroup}
                onSetApprovedAppAutomation={async (enabled) =>
                  Boolean(await actions.setApprovedAppAutomation(enabled))
                }
                onSetBackgroundPreview={async (preference, enabled) =>
                  Boolean(await actions.setBackgroundPreview(preference, enabled))
                }
                onSetStartup={async (enabled) =>
                  Boolean(await actions.setStartup(enabled))
                }
                onUpdateSettings={(mutate, toast) => {
                  void ui.updateSettings(mutate, toast);
                }}
                onPin={(id) => void actions.pin(id)}
                onActivateLive={() => void ui.activateLive()}
                onGrantLiveConsent={() => void ui.grantConsent()}
                onRevokeLiveConsent={() => void ui.revokeConsent()}
                onOpenPortal={() => void actions.openPortal()}
                onOpenBridgeFolder={() => void actions.openBridgeFolder()}
                onOpenDiagnostics={() => setView("diagnostics")}
                onQuit={() => {
                  void commands.quit().then(() => {
                    if (devPreview) notify("default", "Quit simulated in browser preview");
                  }).catch(() => notify("warn", "Could not request SIGNAL to quit"));
                }}
                onNotify={(tone, message) => notify(tone, message)}
              />
            ) : null}

            {view === "diagnostics" ? (
              <Diagnostics
                state={state}
                settings={ui.settings}
                rules={ui.rules}
                runningApps={ui.runningApps}
                logs={logs}
                logsError={logsError}
                amwinDetected={state.environment.amwinDetected}
                onOpenAdvancedSettings={() => openSettings("advanced")}
                onNotify={(tone, message) => notify(tone, message)}
                onRefreshLogs={() => void loadLogs()}
                onOpenLogFolder={() => void actions.openLogFolder()}
                onReconnect={() => void actions.reconnect()}
              />
            ) : null}

            {view === "recap" ? (
              <Recap onNotify={(tone, message) => notify(tone, message)} />
            ) : null}
          </div>
        </div>
      </main>

      <ToastRegion toasts={toasts} />
      <Onboarding
        open={!state.config.experience.onboardingCompleted}
        liveCapable={state.environment.livePublicationAvailable}
        onDismiss={() => void actions.completeOnboarding()}
        onOpenApplications={() => {
          void actions.completeOnboarding();
          setView("applications");
        }}
      />
    </div>
  );
}

type UiToastTone = "default" | "accent" | "warn" | "danger";

function SaveChip({ status, error }: { status: SaveStatus; error: string | null }) {
  if (status === "idle") return null;
  return (
    <span
      className={`save-chip ${status === "error" ? "is-error" : ""}`.trim()}
      role="status"
      title={status === "error" && error ? error : undefined}
    >
      {status === "saved" ? <Icon name="check" size={12} /> : null}
      {status === "error" ? <Icon name="alert" size={12} /> : null}
      <span>{status === "saving" ? "Saving…" : status === "saved" ? "Saved" : "Save failed"}</span>
    </span>
  );
}

function LoadingShell() {
  return (
    <div className="app-shell density-compact">
      <aside className="nav-rail" aria-hidden="true">
        <div className="rail-brand">
          <BrandMark size={26} />
          <div className="rail-brand-copy">
            <span className="rail-brand-name">SIGNAL</span>
            <span className="rail-brand-sub" aria-hidden="true">&nbsp;</span>
          </div>
        </div>
      </aside>
      <main className="workspace view-overview" aria-busy="true">
        <header className="topbar">
          <div className="topbar-inner">
            <h1 className="topbar-title">Starting locally</h1>
          </div>
        </header>
        <div className="workspace-scroll">
          <div className="workspace-inner">
            <div className="panel">
              <div className="skeleton-block" style={{ width: "48%" }} />
              <div className="skeleton-block skeleton-hero" />
              <p className="panel-desc">Connecting the dashboard to the native engine…</p>
            </div>
          </div>
        </div>
      </main>
    </div>
  );
}

function FatalShell({ error, onRetry }: { error: string | null; onRetry: () => void }) {
  return (
    <div className="fatal-shell">
      <div className="panel fatal-panel">
        <StatusPill tone="danger">Native runtime unavailable</StatusPill>
        <h1>SIGNAL could not reach its native runtime</h1>
        <p>{error ?? "The dashboard loaded without a dashboard state."}</p>
        <Button variant="primary" size="sm" icon="refresh" onClick={onRetry}>
          Retry
        </Button>
      </div>
    </div>
  );
}
