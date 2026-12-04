// Development-only sample backend for browser UI verification. It is dynamically
// imported only when Vite reports DEV and the Tauri IPC bridge is absent.
// It is never used by the production desktop build.

import type {
  ArtworkConfig,
  Config,
  CustomProfile,
  DashboardState,
  DetectedApp,
  LogEntry,
  LogsPayload,
  PresenceSnapshot,
} from "../lib/types";

const MINUTE = 60_000;
const now = () => Date.now();

const baseConfig: Config = {
  version: 1,
  discord: {
    mode: "mock",
    appId: null,
    clearOnExit: true,
    neutralArtwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
  },
  selection: {
    mode: "foreground",
    pinnedProfileId: null,
    switchDebounceMs: 1200,
    fallbackToPriority: true,
  },
  idle: { enabled: true, timeoutSecs: 900 },
  privacy: {
    showModelNames: true,
    showReasoning: false,
    showTaskState: false,
    allowBridgeMetadata: true,
  },
  reconnect: { initialDelayMs: 1000, maxDelayMs: 30000, jitterPercent: 20 },
  tray: { closeToTray: true, startMinimized: false },
  startup: { enabled: false },
  compatibility: { detectAmwin: true, autoPauseWithAmwin: false },
  appearance: { density: "compact", motion: "system" },
  diagnostics: { logLevel: "info", retainEntries: 200 },
  profileOverrides: {},
  customProfiles: [],
};

const recommendedArtwork: Record<string, string> = {
  opencode: "app_opencode",
  "codex-desktop": "app_codex",
  "codex-cli": "app_codex",
  antigravity: "app_antigravity",
  commandcode: "app_command_code",
  hermes: "app_hermes",
  "deepseek-harness": "app_deepseek",
  "claude-code": "app_claude",
  orca: "app_orca",
  vscode: "app_vscode",
  blender: "app_blender",
  figma: "app_figma",
  "github-desktop": "app_github_desktop",
  comet: "app_comet",
};

function app(
  profileId: string,
  displayName: string,
  category: DetectedApp["category"],
  options: Partial<DetectedApp> = {},
): DetectedApp {
  return {
    profileId,
    displayName,
    category,
    activityLabel:
      category === "agent" ? "AI coding agent" : category === "creative" ? "Creative app" : "In use",
    capability: "L1",
    bridgeSupported: false,
    bridgeEnabled: false,
    enabled: true,
    priority: 50,
    running: false,
    processCount: 0,
    sessionStartMs: null,
    foreground: false,
    bridged: false,
    bridgeStatus: "disabled",
    integration: "Process detection",
    integrationConfigured: false,
    recommendedArtworkKey: recommendedArtwork[profileId] ?? null,
    ...options,
  };
}

function makeSample(): DashboardState {
  const timestamp = now();
  const apps: DetectedApp[] = [
    app("opencode", "OpenCode", "agent", {
      priority: 100,
      running: true,
      processCount: 3,
      sessionStartMs: timestamp - 24 * MINUTE,
      foreground: true,
      bridgeSupported: true,
      bridgeStatus: "notConfigured",
      integration: "OpenCode plugin bridge",
    }),
    app("codex-desktop", "Codex", "agent", {
      priority: 98,
      running: true,
      processCount: 11,
      sessionStartMs: timestamp - 72 * MINUTE,
      bridgeSupported: true,
      bridgeStatus: "notConfigured",
      integration: "Codex hooks",
    }),
    app("codex-cli", "Codex CLI", "agent", {
      priority: 96,
      bridgeSupported: true,
      bridgeStatus: "notConfigured",
      integration: "Codex hooks",
    }),
    app("antigravity", "Antigravity", "agent", {
      priority: 94,
      bridgeSupported: true,
      integration: "Event bridge",
    }),
    app("commandcode", "Command Code", "agent", {
      priority: 92,
      bridgeSupported: true,
      integration: "Event bridge",
    }),
    app("hermes", "Hermes Agent", "agent", {
      priority: 90,
      bridgeSupported: true,
      integration: "Event bridge",
    }),
    app("deepseek-harness", "DeepSeek Harness", "agent", { priority: 88 }),
    app("claude-code", "Claude Code", "agent", {
      priority: 86,
      bridgeSupported: true,
      integration: "Claude Code hooks",
    }),
    app("orca", "Orca", "agent", { priority: 84 }),
    app("vscode", "Visual Studio Code", "development", {
      priority: 60,
      running: true,
      processCount: 7,
      sessionStartMs: timestamp - 3 * 60 * MINUTE,
    }),
    app("blender", "Blender", "creative", { priority: 55 }),
    app("figma", "Figma", "creative", { priority: 50 }),
    app("github-desktop", "GitHub Desktop", "development", { priority: 45 }),
    app("comet", "Comet", "browser", { priority: 40 }),
  ];

  const presence: PresenceSnapshot = {
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
    capability: "L1",
    activity: {
      name: "OpenCode",
      details: "AI coding agent",
      timestamps: { start: Math.floor((timestamp - 24 * MINUTE) / 1000) },
    },
    discordAppId: null,
    source: "foreground",
    sessionStartMs: timestamp - 24 * MINUTE,
    updatedAtMs: timestamp,
    model: null,
    reasoning: null,
  };

  return {
    config: structuredClone(baseConfig),
    configIssues: [],
    connection: {
      state: "mockReady",
      mode: "mock",
      appIdConfigured: false,
      connectedAppId: "000000000000000000",
      lastError: null,
      nextAttemptAt: null,
      queued: false,
      rateLimited: false,
      reconnectAttempt: 0,
      lastSentAt: timestamp - 2 * MINUTE,
      clearPending: false,
      clearUnconfirmed: false,
      clearRequestedAt: null,
      clearAckAt: null,
      clearNoopAt: null,
      publicationPending: false,
      dynamicName: "unknown",
    },
    presence,
    selection: {
      mode: "foreground",
      pinnedProfileId: null,
      currentProfileId: "opencode",
      source: "foreground",
      reason: "Foreground application",
      idle: false,
      amwinAutoPaused: false,
    },
    detected: apps,
    environment: {
      discordDetected: true,
      amwinDetected: true,
      startupRegistered: false,
      bridgeDirectoryDisplay: "%LOCALAPPDATA%\\SIGNAL\\bridge",
      version: "1.0.0",
    },
    timestamps: {
      lastDetectionAt: timestamp,
      lastUpdateAt: timestamp - 2 * MINUTE,
    },
  };
}

let state: DashboardState = makeSample();
let savedPresence: PresenceSnapshot | null = state.presence;
const subscribers = new Set<(state: DashboardState) => void>();
let mockLogs: LogEntry[] = [
  {
    atMs: now() - 8 * MINUTE,
    level: "info" as const,
    scope: "app",
    message: "SIGNAL starting (development preview data)",
  },
  {
    atMs: now() - 7 * MINUTE,
    level: "info" as const,
    scope: "arbiter",
    message: "selection -> opencode (Foreground application)",
  },
  {
    atMs: now() - 7 * MINUTE,
    level: "info" as const,
    scope: "discord",
    message: "connection MockReady",
  },
  {
    atMs: now() - 2 * MINUTE,
    level: "warn" as const,
    scope: "bridge",
    message: "opencode bridge is enabled but no report file exists",
  },
];

function clone<T>(value: T): T {
  return structuredClone(value);
}

function notify() {
  const snapshot = clone(state);
  for (const subscriber of subscribers) subscriber(snapshot);
}

function setState(mutator: (draft: DashboardState) => void) {
  const draft = clone(state);
  mutator(draft);
  state = draft;
  notify();
}

const CLEAR_SETTLE_MS = 1200;
let clearSettleTimer: number | null = null;
let failNextClearRequest = false;
/** Mode active before an explicit pause. The resume command restores it. */
let modeBeforePause: DashboardState["selection"]["mode"] | null = null;

/**
 * Development mock only: the next clear that has a remote presence fails to
 * confirm, leaving clearUnconfirmed set until a later retry is acknowledged.
 */
export function failNextClear() {
  failNextClearRequest = true;
}

function cancelClearSettle() {
  if (clearSettleTimer !== null) {
    window.clearTimeout(clearSettleTimer);
    clearSettleTimer = null;
  }
}

function settleClear() {
  cancelClearSettle();
  if (!state.connection.clearPending || state.connection.clearUnconfirmed) return;
  setState((draft) => {
    draft.connection.clearPending = false;
    draft.connection.clearUnconfirmed = false;
    draft.connection.clearAckAt = now();
    draft.connection.publicationPending = false;
  });
}

function scheduleClearSettle() {
  if (clearSettleTimer !== null) return;
  clearSettleTimer = window.setTimeout(() => {
    clearSettleTimer = null;
    settleClear();
  }, CLEAR_SETTLE_MS);
}

function appById(id: string): DetectedApp | undefined {
  return state.detected.find((item) => item.profileId === id);
}

function applySelectionMode(
  draft: DashboardState,
  requested: DashboardState["selection"]["mode"],
) {
  const mode =
    requested === "pinned" && !draft.selection.pinnedProfileId ? "foreground" : requested;
  if (mode === "paused") {
    if (draft.selection.mode !== "paused") {
      modeBeforePause = draft.selection.mode;
      savedPresence = draft.presence;
    }
    draft.config.selection.mode = "paused";
    draft.selection.mode = "paused";
    draft.selection.source = "paused";
    draft.selection.reason = "Broadcasting paused";
    draft.presence = null;
    return;
  }
  modeBeforePause = null;
  draft.config.selection.mode = mode;
  draft.selection.mode = mode;
  draft.selection.source = mode;
  if (mode === "pinned") {
    const pinnedId = draft.selection.pinnedProfileId;
    const target = pinnedId ? appById(pinnedId) : undefined;
    draft.selection.reason = target?.running
      ? "Pinned by you"
      : "Pinned application is not running";
    draft.selection.currentProfileId = target?.running ? pinnedId : null;
    draft.presence =
      target?.running && pinnedId ? presenceForIn(draft, pinnedId, "pinned") : null;
    savedPresence = draft.presence;
    return;
  }
  if (!draft.presence) {
    draft.presence = savedPresence;
    if (draft.presence) draft.selection.currentProfileId = draft.presence.profileId;
  }
  draft.selection.reason = mode === "foreground" ? "Foreground application" : `${mode} selection`;
}

function overrideFor(config: Config, profileId: string) {
  return (
    config.profileOverrides[profileId] ?? {
      enabled: null,
      priority: null,
      discordAppId: null,
      details: null,
      state: null,
      showSessionTimer: null,
      artwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
      bridgeEnabled: false,
      artworkConfigured: false,
    }
  );
}

/** Mirror the native registry: built-ins get their SIG-04 key until the owner decides. */
export function resolveEffectiveArtwork(
  config: Config,
  profileId: string,
  displayName: string,
): ArtworkConfig {
  const over = overrideFor(config, profileId);
  const custom = config.customProfiles.find((item) => item.id === profileId);
  const explicit = custom?.artwork ?? over.artwork;
  const hasImage = Boolean(explicit.largeImage || explicit.smallImage);
  if (hasImage || over.artworkConfigured) return explicit;

  const key = recommendedArtwork[profileId];
  if (!key) return explicit;
  return {
    largeImage: key,
    largeText: displayName,
    smallImage: null,
    smallText: null,
  };
}

function mockArtworkFor(
  config: Config,
  profileId: string,
  displayName: string,
): PresenceSnapshot["activity"]["assets"] {
  const neutral = config.discord.neutralArtwork;
  const profileArtwork = resolveEffectiveArtwork(config, profileId, displayName);
  const hasProfile = Boolean(profileArtwork.largeImage || profileArtwork.smallImage);
  const hasNeutral = Boolean(neutral.largeImage || neutral.smallImage);
  const selected = hasProfile ? profileArtwork : hasNeutral ? neutral : undefined;
  if (!selected || (!selected.largeImage && !selected.smallImage)) return undefined;
  return {
    largeImage: selected.largeImage ?? undefined,
    largeText: selected.largeText ?? undefined,
    smallImage: selected.smallImage ?? undefined,
    smallText: selected.smallText ?? undefined,
  };
}

function presenceForIn(
  dashboard: DashboardState,
  profileId: string,
  source?: PresenceSnapshot["source"],
): PresenceSnapshot | null {
  const app = dashboard.detected.find((item) => item.profileId === profileId);
  if (!app) return null;
  const config = dashboard.config;
  const over = overrideFor(config, profileId);
  const start = app.sessionStartMs ?? now();
  const validDisplayName = app.displayName.trim().length >= 2 ? app.displayName : null;
  const custom = config.customProfiles.find((item) => item.id === profileId);
  return {
    profileId,
    displayName: validDisplayName ?? app.activityLabel,
    category: app.category,
    capability: app.capability,
    activity: {
      name: validDisplayName ?? undefined,
      details: over.details ?? custom?.details ?? custom?.activityLabel ?? app.activityLabel,
      state: over.state ?? custom?.state ?? undefined,
      timestamps: (over.showSessionTimer ?? custom?.showSessionTimer ?? true)
        ? { start: Math.floor(start / 1000) }
        : undefined,
      assets: mockArtworkFor(config, profileId, app.displayName),
    },
    discordAppId: over.discordAppId ?? custom?.discordAppId ?? config.discord.appId,
    source: source ?? dashboard.selection.source ?? "foreground",
    sessionStartMs: start,
    updatedAtMs: now(),
    model: null,
    reasoning: null,
  };
}



export function startMock() {
  /* Sample state is created at import. Nothing external to start. */
}

/** Test helper: restore the deterministic sample state between cases. */
export function resetMock() {
  cancelClearSettle();
  failNextClearRequest = false;
  modeBeforePause = null;
  state = makeSample();
  savedPresence = state.presence;
  mockLogs = [
    {
      atMs: now() - 5 * MINUTE,
      level: "info",
      scope: "app",
      message: "SIGNAL starting (development preview data)",
    },
    {
      atMs: now() - 4 * MINUTE,
      level: "info",
      scope: "arbiter",
      message: "selection -> opencode (Foreground application)",
    },
    {
      atMs: now() - 4 * MINUTE,
      level: "info",
      scope: "discord",
      message: "connection MockReady",
    },
  ];
  notify();
}

export function getMockState(): DashboardState {
  // A dashboard read is not a transport acknowledgement. Pending clears settle
  // only from the simulated acknowledgement timer.
  return clone(state);
}

export function getMockLogs(limit: number): LogsPayload {
  return {
    entries: mockLogs.slice(-limit).map((entry) => clone(entry)),
    fileDisplay: "%LOCALAPPDATA%\\SIGNAL\\logs\\signal.log",
    logLevel: state.config.diagnostics.logLevel,
  };
}

export function subscribeMock(handler: (state: DashboardState) => void): () => void {
  subscribers.add(handler);
  handler(clone(state));
  return () => subscribers.delete(handler);
}

export async function mockInvoke(
  command: string,
  args: Record<string, unknown>,
): Promise<unknown> {
  await new Promise((resolve) => setTimeout(resolve, 80));

  switch (command) {
    case "get_dashboard_state":
      return getMockState();
    case "update_config": {
      const config = args.config as Config;
      setState((draft) => {
        const previousMode = draft.config.discord.mode;
        draft.config = clone(config);
        if (draft.selection.mode === "paused") {
          draft.config.selection.mode = "paused";
        }
        draft.connection.mode = config.discord.mode;
        draft.connection.appIdConfigured = config.discord.appId !== null;
        draft.connection.lastError = null;
        draft.selection.mode = draft.config.selection.mode;
        draft.selection.pinnedProfileId = config.selection.pinnedProfileId;
        draft.detected = draft.detected.map((item) => {
          const over = overrideFor(config, item.profileId);
          return {
            ...item,
            enabled: over.enabled ?? item.enabled,
            priority: over.priority ?? item.priority,
            bridgeEnabled: over.bridgeEnabled,
          };
        });
        if (previousMode !== config.discord.mode) {
          draft.connection.state = "mockReady";
        }
        const currentId =
          draft.selection.currentProfileId ?? draft.presence?.profileId ?? savedPresence?.profileId;
        if (draft.selection.mode === "paused") {
          if (currentId) {
            savedPresence = presenceForIn(
              draft,
              currentId,
              savedPresence?.source ?? "foreground",
            );
          }
          draft.presence = null;
        } else if (currentId) {
          draft.presence = presenceForIn(
            draft,
            currentId,
            draft.presence?.source ?? draft.selection.source ?? "foreground",
          );
          savedPresence = draft.presence;
        }
      });
      mockLogs = [
        ...mockLogs,
        {
          atMs: now(),
          level: "info" as const,
          scope: "config",
          message: "configuration saved",
        },
      ].slice(-200);
      return getMockState();
    }
    case "set_selection_mode": {
      const mode = args.mode as DashboardState["selection"]["mode"];
      setState((draft) => {
        if (draft.selection.mode === "paused" && mode !== "paused") return;
        applySelectionMode(draft, mode);
      });
      return getMockState();
    }
    case "pin_profile": {
      const profileId = (args.profileId as string | null) ?? null;
      setState((draft) => {
        draft.config.selection.pinnedProfileId = profileId;
        draft.selection.pinnedProfileId = profileId;
        if (draft.selection.mode === "paused") {
          // Pinning selects an app for later; it must not lift the pause.
          draft.selection.reason = profileId
            ? "Pinned while broadcasting is paused"
            : "Broadcasting paused";
          return;
        }
        if (profileId) {
          const target = appById(profileId);
          draft.config.selection.mode = "pinned";
          draft.selection.mode = "pinned";
          draft.selection.source = "pinned";
          draft.selection.currentProfileId = profileId;
          if (target?.running) {
            draft.selection.reason = "Pinned by you";
            draft.presence = presenceForIn(draft, profileId, "pinned");
            savedPresence = draft.presence;
          } else {
            draft.selection.reason = "Pinned application is not running";
            draft.presence = null;
            savedPresence = null;
          }
        } else if (
          draft.config.selection.mode === "pinned" ||
          draft.selection.mode === "pinned"
        ) {
          draft.config.selection.mode = "foreground";
          draft.selection.mode = "foreground";
          draft.selection.source = "foreground";
          draft.selection.reason = "Foreground application";
          draft.presence = savedPresence;
        }
      });
      return getMockState();
    }
    case "set_profile_enabled": {
      const profileId = args.profileId as string;
      const enabled = args.enabled as boolean;
      setState((draft) => {
        draft.detected = draft.detected.map((item) =>
          item.profileId === profileId ? { ...item, enabled } : item,
        );
        const over = overrideFor(draft.config, profileId);
        draft.config.profileOverrides[profileId] = { ...over, enabled };
      });
      return getMockState();
    }
    case "set_profile_priority": {
      const profileId = args.profileId as string;
      const priority = args.priority as number;
      setState((draft) => {
        draft.detected = draft.detected.map((item) =>
          item.profileId === profileId ? { ...item, priority } : item,
        );
        const over = overrideFor(draft.config, profileId);
        draft.config.profileOverrides[profileId] = { ...over, priority };
      });
      return getMockState();
    }
    case "upsert_custom_profile": {
      const profile = args.profile as CustomProfile;
      const clean: CustomProfile = {
        ...profile,
        id: profile.id.trim().toLowerCase(),
        artwork:
          profile.artwork ??
          { largeImage: null, largeText: null, smallImage: null, smallText: null },
      };
      setState((draft) => {
        const existing = draft.config.customProfiles.findIndex((item) => item.id === clean.id);
        if (existing >= 0) draft.config.customProfiles[existing] = clean;
        else draft.config.customProfiles.push(clean);
        const detected = app(clean.id, clean.displayName, clean.category, {
          priority: clean.priority,
          enabled: clean.enabled,
        });
        draft.detected = [
          ...draft.detected.filter((item) => item.profileId !== clean.id),
          detected,
        ];
      });
      return getMockState();
    }
    case "delete_custom_profile": {
      const profileId = args.profileId as string;
      setState((draft) => {
        draft.config.customProfiles = draft.config.customProfiles.filter(
          (item) => item.id !== profileId,
        );
        draft.detected = draft.detected.filter((item) => item.profileId !== profileId);
      });
      return getMockState();
    }
    case "set_bridge_enabled": {
      const profileId = args.profileId as string;
      const enabled = args.enabled as boolean;
      setState((draft) => {
        const over = overrideFor(draft.config, profileId);
        draft.config.profileOverrides[profileId] = { ...over, bridgeEnabled: enabled };
        draft.detected = draft.detected.map((item) =>
          item.profileId === profileId
            ? { ...item, bridgeEnabled: enabled, bridgeStatus: enabled ? "notConfigured" : "disabled" }
            : item,
        );
      });
      return getMockState();
    }
    case "pause_broadcasting":
      return mockInvoke("set_selection_mode", { mode: "paused" });
    case "resume_broadcasting": {
      const fallback: DashboardState["selection"]["mode"] =
        state.config.selection.pinnedProfileId ? "pinned" : "foreground";
      setState((draft) => applySelectionMode(draft, modeBeforePause ?? fallback));
      cancelClearSettle();
      if (state.connection.clearPending || state.connection.clearRequestedAt !== null) {
        // An authorized Resume supersedes the pending clear. The replacement
        // activity (not the clear) owns the remote presence now; do not claim a
        // clear acknowledgement or a no-op.
        setState((draft) => {
          draft.connection.clearPending = false;
          draft.connection.clearUnconfirmed = false;
          draft.connection.clearRequestedAt = null;
          draft.connection.publicationPending = false;
        });
      }
      return clone(state);
    }
    case "clear_activity": {
      // A retry after an unconfirmed clear has no local presence but the remote
      // state may still exist, so it must exercise the transport again.
      const remoteMayHold = state.presence !== null || state.connection.clearUnconfirmed;
      const requestedAt = now();
      cancelClearSettle();
      if (!remoteMayHold) {
        setState((draft) => {
          applySelectionMode(draft, "paused");
          draft.connection.clearRequestedAt = requestedAt;
          draft.connection.clearNoopAt = requestedAt;
          draft.connection.clearPending = false;
          draft.connection.clearUnconfirmed = false;
          draft.connection.publicationPending = false;
        });
        return clone(state);
      }
      const simulateFailure = failNextClearRequest;
      failNextClearRequest = false;
      setState((draft) => {
        applySelectionMode(draft, "paused");
        draft.connection.lastSentAt = now();
        draft.connection.clearRequestedAt = requestedAt;
        draft.connection.clearPending = true;
        draft.connection.clearUnconfirmed = simulateFailure;
        draft.connection.publicationPending = true;
      });
      if (!simulateFailure) scheduleClearSettle();
      return clone(state);
    }
    case "set_startup_enabled": {
      const enabled = args.enabled as boolean;
      setState((draft) => {
        draft.config.startup.enabled = enabled;
        draft.environment.startupRegistered = enabled;
      });
      return getMockState();
    }
    case "reconnect_discord":
      setState((draft) => {
        draft.connection.state = "connecting";
        draft.connection.lastError = null;
      });
      window.setTimeout(() => {
        setState((draft) => {
          draft.connection.state = "mockReady";
          draft.connection.reconnectAttempt = 0;
        });
      }, 500);
      return undefined;
    case "get_logs":
      return getMockLogs(Number(args.limit ?? 200));
    case "open_discord_portal":
    case "open_bridge_folder":
    case "open_log_folder":
    case "show_window":
    case "quit_app":
      return undefined;
    default:
      throw new Error(`Unsupported development command: ${command}`);
  }
}
