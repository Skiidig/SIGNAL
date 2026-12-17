import { useEffect, useId, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import type { BackgroundPreviewPreference, LogLevel, SelectionMode, UpdateCheckResult } from "../../lib/types";
import type { SettingsGroup, UiRule, UiSettings } from "../types";
import {
  Button,
  Disclosure,
  NumberField,
  Segmented,
  StatusPill,
  SwitchRow,
  TextField,
} from "../Primitives";

const groups: Array<{ id: SettingsGroup; label: string }> = [
  { id: "general", label: "General" },
  { id: "discord", label: "Discord" },
  { id: "sharing", label: "Sharing" },
  { id: "privacy", label: "Privacy" },
  { id: "advanced", label: "Advanced" },
];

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

const backgroundOptions: Array<{ preference: BackgroundPreviewPreference; label: string }> = [
  { preference: "background", label: "Prefer background operation" },
  { preference: "startup", label: "Prefer launch with Windows" },
  { preference: "tray", label: "Prefer a system tray icon" },
];

export function SettingsView({
  group,
  settings,
  rules,
  amwinDetected,
  appVersion,
  updateResult,
  checkingUpdates,
  onCheckForUpdates,
  onSelectGroup,
  onSetApprovedAppAutomation,
  onSetBackgroundPreview,
  onSetStartup,
  onUpdateSettings,
  onPin,
  onActivateLive,
  onGrantLiveConsent,
  onRevokeLiveConsent,
  onOpenPortal,
  onOpenBridgeFolder,
  onOpenDiagnostics,
  onQuit,
  onNotify,
}: {
  group: SettingsGroup;
  settings: UiSettings;
  rules: UiRule[];
  amwinDetected: boolean;
  appVersion?: string;
  updateResult?: UpdateCheckResult | null;
  checkingUpdates?: boolean;
  onCheckForUpdates?: (force: boolean) => void;
  onSelectGroup: (next: SettingsGroup) => void;
  onSetApprovedAppAutomation: (enabled: boolean) => Promise<boolean>;
  onSetBackgroundPreview: (preference: BackgroundPreviewPreference, enabled: boolean) => Promise<boolean>;
  onSetStartup: (enabled: boolean) => Promise<boolean>;
  onUpdateSettings: (mutate: (draft: UiSettings) => void, toast?: string) => void;
  onPin: (profileId: string | null) => void;
  onActivateLive: () => void;
  onGrantLiveConsent: () => void;
  onRevokeLiveConsent: () => void;
  onOpenPortal: () => void;
  onOpenBridgeFolder: () => void;
  onOpenDiagnostics: () => void;
  onQuit: () => void;
  onNotify: (tone: "default" | "accent" | "warn", msg: string) => void;
}) {
  const [appIdInput, setAppIdInput] = useState(settings.discordAppId ?? "");
  const [savingAutomation, setSavingAutomation] = useState(false);
  const [savingBackground, setSavingBackground] = useState(false);
  const [savingStartup, setSavingStartup] = useState(false);
  const [appIdError, setAppIdError] = useState<string | null>(null);
  const [artworkDraft, setArtworkDraft] = useState(settings.neutralArtwork);
  const artworkTimer = useRef<number | null>(null);
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const settingsId = useId();
  const panelId = `${settingsId}-panel`;
  const backgroundDescription = `${settingsId}-background-description`;
  const pinnableRules = rules.filter(
    (rule) => rule.enabled && (!settings.approvedAppAutomation || rule.approvedPackageRule),
  );
  const unavailablePin = settings.pinnedProfileId
    && !pinnableRules.some((rule) => rule.id === settings.pinnedProfileId);

  useEffect(() => {
    setAppIdInput(settings.discordAppId ?? "");
  }, [settings.discordAppId]);

  useEffect(() => {
    setArtworkDraft(settings.neutralArtwork);
  }, [settings.neutralArtwork]);

  useEffect(
    () => () => {
      if (artworkTimer.current !== null) window.clearTimeout(artworkTimer.current);
    },
    [],
  );

  const updateArtwork = (patch: Partial<typeof artworkDraft>) => {
    const next = { ...artworkDraft, ...patch };
    setArtworkDraft(next);
    if (artworkTimer.current !== null) window.clearTimeout(artworkTimer.current);
    artworkTimer.current = window.setTimeout(() => {
      artworkTimer.current = null;
      onUpdateSettings((draft) => {
        draft.neutralArtwork = next;
      }, "Fallback artwork saved");
    }, 320);
  };

  const onTabKeyDown = (e: ReactKeyboardEvent<HTMLButtonElement>, index: number) => {
    let next: number | null = null;
    if (e.key === "ArrowDown" || e.key === "ArrowRight") next = (index + 1) % groups.length;
    if (e.key === "ArrowUp" || e.key === "ArrowLeft")
      next = (index - 1 + groups.length) % groups.length;
    if (e.key === "Home") next = 0;
    if (e.key === "End") next = groups.length - 1;
    if (next !== null) {
      e.preventDefault();
      onSelectGroup(groups[next].id);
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
    onUpdateSettings((d) => {
      d.discordAppId = trimmed || null;
    }, "Public application ID saved locally");
  };

  return (
    <div className="settings-layout">
      <nav className="settings-nav-vertical" role="tablist" aria-label="Settings groups">
        {groups.map((item, idx) => (
          <button
            key={item.id}
            ref={(el) => {
              tabRefs.current[idx] = el;
            }}
            type="button"
            role="tab"
            id={`${settingsId}-${item.id}`}
            aria-controls={panelId}
            aria-selected={group === item.id}
            tabIndex={group === item.id ? 0 : -1}
            className={`settings-nav-btn ${group === item.id ? "is-active" : ""}`.trim()}
            onClick={() => onSelectGroup(item.id)}
            onKeyDown={(e) => onTabKeyDown(e, idx)}
          >
            <span>{item.label}</span>
          </button>
        ))}
      </nav>

      <div className="panel" role="tabpanel" id={panelId} aria-labelledby={`${settingsId}-${group}`}>
        {group === "general" ? (
          <>
            <div className="panel-head">
              <div>
                <h2 className="panel-title">General</h2>
                <p className="panel-desc">
                  Activity selection, idle behavior, appearance, and window lifecycle.
                </p>
              </div>
            </div>

            <SwitchRow
              label="Automatic (approved apps)"
              description="Restricts offline preview to enabled app rules with a verified Windows package. Off uses legacy selection."
              checked={settings.approvedAppAutomation}
              pending={savingAutomation}
              disabled={settings.livePublicationAvailable}
              onChange={async (enabled) => {
                setSavingAutomation(true);
                try {
                  await onSetApprovedAppAutomation(enabled);
                } finally {
                  setSavingAutomation(false);
                }
              }}
            />

            <div className="field field-full">
              <span className="field-label">Selection policy</span>
              <Segmented<SelectionMode>
                label="Selection policy"
                value={settings.selectionMode}
                options={[
                  { value: "foreground", label: "Auto-detect" },
                  { value: "activeAgent", label: "Active agent" },
                  { value: "priority", label: "Priority" },
                  { value: "pinned", label: "Pinned" },
                  { value: "paused", label: "Paused" },
                ]}
                onChange={(mode) =>
                  onUpdateSettings((d) => {
                    d.selectionMode = mode;
                  })
                }
              />
            </div>

            <div className="form-grid-2">
              <div className="field">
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
                      {rules.find((rule) => rule.id === settings.pinnedProfileId)?.displayName ?? "Pinned application"} (unavailable)
                    </option>
                  ) : null}
                  {pinnableRules.map((r) => (
                      <option key={r.id} value={r.id}>
                        {r.displayName}
                      </option>
                  ))}
                </select>
                {settings.selectionMode !== "pinned" ? (
                  <p className="field-hint">
                    Switch selection policy to Pinned to choose a pinned application.
                  </p>
                ) : null}
              </div>

              <NumberField
                id="settings-idle-min"
                label="Idle pause timeout"
                value={settings.smartAfkTimeoutMinutes}
                min={1}
                max={240}
                suffix="min"
                hint="Applies only when idle pausing is on."
                disabled={!settings.smartAfkEnabled}
                onChange={(v) =>
                  onUpdateSettings((d) => {
                    d.smartAfkTimeoutMinutes = v;
                  })
                }
              />
            </div>

            <SwitchRow
              label="Pause presence when idle"
              description="Optional Smart AFK and off by default. When on, SIGNAL pauses presence after this much system inactivity and resumes automatically when you return. Turning this off disables all idle clearing. Uses Windows idle time only; never inspects application content."
              checked={settings.smartAfkEnabled}
              onChange={(checked) =>
                onUpdateSettings((d) => {
                  d.smartAfkEnabled = checked;
                })
              }
            />

            <Disclosure
              title="Background preferences"
              badge={
                <StatusPill tone={settings.trayAvailable ? "accent" : "neutral"}>
                  {settings.trayAvailable ? "Tray ready" : "Active"}
                </StatusPill>
              }
            >
              <div role="group" aria-label="Preview preferences" aria-describedby={backgroundDescription}>
                <p className="field-hint" id={backgroundDescription}>
                  These settings save preview preferences only. They never change Windows
                  startup or the system tray.{" "}
                  {settings.startupChangeAllowed
                    ? "Use Start SIGNAL with Windows and System tray below for the real controls."
                    : settings.trayAvailable
                      ? "Tray behaviour is controlled separately under System tray below."
                      : "The system tray could not be registered. Closing the window quits SIGNAL."}
                </p>
                {settings.automaticConnectionIntent === "unavailable" ? (
                  <p className="field-hint">Automatic connection is unavailable in this preview.</p>
                ) : null}
                {backgroundOptions.map(({ preference, label }) => (
                  <SwitchRow
                    key={preference}
                    label={label}
                    describedBy={backgroundDescription}
                    checked={settings.backgroundPreview[preference]}
                    pending={savingBackground}
                    onChange={async (enabled) => {
                      setSavingBackground(true);
                      try {
                        await onSetBackgroundPreview(preference, enabled);
                      } finally {
                        setSavingBackground(false);
                      }
                    }}
                  />
                ))}
                <Button variant="secondary" size="sm" onClick={onQuit}>Quit SIGNAL</Button>
              </div>
            </Disclosure>

            <Disclosure
              title="System tray"
              badge={
                <StatusPill tone={settings.trayAvailable ? "accent" : "neutral"}>
                  {settings.trayAvailable ? "Available" : "Unavailable"}
                </StatusPill>
              }
            >
              <p className="field-hint">
                {settings.trayAvailable
                  ? "Closing the dashboard can minimise SIGNAL to the system tray instead of quitting. Use Quit from the tray menu to exit completely."
                  : "Tray unavailable: the dashboard remains visible and closing the window quits SIGNAL."}
              </p>
              <SwitchRow
                label="Close window to tray"
                description="Closing the dashboard keeps SIGNAL running in the tray."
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
                description="Open to the tray instead of showing the dashboard at launch."
                checked={settings.startMinimized}
                disabled={!settings.trayAvailable}
                onChange={(checked) =>
                  onUpdateSettings((d) => {
                    d.startMinimized = checked;
                  })
                }
              />
            </Disclosure>

            <SwitchRow
              label="Start SIGNAL with Windows"
              description={
                settings.startupChangeAllowed
                  ? "Writes the isolated HKCU Run entry SIGNAL V2.1 Preview for this reusable profile. The V1 SIGNAL startup entry is never changed."
                  : "Unavailable without a reusable LocalAppData profile. No Windows registry entry is written; the V1 SIGNAL startup entry is untouched."
              }
              checked={settings.startupEnabled}
              pending={savingStartup}
              disabled={!settings.startupChangeAllowed}
              badge={
                <StatusPill tone={settings.startupRegistered ? "accent" : "neutral"}>
                  {settings.startupRegistered ? "Registered" : "Off"}
                </StatusPill>
              }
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

            <div className="form-grid-2">
              <div className="field">
                <span className="field-label">Interface density</span>
                <Segmented<"compact" | "comfortable">
                  label="Interface density"
                  value={settings.density}
                  options={[
                    { value: "compact", label: "Compact" },
                    { value: "comfortable", label: "Comfortable" },
                  ]}
                  onChange={(density) =>
                    onUpdateSettings((d) => {
                      d.density = density;
                    })
                  }
                />
              </div>

              <div className="field">
                <span className="field-label">Motion</span>
                <Segmented<"system" | "reduced">
                  label="Motion preference"
                  value={settings.reducedMotion ? "reduced" : "system"}
                  options={[
                    { value: "system", label: "Follow Windows" },
                    { value: "reduced", label: "Reduced" },
                  ]}
                  onChange={(m) =>
                    onUpdateSettings((d) => {
                      d.reducedMotion = m === "reduced";
                    })
                  }
                />
              </div>
            </div>

            <SwitchRow
              label="Check for updates automatically"
              description="Performs a read-only check against GitHub Releases on startup (no telemetry, no auto-downloads)."
              checked={settings.checkForUpdates}
              onChange={(checked) =>
                onUpdateSettings((d) => {
                  d.checkForUpdates = checked;
                })
              }
            />

            <div className="update-row">
              <div className="update-row-meta">
                <span className="field-label">
                  SIGNAL {appVersion ? `v${appVersion}` : ""}
                </span>
                {updateResult ? (
                  <StatusPill
                    tone={
                      updateResult.status === "updateAvailable"
                        ? "accent"
                        : updateResult.status === "upToDate"
                          ? "neutral"
                          : "muted"
                    }
                  >
                    {updateResult.status === "updateAvailable"
                      ? `Update available (v${updateResult.latestVersion})`
                      : updateResult.status === "upToDate"
                        ? "Up to date"
                        : "Unavailable"}
                  </StatusPill>
                ) : null}
              </div>
              <div className="update-row-actions">
                {updateResult?.status === "updateAvailable" && updateResult.releaseUrl ? (
                  <a
                    href={updateResult.releaseUrl}
                    target="_blank"
                    rel="noreferrer"
                    className="btn btn-primary btn-sm"
                  >
                    Open release
                  </a>
                ) : null}
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={checkingUpdates}
                  onClick={() => onCheckForUpdates?.(true)}
                >
                  {checkingUpdates ? "Checking…" : "Check for updates"}
                </Button>
              </div>
            </div>
          </>
        ) : null}

        {group === "discord" ? (
          <>
            <div className="panel-head">
              <div>
                <h2 className="panel-title">Discord</h2>
                <p className="panel-desc">
                  Publication transport and Rich Presence identity settings.
                </p>
              </div>
              <StatusPill tone={settings.discordMode === "live" ? "accent" : "warn"}>
                {settings.discordMode === "live"
                  ? "Live armed for this session"
                  : settings.livePublicationAvailable
                    ? "Live capable · inactive"
                    : "Preview only"}
              </StatusPill>
            </div>

            <div className="field field-full">
              <span className="field-label">Transport mode</span>
              <Segmented<"mock" | "live">
                label="Transport mode"
                value={settings.discordMode}
                options={[
                  { value: "mock", label: "Preview mode" },
                  { value: "live", label: "Live Discord" },
                ]}
                disabledValues={
                  settings.discordMode === "live"
                    ? ["mock"]
                    : settings.livePublicationAvailable &&
                        settings.discordAppId &&
                        settings.selectionMode !== "paused"
                      ? []
                      : ["live"]
                }
                onChange={(next) => {
                  if (next === "live") onActivateLive();
                }}
              />
              <p className="field-hint">
                {settings.discordMode === "live"
                  ? settings.liveConsentGranted
                    ? "Live publication is armed for this session. With durable consent saved, a later launch may automatically reconnect when this instance holds the publisher lease and no competing publisher is detected. Revoke the consent below to stop automatic connection."
                    : "Live publication is armed for this session. Use Pause or Clear, then quit SIGNAL to return to the safe mock default. Restart requires arm again unless durable consent is granted below."
                  : !settings.livePublicationAvailable
                    ? "This build cannot publish live. The audited mock transport remains active."
                    : !settings.discordAppId
                      ? "Add a public Discord application ID below to enable live activation."
                      : settings.selectionMode === "paused"
                        ? "Resume preview before arming live publication."
                        : "Activation opens a real Discord IPC connection for this session. Loading a saved Live preference alone never arms it; a durable consent grant below may arm automatically on a later launch only when this instance holds the publisher lease and no competing publisher is detected."}
              </p>
            </div>

            <div className="field field-full">
              <span className="field-label">Automatic connection consent</span>
              <p className="field-hint">
                {settings.liveConsentGranted
                  ? "Durable consent granted for the configured application."
                  : "No durable automatic-connection consent saved."}{" "}
                Automatic connection: {automaticIntentLabel(settings.automaticConnectionIntent)}.
              </p>
              <p className="field-hint">
                {settings.competingPublisherDetected
                  ? "A competing SIGNAL publisher was detected — automatic connection is withheld."
                  : settings.ownsRuntime
                    ? "Publisher lease held by this instance; this instance may publish."
                    : settings.publisherLeaseHeld
                      ? "Publisher lease held, but runtime ownership is withheld."
                      : "Publisher lease not held by this instance."}
              </p>
              <div className="form-grid-2">
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={
                    !settings.livePublicationAvailable ||
                    !settings.discordAppId ||
                    settings.liveConsentGranted
                  }
                  onClick={onGrantLiveConsent}
                >
                  Grant automatic-connection consent
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={!settings.liveConsentGranted}
                  onClick={onRevokeLiveConsent}
                >
                  Revoke automatic-connection consent
                </Button>
              </div>
            </div>

            <SwitchRow
              label="Clear SIGNAL activity on exit"
              description="Clears only SIGNAL's own activity when closing; other Rich Presence clients are untouched."
              checked={settings.clearOnExit}
              onChange={(checked) =>
                onUpdateSettings((d) => {
                  d.clearOnExit = checked;
                })
              }
            />

            <Disclosure
              title="Connection credentials & fallback artwork"
              defaultOpen={settings.livePublicationAvailable}
            >
              <TextField
                id="settings-discord-appid"
                label="Public Application ID"
                value={appIdInput}
                placeholder="17–20 digit public application ID"
                hint="Only the public ID is stored. SIGNAL never asks for Discord tokens or passwords."
                error={appIdError}
                mono
                maxLength={20}
                onChange={setAppIdInput}
              />

              <div style={{ display: "flex", gap: "8px", flexWrap: "wrap" }}>
                <Button variant="secondary" size="sm" onClick={saveAppId}>
                  Save App ID
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  icon="external"
                  onClick={onOpenPortal}
                  disabled={!settings.livePublicationAvailable}
                >
                  Developer Portal
                </Button>
              </div>

              <div className="form-grid-2">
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
            </Disclosure>
          </>
        ) : null}

        {group === "sharing" ? (
          <>
            <div className="panel-head">
              <div>
                <h2 className="panel-title">Sharing</h2>
                <p className="panel-desc">
                  Optional metadata from user-enabled bridges and switching behavior.
                </p>
              </div>
            </div>

            <SwitchRow
              label="Allow local bridge metadata"
              description="Master switch. When off, opt-in local JSON bridge reports are ignored."
              checked={settings.allowBridgeMetadata}
              onChange={(checked) =>
                onUpdateSettings((d) => {
                  d.allowBridgeMetadata = checked;
                })
              }
            />
            <SwitchRow
              label="Show verified model names"
              description="Included only when reported by an enabled bridge."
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
              description="Included only when explicitly reported; never inferred."
              checked={settings.showReasoning}
              disabled={!settings.allowBridgeMetadata}
              onChange={(checked) =>
                onUpdateSettings((d) => {
                  d.showReasoning = checked;
                })
              }
            />
            <SwitchRow
              label="Show coarse agent state"
              description="For example Editing or Waiting."
              checked={settings.showTaskState}
              disabled={!settings.allowBridgeMetadata}
              onChange={(checked) =>
                onUpdateSettings((d) => {
                  d.showTaskState = checked;
                })
              }
            />

            <div style={{ display: "flex", gap: "8px", flexWrap: "wrap" }}>
              <Button
                variant="ghost"
                size="sm"
                icon="external"
                onClick={onOpenBridgeFolder}
              >
                Open bridge folder
              </Button>
            </div>

            <div className="form-grid-2">
              <NumberField
                id="settings-debounce"
                label="Switch settle time"
                value={settings.switchDebounceMs}
                min={250}
                max={10000}
                step={50}
                suffix="ms"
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
          </>
        ) : null}

        {group === "privacy" ? (
          <>
            <div className="panel-head">
              <div>
                <h2 className="panel-title">Privacy</h2>
                <p className="panel-desc">
                  Discovery stays on this machine. Nothing is published without your explicit opt-in.
                </p>
              </div>
              <StatusPill tone="accent">Local-first</StatusPill>
            </div>

            <div className="compare-grid">
              <div className="compare-box">
                <h4>Stays on this device</h4>
                <p>
                  Process names, visible window ownership, local `.exe` icons, and canonical keys.
                  Window titles, prompts, and file contents are never read.
                </p>
              </div>
              <div className="compare-box">
                <h4>Shared when live</h4>
                <p>
                  Only the selected app name, your configured text (with paths redacted to
                  `[path hidden]`), authorized asset keys, and optional session timer.
                </p>
              </div>
            </div>

            <SwitchRow
              label="Show running applications"
              description="Lists observed window owners in Overview and Applications → Running. Not consent to share."
              checked={settings.showRunningApps}
              onChange={(checked) =>
                onUpdateSettings((d) => {
                  d.showRunningApps = checked;
                })
              }
            />

            <div className="form-grid-2">
              <NumberField
                id="settings-max-running"
                label="Running observation cap"
                value={settings.maxRunningApps}
                min={10}
                max={60}
                onChange={(v) =>
                  onUpdateSettings((d) => {
                    d.maxRunningApps = v;
                  })
                }
              />
              <NumberField
                id="settings-max-catalog"
                label="Installed catalog cap"
                value={settings.maxCatalogEntries}
                min={50}
                max={1000}
                onChange={(v) =>
                  onUpdateSettings((d) => {
                    d.maxCatalogEntries = v;
                  })
                }
              />
            </div>
          </>
        ) : null}

        {group === "advanced" ? (
          <>
            <div className="panel-head">
              <div>
                <h2 className="panel-title">Advanced</h2>
                <p className="panel-desc">
                  Coexistence compatibility, reconnection backoff, and log retention.
                </p>
              </div>
            </div>

            <SwitchRow
              label="Detect AMWin-RP"
              description="Non-invasive process check. SIGNAL never touches AMWin-RP's config or process."
              checked={settings.detectAmwin}
              badge={
                amwinDetected ? <StatusPill tone="accent">Detected</StatusPill> : undefined
              }
              onChange={(checked) =>
                onUpdateSettings((d) => {
                  d.detectAmwin = checked;
                })
              }
            />

            <SwitchRow
              label="Auto-pause when AMWin-RP is running"
              description="Pauses SIGNAL's activity while AMWin-RP is active so only one client publishes."
              checked={settings.autoPauseWithAmwin}
              disabled={!settings.detectAmwin}
              onChange={(checked) =>
                onUpdateSettings(
                  (d) => {
                    d.autoPauseWithAmwin = checked;
                  },
                  checked ? "Auto-pause with AMWin-RP enabled" : undefined,
                )
              }
            />

            <div className="form-grid-2">
              <NumberField
                id="settings-backoff-init"
                label="Reconnect initial delay"
                value={settings.reconnectInitialMs}
                min={250}
                max={60000}
                step={250}
                suffix="ms"
                onChange={(v) =>
                  onUpdateSettings((d) => {
                    d.reconnectInitialMs = v;
                  })
                }
              />
              <NumberField
                id="settings-backoff-max"
                label="Reconnect maximum delay"
                value={settings.reconnectMaxMs}
                min={1000}
                max={300000}
                step={1000}
                suffix="ms"
                onChange={(v) =>
                  onUpdateSettings((d) => {
                    d.reconnectMaxMs = v;
                  })
                }
              />
            </div>

            <div className="form-grid-2">
              <div className="field">
                <label className="field-label" htmlFor="settings-log-level">
                  Log verbosity
                </label>
                <select
                  id="settings-log-level"
                  className="select"
                  value={settings.logLevel}
                  onChange={(e) =>
                    onUpdateSettings((d) => {
                      d.logLevel = e.target.value as LogLevel;
                    })
                  }
                >
                  <option value="error">Error</option>
                  <option value="warn">Warn</option>
                  <option value="info">Info</option>
                  <option value="debug">Debug</option>
                </select>
              </div>
              <NumberField
                id="settings-retain-logs"
                label="Retained log entries"
                value={settings.retainEntries}
                min={50}
                max={1000}
                step={50}
                onChange={(v) =>
                  onUpdateSettings((d) => {
                    d.retainEntries = v;
                  })
                }
              />
            </div>

            <div>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  onNotify("default", "Opened Diagnostics");
                  onOpenDiagnostics();
                }}
              >
                View health & logs in Diagnostics
              </Button>
            </div>
          </>
        ) : null}
      </div>
    </div>
  );
}
