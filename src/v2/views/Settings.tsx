import {
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import type { AutoShowMode, SelectionMode, UpdateCheckResult } from "../../lib/types";
import { DEFAULT_DISCORD_APPLICATION_ID } from "../../lib/types";
import { AUTO_SHOW_MANUAL_HINT, AUTO_SHOW_SMART_HINT } from "../autoShow";
import type { SettingsGroup, UiRule, UiSettings } from "../types";
import {
  Button,
  Disclosure,
  NumberField,
  Segmented,
  SwitchRow,
  TextField,
} from "../Primitives";
import "../../styles/settings-wave3.css";

const tabs = [
  { id: "general", label: "General" },
  { id: "discord", label: "Discord" },
  { id: "privacy", label: "Privacy" },
] as const;

type TabId = (typeof tabs)[number]["id"];

function normalizeGroup(group: SettingsGroup): TabId {
  if (group === "discord") return "discord";
  if (group === "privacy") return "privacy";
  return "general";
}

export function SettingsView({
  group,
  settings,
  rules,
  appVersion,
  updateResult,
  checkingUpdates,
  onCheckForUpdates,
  onOpenRelease,
  onSelectGroup,
  onSetStartup,
  onUpdateSettings,
  onPin,
  onActivateLive,
  onSetLiveConsent,
  onOpenTarget,
  onOpenDiagnostics,
  onQuit,
  onNotify,
}: {
  group: SettingsGroup;
  settings: UiSettings;
  rules: UiRule[];
  appVersion?: string;
  updateResult?: UpdateCheckResult | null;
  checkingUpdates?: boolean;
  onCheckForUpdates?: (force: boolean) => void;
  onOpenRelease?: (url: string) => void;
  onSelectGroup: (next: SettingsGroup) => void;
  onSetStartup: (enabled: boolean) => Promise<boolean>;
  onUpdateSettings: (mutate: (draft: UiSettings) => void, toast?: string) => void;
  onPin: (profileId: string | null) => void;
  onActivateLive: () => void;
  onSetLiveConsent: (granted: boolean) => void;
  onOpenTarget: (target: "portal" | "bridge" | "logs") => void;
  onOpenDiagnostics: () => void;
  onQuit: () => void;
  onNotify: (tone: "default" | "accent" | "warn", msg: string) => void;
}) {
  const [appIdInput, setAppIdInput] = useState(settings.discordAppId ?? "");
  const [savingStartup, setSavingStartup] = useState(false);
  const [appIdError, setAppIdError] = useState<string | null>(null);
  const [artworkDraft, setArtworkDraft] = useState(() => ({ ...settings.neutralArtwork }));
  const artworkTimer = useRef<number | null>(null);
  const artworkPending = useRef<typeof settings.neutralArtwork | null>(null);
  const onUpdateSettingsRef = useRef(onUpdateSettings);
  useEffect(() => {
    onUpdateSettingsRef.current = onUpdateSettings;
  }, [onUpdateSettings]);
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const settingsId = useId();
  const panelId = `${settingsId}-panel`;
  const activeTab = normalizeGroup(group);

  const pinnableRules = rules.filter((rule) => rule.enabled);
  const unavailablePin =
    settings.pinnedProfileId &&
    !pinnableRules.some((rule) => rule.id === settings.pinnedProfileId);

  useEffect(() => {
    setAppIdInput(settings.discordAppId ?? "");
  }, [settings.discordAppId]);

  // Flush any debounced artwork edit immediately (used on blur and unmount)
  // instead of dropping it with the timer.
  const flushArtwork = () => {
    if (artworkTimer.current !== null) {
      window.clearTimeout(artworkTimer.current);
      artworkTimer.current = null;
    }
    const pending = artworkPending.current;
    if (pending === null) return;
    artworkPending.current = null;
    onUpdateSettingsRef.current((draft) => {
      draft.neutralArtwork = pending;
    }, "Fallback artwork saved");
  };

  // Sync the draft on the primitive artwork fields, never on object identity:
  // `signal:state` live ticks deliver a fresh `neutralArtwork` object every
  // tick, and identity-keyed sync used to reset the draft mid-typing while a
  // debounce was still pending. A pending edit also wins over stale ticks.
  const { largeImage, largeText, smallImage, smallText } = settings.neutralArtwork;
  useEffect(() => {
    if (artworkPending.current !== null) return;
    setArtworkDraft({ largeImage, largeText, smallImage, smallText });
  }, [largeImage, largeText, smallImage, smallText]);

  useEffect(
    () => () => {
      flushArtwork();
    },
    // flushArtwork only touches refs, so the mount-time closure stays correct.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );

  const updateArtwork = (patch: Partial<typeof artworkDraft>) => {
    const next = { ...artworkDraft, ...patch };
    setArtworkDraft(next);
    artworkPending.current = next;
    if (artworkTimer.current !== null) window.clearTimeout(artworkTimer.current);
    artworkTimer.current = window.setTimeout(flushArtwork, 320);
  };

  const onTabKeyDown = (e: ReactKeyboardEvent<HTMLButtonElement>, index: number) => {
    let next: number | null = null;
    if (e.key === "ArrowDown" || e.key === "ArrowRight") next = (index + 1) % tabs.length;
    if (e.key === "ArrowUp" || e.key === "ArrowLeft")
      next = (index - 1 + tabs.length) % tabs.length;
    if (e.key === "Home") next = 0;
    if (e.key === "End") next = tabs.length - 1;
    if (next !== null) {
      e.preventDefault();
      onSelectGroup(tabs[next].id);
      tabRefs.current[next]?.focus();
    }
  };

  const saveAppId = () => {
    const trimmed = appIdInput.trim();
    if (trimmed && !/^\d{17,20}$/.test(trimmed)) {
      setAppIdError("Enter the 17–20 digit public application ID from the Discord Developer Portal.");
      return;
    }
    setAppIdError(null);
    onUpdateSettings(
      (d) => {
        d.discordAppId = trimmed || null;
      },
      trimmed ? "Public application ID saved locally" : "Using built-in SIGNAL Application ID",
    );
  };

  const resetAppIdToBuiltin = () => {
    setAppIdInput("");
    setAppIdError(null);
    onUpdateSettings((d) => {
      d.discordAppId = null;
    }, "Using built-in SIGNAL Application ID");
  };

  const discordStatus = !settings.livePublicationAvailable
    ? {
        label: "Preview only",
        dot: "is-off",
        line: "",
        description: "Live Discord is not available in this build.",
      }
    : settings.discordMode === "live"
        ? {
            label: "Live · On for this session",
            dot: "is-live",
            line: "is-live",
            description: settings.liveConsentGranted
              ? "Live Discord is on for this session. Auto-connect is saved for later launches."
              : "Live Discord is on for this session. Auto-connect is off; quitting returns SIGNAL to the local preview.",
          }
        : settings.competingPublisherDetected ||
            settings.automaticConnectionIntent === "withheld"
          ? {
              label: "Live · Paused for now",
              dot: "is-warn",
              line: "is-warn",
              description:
                "Another copy of SIGNAL is controlling the Discord connection, so live and auto-connect are paused.",
            }
          : {
              label: "Live · Off",
              dot: "is-off",
              line: "",
              description: "Live Discord stays off until you turn it on for this session.",
            };

  const canArmLive =
    settings.livePublicationAvailable && settings.selectionMode !== "paused";
  const showArmAction =
    settings.livePublicationAvailable && settings.discordMode !== "live";
  const armHint =
    settings.selectionMode === "paused"
      ? "Resume first from the top bar to go live."
      : "Going live opens a local Discord connection for this session only. Auto-connect stays off unless you turn it on below.";

  const autoConnectDisabled = !settings.livePublicationAvailable;
  const autoConnectDescription = !settings.livePublicationAvailable
    ? "Unavailable in this build."
    : "Lets SIGNAL connect on a later launch when another copy of SIGNAL is not already connected.";

  const releaseUrl =
    updateResult?.status === "updateAvailable" ? updateResult.releaseUrl : null;
  const updateStatus = updateResult
    ? updateResult.status === "updateAvailable"
      ? {
          text: updateResult.latestVersion
            ? `Update available (v${updateResult.latestVersion})`
            : "Update available",
          dot: "is-active",
          line: "",
        }
      : updateResult.status === "upToDate"
        ? { text: "Up to date", dot: "is-idle", line: "" }
        : { text: "Update check unavailable", dot: "is-off", line: "" }
    : null;

  return (
    <div className="settings-layout">
      <nav className="settings-nav-vertical" role="tablist" aria-label="Settings groups">
        {tabs.map((item, idx) => (
          <button
            key={item.id}
            ref={(el) => {
              tabRefs.current[idx] = el;
            }}
            type="button"
            role="tab"
            id={`${settingsId}-${item.id}`}
            aria-controls={panelId}
            aria-selected={activeTab === item.id}
            tabIndex={activeTab === item.id ? 0 : -1}
            className={`settings-nav-btn ${activeTab === item.id ? "is-active" : ""}`.trim()}
            onClick={() => onSelectGroup(item.id)}
            onKeyDown={(e) => onTabKeyDown(e, idx)}
          >
            <span>{item.label}</span>
          </button>
        ))}
      </nav>

      <div
        className="panel"
        role="tabpanel"
        id={panelId}
        aria-labelledby={`${settingsId}-${activeTab}`}
      >
        {activeTab === "general" ? (
          <>
            <div className="panel-head">
              <div>
                <h2 className="panel-title">General</h2>
                <p className="panel-desc">
                  Activity selection, idle pause, startup, updates, and motion.
                </p>
              </div>
            </div>

            <section className="settings-section" aria-labelledby="settings-selection-heading">
              <div className="settings-section-head">
                <h3 id="settings-selection-heading" className="settings-section-title">
                  Selection
                </h3>
              </div>

              <div className="field field-full settings-mode-field">
                <span className="field-label">Selection mode</span>
                <Segmented<SelectionMode>
                  label="Selection mode"
                  value={settings.selectionMode}
                  options={[
                    { value: "foreground", label: "Auto" },
                    { value: "pinned", label: "Pinned" },
                    { value: "activeAgent", label: "Active agent" },
                    { value: "priority", label: "Priority" },
                  ]}
                  onChange={(mode) =>
                    onUpdateSettings((d) => {
                      d.selectionMode = mode;
                    })
                  }
                />
                {settings.selectionMode === "paused" ? (
                  <p className="field-hint">
                    Paused. Use Resume in the top bar to continue, then choose a mode here.
                  </p>
                ) : null}
              </div>

              <div className="field field-full settings-mode-field">
                <span className="field-label">Show apps</span>
                <Segmented<AutoShowMode>
                  label="Show apps"
                  value={settings.autoShowMode}
                  options={[
                    { value: "manual", label: "Manual" },
                    { value: "smart", label: "Smart Auto" },
                  ]}
                  onChange={(mode) =>
                    onUpdateSettings((d) => {
                      d.autoShowMode = mode;
                    })
                  }
                />
                <p className="field-hint">
                  {settings.autoShowMode === "smart"
                    ? AUTO_SHOW_SMART_HINT
                    : AUTO_SHOW_MANUAL_HINT}
                </p>
              </div>

              {settings.autoShowMode === "smart" ? (
                <SwitchRow
                  label="Include browsers in Smart Auto"
                  description="Browsers stay hidden in Smart Auto unless you turn this on or allow a specific browser in Applications."
                  checked={settings.smartAutoIncludeBrowsers}
                  onChange={(checked) =>
                    onUpdateSettings((d) => {
                      d.smartAutoIncludeBrowsers = checked;
                    })
                  }
                />
              ) : null}

              <div className="field settings-pin-field">
                <label className="field-label" htmlFor="settings-pinned-app">
                  Pinned application
                </label>
                <select
                  id="settings-pinned-app"
                  className="select"
                  disabled={settings.selectionMode !== "pinned"}
                  value={settings.pinnedProfileId ?? ""}
                  onChange={(e) => onPin(e.target.value || null)}
                >
                  <option value="">No pin</option>
                  {unavailablePin ? (
                    <option value={settings.pinnedProfileId ?? ""} disabled>
                      {rules.find((rule) => rule.id === settings.pinnedProfileId)?.displayName ??
                        "Pinned application"}{" "}
                      (unavailable)
                    </option>
                  ) : null}
                  {pinnableRules.map((rule) => (
                    <option key={rule.id} value={rule.id}>
                      {rule.displayName}
                    </option>
                  ))}
                </select>
                {settings.selectionMode !== "pinned" ? (
                  <p className="field-hint">
                    Switch to Pinned to choose which application stays selected.
                  </p>
                ) : null}
              </div>

              <Disclosure title="Selection behavior">
                <div className="settings-compact-field">
                  <NumberField
                    id="settings-debounce"
                    label="Switch settle time"
                    value={settings.switchDebounceMs}
                    min={250}
                    max={10000}
                    step={50}
                    suffix="ms"
                    hint="How long a newly focused application must stay focused before switching."
                    onChange={(v) =>
                      onUpdateSettings((d) => {
                        d.switchDebounceMs = v;
                      })
                    }
                  />
                </div>
                <SwitchRow
                  label="Priority fallback"
                  description="Use the highest-priority enabled app when nothing monitored is focused."
                  checked={settings.fallbackToPriority}
                  onChange={(checked) =>
                    onUpdateSettings((d) => {
                      d.fallbackToPriority = checked;
                    })
                  }
                />
              </Disclosure>
            </section>

            <section className="settings-section" aria-labelledby="settings-idle-heading">
              <div className="settings-section-head">
                <h3 id="settings-idle-heading" className="settings-section-title">
                  Idle
                </h3>
              </div>
              <SwitchRow
                label="Pause presence when idle"
                description="When on, SIGNAL pauses presence after this much system inactivity (AFK) and resumes automatically when you return. Uses Windows idle time only; never inspects application content."
                checked={settings.smartAfkEnabled}
                onChange={(checked) =>
                  onUpdateSettings((d) => {
                    d.smartAfkEnabled = checked;
                  })
                }
              />
              {settings.smartAfkEnabled ? (
                <div className="settings-subfield">
                  <NumberField
                    id="settings-idle-min"
                    label="Idle pause timeout"
                    value={settings.smartAfkTimeoutMinutes}
                    min={1}
                    max={240}
                    suffix="min"
                    onChange={(v) =>
                      onUpdateSettings((d) => {
                        d.smartAfkTimeoutMinutes = v;
                      })
                    }
                  />
                </div>
              ) : null}
            </section>

            <section className="settings-section" aria-labelledby="settings-startup-heading">
              <div className="settings-section-head">
                <h3 id="settings-startup-heading" className="settings-section-title">
                  Startup &amp; tray
                </h3>
              </div>
              <SwitchRow
                label="Start SIGNAL with Windows"
                description={
                  settings.startupChangeAllowed
                    ? "Writes an isolated HKCU Run entry for this profile. Existing SIGNAL startup entries are never changed."
                    : "Unavailable without a reusable LocalAppData profile. No Windows registry entry is written; existing SIGNAL startup entries are untouched."
                }
                checked={settings.startupEnabled}
                pending={savingStartup}
                disabled={!settings.startupChangeAllowed}
                onChange={async (enabled) => {
                  setSavingStartup(true);
                  try {
                    await onSetStartup(enabled);
                  } finally {
                    setSavingStartup(false);
                  }
                }}
              />
              {settings.startupChangeAllowed &&
              settings.startupEnabled !== settings.startupRegistered ? (
                <p className="field-hint">
                  Startup preference and the Windows registry entry differ. Toggle Start SIGNAL
                  with Windows to reconcile.
                </p>
              ) : null}
              <SwitchRow
                label="Close window to tray"
                description={
                  settings.trayAvailable
                    ? "Closing the dashboard keeps SIGNAL running in the tray."
                    : "Tray unavailable: the dashboard remains visible and closing the window quits SIGNAL."
                }
                checked={settings.closeToTray}
                disabled={!settings.trayAvailable}
                onChange={(checked) =>
                  onUpdateSettings((d) => {
                    d.closeToTray = checked;
                  })
                }
              />
              <SwitchRow
                label="Start minimised in tray"
                description={
                  settings.trayAvailable
                    ? "Open to the tray instead of showing the dashboard at launch."
                    : "Tray unavailable; SIGNAL cannot open minimized to the tray at launch."
                }
                checked={settings.startMinimized}
                disabled={!settings.trayAvailable}
                onChange={(checked) =>
                  onUpdateSettings((d) => {
                    d.startMinimized = checked;
                  })
                }
              />
            </section>

            <section className="settings-section" aria-labelledby="settings-updates-heading">
              <div className="settings-section-head">
                <h3 id="settings-updates-heading" className="settings-section-title">
                  Updates
                </h3>
              </div>
              <SwitchRow
                label="Check for updates automatically"
                description="Checks GitHub Releases on startup. No telemetry and no automatic downloads."
                checked={settings.checkForUpdates}
                onChange={(checked) =>
                  onUpdateSettings((d) => {
                    d.checkForUpdates = checked;
                  })
                }
              />
              <div className="update-row">
                <div className="update-row-meta">
                  <span className="settings-update-label">
                    SIGNAL {appVersion ? `v${appVersion}` : ""}
                  </span>
                  {updateStatus ? (
                    <span
                      className={`status-line ${updateStatus.line}`.trim()}
                      role="status"
                      aria-live="polite"
                    >
                      <span
                        className={`status-dot ${updateStatus.dot}`}
                        aria-hidden="true"
                      />
                      <span className="status-text">{updateStatus.text}</span>
                    </span>
                  ) : null}
                </div>
                <div className="update-row-actions">
                  {releaseUrl ? (
                    <Button
                      variant="primary"
                      size="sm"
                      onClick={() => onOpenRelease?.(releaseUrl)}
                      title="Open the GitHub release page in your default browser"
                    >
                      Open release
                    </Button>
                  ) : null}
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={checkingUpdates}
                    ariaBusy={Boolean(checkingUpdates)}
                    onClick={() => onCheckForUpdates?.(true)}
                  >
                    {checkingUpdates ? "Checking…" : "Check for updates"}
                  </Button>
                </div>
              </div>
            </section>

            <section className="settings-section" aria-label="Motion">
              <div className="settings-inline-row">
                <div className="settings-inline-copy">
                  <span className="field-label">Motion preference</span>
                  <span className="field-hint">
                    Reduced turns off interface transitions and animation.
                  </span>
                </div>
                <Segmented<"system" | "reduced">
                  label="Motion preference"
                  value={settings.reducedMotion ? "reduced" : "system"}
                  options={[
                    { value: "system", label: "Follow Windows" },
                    { value: "reduced", label: "Reduced" },
                  ]}
                  onChange={(motion) =>
                    onUpdateSettings((d) => {
                      d.reducedMotion = motion === "reduced";
                    })
                  }
                />
              </div>
            </section>

            <footer className="settings-footer">
              <div className="settings-footer-copy">
                <p className="settings-footer-title">Health &amp; logs</p>
                <p className="field-hint">
                  Review connection health, redacted logs, and troubleshooting details.
                </p>
              </div>
              <div className="settings-footer-actions">
                <Button
                  variant="secondary"
                  size="sm"
                  icon="diagnostics"
                  onClick={() => {
                    onNotify("default", "Opened Diagnostics");
                    onOpenDiagnostics();
                  }}
                >
                  View health &amp; logs in Diagnostics
                </Button>
                <Button variant="ghost" size="sm" onClick={onQuit}>
                  Quit SIGNAL
                </Button>
              </div>
            </footer>
          </>
        ) : null}

        {activeTab === "discord" ? (
          <>
            <div className="panel-head">
              <div>
                <h2 className="panel-title">Discord</h2>
                <p className="panel-desc">
                  Connection status, auto-connect, and how SIGNAL clears its own status.
                </p>
              </div>
            </div>

            <div className="settings-status-card">
              <span className={`status-line ${discordStatus.line}`.trim()}>
                <span
                  className={`status-dot ${discordStatus.dot}`}
                  aria-hidden="true"
                />
                <span className="status-text">{discordStatus.label}</span>
              </span>
              <p className="settings-status-meta">{discordStatus.description}</p>
              {showArmAction ? (
                <div className="settings-status-actions">
                  <Button
                    variant="secondary"
                    size="sm"
                    icon="play"
                    disabled={!canArmLive}
                    onClick={onActivateLive}
                  >
                    Go live for this session
                  </Button>
                  <p className="field-hint">{armHint}</p>
                </div>
              ) : null}
            </div>

            <div className="settings-section">
              <SwitchRow
                label="Auto-connect on launch"
                description={autoConnectDescription}
                checked={settings.liveConsentGranted}
                disabled={autoConnectDisabled}
                onChange={(checked) => onSetLiveConsent(checked)}
              />
              <SwitchRow
                label="Clear status on exit"
                description="Clears only SIGNAL's own Discord activity when SIGNAL exits. Other Rich Presence clients are untouched."
                checked={settings.clearOnExit}
                onChange={(checked) =>
                  onUpdateSettings((d) => {
                    d.clearOnExit = checked;
                  })
                }
              />
            </div>

            <Disclosure title="Advanced">
              <div className="settings-advanced-block">
                <h3 className="settings-section-title">Application identity</h3>
                <TextField
                  id="settings-discord-appid"
                  label="Public Application ID"
                  value={appIdInput}
                  placeholder={
                    settings.usingBuiltinDiscordAppId
                      ? "Built-in SIGNAL ID"
                      : "17–20 digit public application ID"
                  }
                  hint="Only the public ID is stored. SIGNAL never asks for Discord tokens or passwords."
                  error={appIdError}
                  mono
                  maxLength={20}
                  onChange={setAppIdInput}
                />
                <p className="field-hint" role="status">
                  {settings.usingBuiltinDiscordAppId
                    ? `Using built-in SIGNAL Application ID (${DEFAULT_DISCORD_APPLICATION_ID}). Live works out of the box — enter your own ID only to use a separate Discord application.`
                    : "Using your custom Application ID. Use “Use built-in SIGNAL ID” to return to the built-in default."}
                </p>
                <div className="settings-actions-row">
                  <Button variant="secondary" size="sm" onClick={saveAppId}>
                    Save App ID
                  </Button>
                  {settings.discordAppId ? (
                    <Button variant="ghost" size="sm" onClick={resetAppIdToBuiltin}>
                      Use built-in SIGNAL ID
                    </Button>
                  ) : null}
                  <Button
                    variant="ghost"
                    size="sm"
                    icon="external"
                    onClick={() => onOpenTarget("portal")}
                    disabled={!settings.livePublicationAvailable}
                  >
                    Developer Portal
                  </Button>
                </div>
                <p className="field-hint">
                  {settings.livePublicationAvailable
                    ? "Use the Developer Portal to register the application name and artwork keys."
                    : "The Developer Portal configures a live Discord application; this build stays in local preview."}
                </p>
              </div>

              <div className="settings-advanced-block">
                <h3 className="settings-section-title">Fallback artwork</h3>
                <div className="form-grid-2" onBlur={flushArtwork}>
                  <TextField
                    id="settings-fallback-key"
                    label="Fallback large image key"
                    value={artworkDraft.largeImage ?? ""}
                    mono
                    onChange={(val) => updateArtwork({ largeImage: val || null })}
                  />
                  <TextField
                    id="settings-fallback-text"
                    label="Fallback large image text"
                    value={artworkDraft.largeText ?? ""}
                    onChange={(val) => updateArtwork({ largeText: val || null })}
                  />
                </div>
              </div>
            </Disclosure>
          </>
        ) : null}

        {activeTab === "privacy" ? (
          <>
            <div className="panel-head">
              <div>
                <h2 className="panel-title">Privacy</h2>
                <p className="panel-desc">
                  What stays on this device and which optional details SIGNAL may show.
                </p>
              </div>
            </div>

            <p className="settings-summary-line">
              Discovery, session timing, and recap stay on this device. Window titles are never
              read unless you opt in below — parsing stays 100% local with fail-closed redaction
              (never logged or saved). Only the selected application, your text, and authorized
              artwork are shared while live is on.
            </p>

            <div className="settings-section">
              <SwitchRow
                label="Show running applications"
                description="Shows open apps in Overview and Applications. This is not permission to share anything."
                checked={settings.showRunningApps}
                onChange={(checked) =>
                  onUpdateSettings((d) => {
                    d.showRunningApps = checked;
                  })
                }
              />
            </div>

            <section className="settings-section" aria-labelledby="settings-bridge-heading">
              <div className="settings-section-head">
                <h3 id="settings-bridge-heading" className="settings-section-title">
                  Editor and agent bridge
                </h3>
              </div>
              <SwitchRow
                label="Allow editor/agent bridge"
                description="Off by default. Accepts opt-in local bridge metadata from editors and agents that you configure yourself."
                checked={settings.allowBridgeMetadata}
                onChange={(checked) =>
                  onUpdateSettings((d) => {
                    d.allowBridgeMetadata = checked;
                  })
                }
              />
              <div className="settings-actions-row">
                <Button
                  variant="ghost"
                  size="sm"
                  icon="external"
                  onClick={() => onOpenTarget("bridge")}
                >
                  Open bridge folder
                </Button>
              </div>
              <div
                className={`settings-child-group ${!settings.allowBridgeMetadata ? "is-disabled" : ""}`.trim()}
              >
                <SwitchRow
                  label="Show model names"
                  description="Only when explicitly reported by an enabled bridge; never inferred."
                  checked={settings.showModelNames}
                  disabled={!settings.allowBridgeMetadata}
                  onChange={(checked) =>
                    onUpdateSettings((d) => {
                      d.showModelNames = checked;
                    })
                  }
                />
                <SwitchRow
                  label="Show reasoning level"
                  description="Only when explicitly reported by an enabled bridge; never inferred."
                  checked={settings.showReasoning}
                  disabled={!settings.allowBridgeMetadata}
                  onChange={(checked) =>
                    onUpdateSettings((d) => {
                      d.showReasoning = checked;
                    })
                  }
                />
                <SwitchRow
                  label="Show agent state"
                  description="Coarse state such as Editing or Waiting."
                  checked={settings.showTaskState}
                  disabled={!settings.allowBridgeMetadata}
                  onChange={(checked) =>
                    onUpdateSettings((d) => {
                      d.showTaskState = checked;
                    })
                  }
                />
              </div>
            </section>

            <section className="settings-section" aria-labelledby="settings-rich-context-heading">
              <div className="settings-section-head">
                <h3 id="settings-rich-context-heading" className="settings-section-title">
                  Rich window context
                </h3>
              </div>
              <SwitchRow
                label="Read active window titles"
                description="Off by default. When on, SIGNAL parses the foreground window title locally in memory (never logged or saved) and automatically strips secrets, private browser tabs, and AI prompts."
                checked={settings.richContextEnabled}
                onChange={(checked) =>
                  onUpdateSettings((d) => {
                    d.richContextEnabled = checked;
                  })
                }
              />
              <div
                className={`settings-child-group ${!settings.richContextEnabled ? "is-disabled" : ""}`.trim()}
              >
                <SwitchRow
                  label="Show project or workspace name"
                  description="Parsed from the window title when rich context is on; never inferred."
                  checked={settings.showProjectName}
                  disabled={!settings.richContextEnabled}
                  onChange={(checked) =>
                    onUpdateSettings((d) => {
                      d.showProjectName = checked;
                    })
                  }
                />
                <SwitchRow
                  label="Show active file or document"
                  description="Parsed from the window title when rich context is on; never inferred."
                  checked={settings.showFileName}
                  disabled={!settings.richContextEnabled}
                  onChange={(checked) =>
                    onUpdateSettings((d) => {
                      d.showFileName = checked;
                    })
                  }
                />
                <SwitchRow
                  label="Show activity detail"
                  description="Parsed from the window title when rich context is on; never inferred."
                  checked={settings.showActivityDetail}
                  disabled={!settings.richContextEnabled}
                  onChange={(checked) =>
                    onUpdateSettings((d) => {
                      d.showActivityDetail = checked;
                    })
                  }
                />
              </div>
            </section>
          </>
        ) : null}
      </div>
    </div>
  );
}
