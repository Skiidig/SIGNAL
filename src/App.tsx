import { useCallback, useEffect, useRef, useState } from "react";
import { useSignal, type SaveStatus } from "./state/useSignal";
import { ToastProvider, Button } from "./components/ui";
import { Icon, type IconName } from "./components/Icon";
import { BrandMark } from "./components/BrandMark";
import { Overview } from "./views/Overview";
import { Agents } from "./views/Agents";
import { Settings } from "./views/Settings";
import type { SettingsTab, View } from "./lib/ui";

type ClearNotice = "cleared" | "empty";

const navigation: Array<{
  id: View;
  label: string;
  icon: IconName;
  title: string;
  subtitle: string;
  shortcut: string;
}> = [
  {
    id: "overview",
    label: "Overview",
    icon: "overview",
    title: "Overview",
    subtitle: "Your current presence at a glance.",
    shortcut: "1",
  },
  {
    id: "agents",
    label: "Agents",
    icon: "apps",
    title: "Agents",
    subtitle: "Detected apps, priorities, and presence details.",
    shortcut: "2",
  },
  {
    id: "settings",
    label: "Settings",
    icon: "settings",
    title: "Settings",
    subtitle: "Connection, privacy, behavior, and diagnostics.",
    shortcut: "3",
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
  const { state, loading, loadError, saveStatus, saveError, devPreview, refresh, actions } =
    useSignal();
  const [view, setView] = useState<View>("overview");
  const [selectedAgentId, setSelectedAgentId] = useState<string | undefined>(undefined);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("connection");
  const [clearNotice, setClearNotice] = useState<ClearNotice | null>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const clearNoticeTimer = useRef<number | null>(null);
  const lastClearAck = useRef<number>(-1);
  const lastClearNoop = useRef<number>(-1);
  const sawClearPending = useRef(false);
  const clearPending = state?.connection.clearPending ?? false;
  const clearUnconfirmed = state?.connection.clearUnconfirmed ?? false;
  const clearAckAt = state?.connection.clearAckAt ?? null;
  const clearNoopAt = state?.connection.clearNoopAt ?? null;
  // The backend's clear request is the single source of truth. A timestamp is
  // not a request: when Resume supersedes a pending clear, the request is gone
  // and both Clear controls must become usable again even though the old
  // timestamp remains in the diagnostic history.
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

  const showClearNotice = useCallback((notice: ClearNotice) => {
    setClearNotice(notice);
    if (clearNoticeTimer.current !== null) {
      window.clearTimeout(clearNoticeTimer.current);
    }
    clearNoticeTimer.current = window.setTimeout(() => {
      clearNoticeTimer.current = null;
      setClearNotice((current) => (current === notice ? null : current));
    }, 2600);
  }, []);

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
    contentRef.current?.scrollTo({ top: 0 });
    headingRef.current?.focus({ preventScroll: true });
  }, [view]);

  useEffect(() => {
    if (clearPending) sawClearPending.current = true;
  }, [clearPending]);

  useEffect(() => {
    // A historical acknowledgement from an earlier session is not a success
    // notice for the current clear. Only a clear that was observed pending may
    // produce a "Cleared" or "No published activity" notice.
    if (
      clearAckAt !== null &&
      clearAckAt > lastClearAck.current &&
      sawClearPending.current
    ) {
      showClearNotice("cleared");
      sawClearPending.current = false;
    } else if (
      clearNoopAt !== null &&
      clearNoopAt > lastClearNoop.current &&
      sawClearPending.current
    ) {
      showClearNotice("empty");
      sawClearPending.current = false;
    }
    if (clearAckAt !== null) lastClearAck.current = clearAckAt;
    if (clearNoopAt !== null) lastClearNoop.current = clearNoopAt;
  }, [clearAckAt, clearNoopAt, showClearNotice]);

  useEffect(
    () => () => {
      if (clearNoticeTimer.current !== null) {
        window.clearTimeout(clearNoticeTimer.current);
        clearNoticeTimer.current = null;
      }
    },
    [],
  );

  const requestClear = async () => {
    if (clearBusy) return;
    setClearNotice(null);
    sawClearPending.current = true;
    // The backend records the request timestamp; success is only derived from
    // a matching acknowledgement or explicit no-op later.
    await actions.clearActivity();
  };

  const openSettings = (tab?: SettingsTab) => {
    if (tab) setSettingsTab(tab);
    setView("settings");
  };

  if (loading) {
    return <LoadingShell />;
  }

  if (!state || loadError) {
    return (
      <div className="fatal-shell">
        <div className="fatal-mark">
          <Icon name="alert" size={22} />
        </div>
        <h1>SIGNAL could not reach its native runtime</h1>
        <p>
          {loadError ??
            "The dashboard loaded without a dashboard state. Restart SIGNAL from the desktop app."}
        </p>
        <div className="fatal-actions">
          <Button variant="primary" icon="refresh" onClick={() => void refresh()}>
            Retry
          </Button>
        </div>
        <p className="fatal-note">
          In a browser preview, run <code>npm run dev</code>. The sample backend is development
          only and never talks to Discord.
        </p>
      </div>
    );
  }

  const paused = state.selection.mode === "paused";
  const runningCount = state.detected.filter((app) => app.running).length;
  const presenceCount = state.presence ? 1 : 0;
  const statusLabel = paused
    ? "Paused"
    : state.selection.idle
      ? "Idle"
      : state.connection.state === "error"
        ? "Error"
        : state.connection.mode === "mock"
          ? "Preview mode"
          : state.connection.state === "ready"
            ? "Connected"
            : "Connecting";
  const statusTone = paused
    ? "is-warn"
    : state.selection.idle
      ? "is-idle"
      : state.connection.state === "error"
        ? "is-error"
        : state.connection.mode === "mock"
          ? "is-preview"
          : state.connection.state === "ready"
            ? "is-ready"
            : "is-warn";

  return (
    <div className={`app-shell density-${state.config.appearance.density} motion-${state.config.appearance.motion}`}>
      <a className="skip-link" href="#main-content">
        Skip to content
      </a>
      <aside className="rail" aria-label="SIGNAL">
        <div className="brand">
          <BrandMark size={32} className="brand-mark" />
          <div className="brand-copy">
            <span className="brand-name">SIGNAL</span>
            <span className="brand-sub">Discord presence</span>
          </div>
        </div>

        <nav className="rail-nav" aria-label="Primary">
          {navigation.map((item) => {
            const count =
              item.id === "overview" ? presenceCount : item.id === "agents" ? runningCount : 0;
            return (
              <button
                key={item.id}
                type="button"
                className={`nav-btn ${view === item.id ? "is-active" : ""}`.trim()}
                aria-current={view === item.id ? "page" : undefined}
                onClick={() => setView(item.id)}
                title={`${item.label} (Alt+${item.shortcut})`}
              >
                <span className="nav-icon">
                  <Icon name={item.icon} size={16} />
                </span>
                <span className="nav-label">{item.label}</span>
                {count > 0 ? (
                  <span
                    className={`nav-count ${item.id === "agents" ? "is-accent" : ""}`.trim()}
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

        <div className="rail-status" aria-label="Runtime status">
          <div className="rail-status-line">
            <span className={`status-dot ${statusTone}`} aria-hidden="true" />
            <span className="rail-status-text">{statusLabel}</span>
          </div>
          <p className="rail-foot">v{state.environment.version}</p>
        </div>
      </aside>

      <main className="main-pane" id="main-content" tabIndex={-1}>
        <header className="page-head">
          <div className="page-head-titles">
            <h1 ref={headingRef} tabIndex={-1}>
              {meta.title}
            </h1>
            <p>{meta.subtitle}</p>
          </div>
          <div className="page-head-actions">
            <SaveIndicator status={saveStatus} error={saveError} />
            {saveStatus !== "idle" ? <span className="page-head-divider" aria-hidden="true" /> : null}
            <Button
              variant={paused ? "primary" : "secondary"}
              size="sm"
              icon={paused ? "play" : "pause"}
              className="presence-action"
              ariaLabel={paused ? "Resume" : "Pause"}
              title={paused ? "Resume presence" : "Pause presence"}
              onClick={() => (paused ? void actions.resume() : void actions.pause())}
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
              title="Clear SIGNAL's own Discord activity and pause publishing"
            >
              {clearLabel}
            </Button>
            <span className="sr-only" role="status">
              {clearStatus}
            </span>
          </div>
        </header>

        {devPreview ? (
          <div className="notice-banner dev-banner" role="status">
            <span className="notice-dot" aria-hidden="true" />
            <span className="notice-copy">
              Development preview · sample data from the browser mock backend. Not Windows detection, not Discord.
            </span>
            {!state.config.discord.appId ? (
              <Button
                variant="ghost"
                size="sm"
                trailingIcon="arrowRight"
                onClick={() => openSettings("connection")}
              >
                Connect Discord
              </Button>
            ) : null}
          </div>
        ) : state.connection.mode === "mock" ? (
          <div className="notice-banner preview-banner" role="status">
            <span className="notice-dot" aria-hidden="true" />
            <span className="notice-copy">
              Preview mode is on — your status is saved locally and not sent to Discord yet.
            </span>
            <Button
              variant="ghost"
              size="sm"
              trailingIcon="arrowRight"
              onClick={() => openSettings("connection")}
            >
              Connect Discord
            </Button>
          </div>
        ) : null}

        {state.connection.mode === "live" && state.connection.state !== "ready" ? (
          <div
            className={`notice-banner connection-banner ${
              state.connection.state === "error" ? "is-bad" : ""
            }`.trim()}
            role="status"
          >
            <Icon name="alert" size={15} />
            <span className="notice-copy">
              {!state.config.discord.appId
                ? "A Discord application ID is required before SIGNAL can publish."
                : state.connection.lastError
                  ? state.connection.lastError
                  : "Discord is not connected. SIGNAL will keep retrying with a bounded backoff."}
            </span>
            {!state.config.discord.appId ? (
              <Button
                variant="ghost"
                size="sm"
                trailingIcon="arrowRight"
                onClick={() => openSettings("connection")}
              >
                Set up
              </Button>
            ) : (
              <Button variant="ghost" size="sm" icon="refresh" onClick={() => void actions.reconnect()}>
                Reconnect
              </Button>
            )}
          </div>
        ) : null}

        {state.configIssues.length > 0 ? (
          <div className="notice-banner config-banner" role="status">
            <Icon name="alert" size={15} />
            <span className="notice-copy">
              {state.configIssues[0].message}
              {state.configIssues.length > 1
                ? ` · ${state.configIssues.length - 1} more note(s)`
                : ""}
            </span>
          </div>
        ) : null}

        <div className="content-scroll" ref={contentRef}>
          {view === "overview" ? (
            <Overview
              state={state}
              actions={actions}
              onOpenAgent={(id) => {
                setSelectedAgentId(id);
                setView("agents");
              }}
              onOpenSettings={openSettings}
            />
          ) : null}
          {view === "agents" ? (
            <Agents
              state={state}
              actions={actions}
              initialSelectedId={selectedAgentId}
            />
          ) : null}
          {view === "settings" ? (
            <Settings
              state={state}
              actions={actions}
              initialTab={settingsTab}
            />
          ) : null}
        </div>
      </main>
    </div>
  );
}

function SaveIndicator({ status, error }: { status: SaveStatus; error: string | null }) {
  if (status === "idle") {
    return <span className="save-indicator is-idle" aria-hidden="true" />;
  }
  const label =
    status === "saving" ? "Saving…" : status === "saved" ? "Saved" : "Save failed";
  return (
    <span
      className={`save-indicator save-${status}`}
      role="status"
      title={status === "error" && error ? error : undefined}
    >
      {status === "saved" ? <Icon name="check" size={13} /> : null}
      {status === "error" ? <Icon name="alert" size={13} /> : null}
      <span>{label}</span>
    </span>
  );
}

function LoadingShell() {
  return (
    <div className="app-shell density-compact motion-system">
      <aside className="rail" aria-hidden="true">
        <div className="brand">
          <BrandMark size={32} className="brand-mark" />
          <div className="brand-copy">
            <span className="brand-name">SIGNAL</span>
            <span className="brand-sub">Discord presence</span>
          </div>
        </div>
        <div className="skeleton-nav">
          {[0, 1, 2].map((item) => (
            <span key={item} className="skeleton skeleton-line" />
          ))}
        </div>
      </aside>
      <main className="main-pane" aria-busy="true">
        <span className="sr-only" role="status">
          Loading SIGNAL
        </span>
        <header className="page-head">
          <div className="page-head-titles">
            <h1>Starting locally</h1>
            <p>Connecting the dashboard to the native engine…</p>
          </div>
        </header>
        <div className="content-scroll">
          <div className="loading-grid">
            <div className="skeleton skeleton-hero" />
            {[0, 1, 2].map((item) => (
              <div key={item} className="skeleton skeleton-row" />
            ))}
          </div>
        </div>
      </main>
    </div>
  );
}
