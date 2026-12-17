// Development-only sample backend for browser UI verification. It is dynamically
// imported only when Vite reports DEV and the Tauri IPC bridge is absent.
// It is never used by the production desktop build.

import type {
  ActivityRecapView,
  ArtworkConfig,
  Config,
  CustomProfile,
  DashboardState,
  DetectedApp,
  InstalledCatalogView,
  LogEntry,
  LogsPayload,
  PresenceSnapshot,
  UniversalApp,
} from "../lib/types";
import type { UniversalAppDraft } from "../lib/bridge";
import { hasApprovedPackageRule, isAutomaticPackageKey } from "../lib/approvedApps";

const MINUTE = 60_000;
const now = () => Date.now();

const baseConfig: Config = {
  version: 2,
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
  idle: { enabled: false, timeoutSecs: 900 },
  idleDetection: { enabled: false, timeoutMinutes: 15 },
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
  universalApps: [],
  mutedApps: [],
  automation: { enabled: false, excludedPackageKeys: [] },
  backgroundPreview: { version: 1, background: false, startup: false, tray: false },
  discovery: { showRunningApps: true, maxRunningApps: 60, maxCatalogEntries: 500 },
  experience: { onboardingCompleted: false },
  checkForUpdates: true,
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
    appKey: null,
    source: "builtin",
    ...options,
  };
}

function universalProfileId(key: string): string {
  let hash = 0xcbf29ce484222325n;
  for (const byte of new TextEncoder().encode(key)) {
    hash ^= BigInt(byte);
    hash = BigInt.asUintN(64, hash * 0x100000001b3n);
  }
  return `u-${hash.toString(16).padStart(16, "0")}`;
}

function mockCatalog(): InstalledCatalogView {
  const timestamp = now();
  return {
    scannedAtMs: timestamp,
    partial: false,
    skipped: 3,
    errors: 0,
    error: null,
    entries: [
      {
        key: "exe:figma.exe#figma",
        displayName: "Figma",
        exeName: "Figma.exe",
        company: "Figma",
        productName: "Figma",
        packageFamily: null,
        source: "startMenu",
      },
      {
        key: "exe:blender.exe#blender-foundation",
        displayName: "Blender",
        exeName: "blender.exe",
        company: "Blender Foundation",
        productName: "Blender",
        packageFamily: null,
        source: "startMenu",
      },
      {
        key: "exe:obs64.exe#obs-project",
        displayName: "OBS Studio",
        exeName: "obs64.exe",
        company: "OBS Project",
        productName: "OBS Studio",
        packageFamily: null,
        source: "registry",
      },
      {
        key: "pkg:openai.codex_2p2nqsd0c76g0",
        displayName: "Codex",
        exeName: "ChatGPT.exe",
        company: "OpenAI",
        productName: "Codex",
        packageFamily: "openai.codex_2p2nqsd0c76g0",
        source: "startMenu",
      },
    ],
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
    running: [
      {
        key: "exe:opencode.exe",
        displayName: "OpenCode",
        exeName: "OpenCode.exe",
        category: "agent",
        configured: true,
        enabled: true,
        profileId: "opencode",
        source: "builtin",
        windowCount: 1,
        processCount: 3,
        foreground: true,
        sessionStartMs: timestamp - 24 * MINUTE,
        packageFamily: null,
        identity: "basenameOnly",
      },
      {
        key: "exe:code.exe",
        displayName: "Visual Studio Code",
        exeName: "Code.exe",
        category: "development",
        configured: true,
        enabled: true,
        profileId: "vscode",
        source: "builtin",
        windowCount: 2,
        processCount: 7,
        foreground: false,
        sessionStartMs: timestamp - 3 * 60 * MINUTE,
        packageFamily: null,
        identity: "verifiedMetadata",
      },
      {
        key: "exe:figma.exe",
        displayName: "Figma",
        exeName: "Figma.exe",
        category: "other",
        configured: false,
        enabled: false,
        profileId: null,
        source: "universal",
        windowCount: 1,
        processCount: 1,
        foreground: false,
        sessionStartMs: timestamp - 12 * MINUTE,
        packageFamily: null,
        identity: "verifiedMetadata",
      },
      {
        key: "exe:hermes agent.exe",
        displayName: "Hermes Agent",
        exeName: "Hermes Agent.exe",
        category: "agent",
        configured: true,
        enabled: true,
        profileId: "hermes",
        source: "builtin",
        windowCount: 1,
        processCount: 7,
        foreground: false,
        sessionStartMs: timestamp - 58 * 60 * MINUTE,
        packageFamily: null,
        identity: "verifiedMetadata",
      },
      {
        key: "exe:applemusic.exe",
        displayName: "Apple Music",
        exeName: "AppleMusic.exe",
        category: "other",
        configured: false,
        enabled: false,
        profileId: null,
        source: "universal",
        windowCount: 1,
        processCount: 1,
        foreground: false,
        sessionStartMs: timestamp - 100 * 60 * MINUTE,
        packageFamily: null,
        identity: "verifiedMetadata",
      },
      {
        key: "exe:zen.exe#mozilla-corporation",
        displayName: "Zen Browser",
        exeName: "zen.exe",
        category: "browser",
        configured: false,
        enabled: false,
        profileId: null,
        source: "universal",
        windowCount: 1,
        processCount: 4,
        foreground: false,
        sessionStartMs: timestamp - 6 * MINUTE,
        packageFamily: null,
        identity: "verifiedMetadata",
      },
    ],
    environment: {
      discordDetected: true,
      amwinDetected: true,
      startupRegistered: false,
      bridgeDirectoryDisplay: "%LOCALAPPDATA%\\SIGNAL\\profiles\\profile-daily\\bridge",
      version: "2.2.1",
      publicationScope: "Preview / mock build — live Discord publication disabled",
      livePublicationAvailable: false,
      liveConsentGranted: false,
      liveConsentAppId: null,
      publisherLeaseHeld: false,
      competingPublisherDetected: false,
      ownsRuntime: false,
      trayAvailable: false,
      startupChangeAllowed: false,
      automaticConnectionIntent: "off",
      dataDirectoryDisplay: "%LOCALAPPDATA%\\SIGNAL\\profiles\\profile-daily\\config",
    },
    timestamps: {
      lastDetectionAt: timestamp,
      lastUpdateAt: timestamp - 2 * MINUTE,
    },
  };
}

let state: DashboardState = makeSample();
let runningObservations = clone(state.running);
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
  draft.running = clone(runningObservations);
  mutator(draft);
  if (draft.config.automation.enabled && draft.connection.mode === "mock") {
    selectFixtureActivity(draft, true);
  }
  const revoked = state.config.universalApps.some((rule) =>
    rule.enabled && !draft.config.universalApps.some((next) => next.key === rule.key && next.enabled),
  );
  const excluded = draft.config.automation.enabled && draft.config.automation.excludedPackageKeys
    .some((key) => !state.config.automation.excludedPackageKeys.includes(key));
  if (state.presence && draft.connection.mode === "mock" && !draft.connection.clearPending &&
    (revoked || excluded || draft.config.automation.enabled !== state.config.automation.enabled)) {
    revocationClearPending = true;
    draft.connection.clearRequestedAt = now();
    draft.connection.clearPending = true;
    draft.connection.clearUnconfirmed = failNextClearRequest;
    failNextClearRequest = false;
    if (!draft.connection.clearUnconfirmed) scheduleClearSettle();
  }
  if (revocationClearPending && draft.connection.clearPending) {
    draft.presence = null;
    draft.selection.currentProfileId = null;
    draft.connection.publicationPending = true;
  }
  runningObservations = draft.running;
  if (!draft.config.discovery.showRunningApps) draft.running = [];
  state = draft;
  notify();
}

const CLEAR_SETTLE_MS = 1200;
const REVOCATION_SETTLE_MS = 140;
let clearSettleTimer: number | null = null;
let revocationClearPending = false;
let failNextClearRequest = false;
let failNextConfigSave = false;
let failNextPreviewSanitize = 0;
/** Mode active before an explicit pause. The resume command restores it. */
let modeBeforePause: DashboardState["selection"]["mode"] | null = null;

/**
 * Development mock only: the next clear that has a remote presence fails to
 * confirm, leaving clearUnconfirmed set until a later retry is acknowledged.
 */
export function failNextClear() {
  failNextClearRequest = true;
}

/** Test helper: make the next supported configuration call reject. */
export function failNextConfigSaveOnce() {
  failNextConfigSave = true;
}

/** Test helper: make the next draft-sanitizer call fail without exposing text. */
export function failNextPreviewSanitizeOnce() {
  failNextPreviewSanitize += 1;
}

/** Test helper: inject a full typed DashboardState snapshot (Vitest only). */
export function setMockSnapshot(next: DashboardState) {
  cancelClearSettle();
  revocationClearPending = false;
  state = clone(next);
  runningObservations = clone(next.running);
  if (next.presence) savedPresence = clone(next.presence);
  notify();
}

/** Synthetic package observation shared by UI contract fixtures. */
export async function addApprovedAppFixture(kind: "editor" | "viewer" = "editor") {
  const packageFamily = `fixture.${kind}_fixture123`;
  const key = `pkg:${packageFamily}`;
  const displayName = `Fixture ${kind}`;
  const exeName = `${kind}.exe`;
  const sessionStartMs = now() - 90_000;
  const snapshot = getMockState();
  snapshot.config.experience.onboardingCompleted = true;
  snapshot.running.push({
    key, displayName, packageFamily, sessionStartMs,
    exeName,
    category: "creative",
    configured: false,
    enabled: false,
    profileId: null,
    source: "universal",
    windowCount: 1,
    processCount: 1,
    foreground: false,
    identity: "verifiedPackage",
  });
  setMockSnapshot(snapshot);
  await mockInvoke("upsert_universal_app", {
    app: {
      key, displayName, existingEnabled: null,
      category: "creative",
      activityLabel: "Editing",
      enabled: true,
      priority: kind === "editor" ? 100 : 50,
      discordAppId: null,
      details: "Fixture text excluded from automatic activity",
      state: "Fixture state",
      showSessionTimer: true,
      artwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
    } satisfies UniversalAppDraft,
  });
  return { key, profileId: universalProfileId(key), displayName, sessionStartMs };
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
  const wasRevocation = revocationClearPending;
  revocationClearPending = false;
  setState((draft) => {
    draft.connection.clearPending = false;
    draft.connection.clearUnconfirmed = false;
    draft.connection.clearRequestedAt = null;
    draft.connection.clearAckAt = now();
    draft.connection.publicationPending = false;
    if (wasRevocation && !draft.config.automation.enabled) selectFixtureActivity(draft, false);
  });
}

function scheduleClearSettle() {
  if (clearSettleTimer !== null) return;
  clearSettleTimer = window.setTimeout(() => {
    clearSettleTimer = null;
    settleClear();
  }, revocationClearPending ? REVOCATION_SETTLE_MS : CLEAR_SETTLE_MS);
}

function appById(id: string): DetectedApp | undefined {
  return state.detected.find((item) => item.profileId === id);
}

function rejectFailedSave() {
  if (!failNextConfigSave) return;
  failNextConfigSave = false;
  throw new Error("Could not save configuration.");
}

function selectFixtureActivity(draft: DashboardState, approvedOnly: boolean) {
  const { config, selection } = draft;
  const mode = config.selection.mode;
  selection.mode = mode;
  selection.amwinAutoPaused = draft.environment.amwinDetected
    && config.compatibility.autoPauseWithAmwin;
  const candidates = draft.detected
    .filter((app) => {
      if (!app.enabled || !app.running || (app.sessionStartMs ?? 0) <= 0) return false;
      if (!approvedOnly) return true;
      const rule = config.universalApps.find((item) => item.key === app.appKey);
      const observed = draft.running.find((item) => item.profileId === app.profileId);
      return rule && hasApprovedPackageRule(config, rule, app.profileId)
        && observed?.identity === "verifiedPackage" && observed.packageFamily === rule.packageFamily
        && rule.exeNames.some((name) => name.toLowerCase() === observed.exeName.toLowerCase());
    })
    .sort((a, b) =>
      b.priority - a.priority || (b.sessionStartMs ?? 0) - (a.sessionStartMs ?? 0) ||
      a.profileId.localeCompare(b.profileId),
    );
  let selected: DetectedApp | undefined;
  let source: PresenceSnapshot["source"] = mode;
  if (mode !== "paused" && !selection.amwinAutoPaused && (!selection.idle || mode === "pinned")) {
    if (mode === "pinned") {
      selected = candidates.find((app) => app.profileId === config.selection.pinnedProfileId);
    } else if (mode === "activeAgent") {
      selected = candidates.find((app) => app.category === "agent");
    } else if (mode === "priority") {
      selected = candidates[0];
    } else {
      selected = candidates.find((app) => app.foreground);
      if (!selected && config.selection.fallbackToPriority) {
        selected = candidates[0];
        source = "priority";
      }
    }
  }

  selection.currentProfileId = selected?.profileId ?? null;
  selection.source = selected ? source : mode === "paused" ? "paused" : null;
  selection.reason = mode === "paused" ? "Publishing is paused"
    : selection.amwinAutoPaused ? "AMWin-RP compatibility paused preview"
    : selection.idle && mode !== "pinned" ? "System is idle"
    : selected ? (mode === "pinned" ? "Pinned by you" : approvedOnly ? "Approved application selected" : "Legacy selection")
    : mode === "pinned" ? (approvedOnly ? "Pinned application is unavailable for approved-app preview" : "Pinned application is not running")
    : approvedOnly ? "No eligible approved application" : "No eligible application";

  draft.presence = selected ? presenceForIn(draft, selected.profileId, source) : null;
  if (mode !== "paused") savedPresence = draft.presence;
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
    draft.selection.currentProfileId = null;
    draft.selection.source = "paused";
    draft.selection.reason = "Publishing is paused";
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
  const universal = config.universalApps.find((item) => item.key === app.appKey);
  const automatic = config.automation.enabled && dashboard.connection.mode === "mock";
  const displayName = automatic
    ? (validDisplayName?.replace(/\b[A-Za-z]:[\\/][^\r\n]*/g, "[path hidden]") ?? "In use")
    : validDisplayName ?? app.activityLabel;
  return {
    profileId,
    displayName,
    category: app.category,
    capability: automatic ? "L1" : app.capability,
    activity: {
      name: automatic ? (validDisplayName ? displayName : undefined) : validDisplayName ?? undefined,
      details: automatic ? "In use" : over.details ?? universal?.details ?? custom?.details ?? app.activityLabel,
      state: automatic ? undefined : over.state ?? universal?.state ?? custom?.state ?? undefined,
      timestamps: (over.showSessionTimer ?? universal?.showSessionTimer ?? custom?.showSessionTimer ?? true)
        ? { start: Math.floor(start / 1000) }
        : undefined,
      assets: automatic ? undefined : mockArtworkFor(config, profileId, app.displayName),
    },
    discordAppId: automatic ? null : over.discordAppId ?? universal?.discordAppId ?? custom?.discordAppId ?? config.discord.appId,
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
  revocationClearPending = false;
  failNextClearRequest = false;
  failNextConfigSave = false;
  failNextPreviewSanitize = 0;
  modeBeforePause = null;
  state = makeSample();
  runningObservations = clone(state.running);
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

/** Browser-fixture mirror of the native intent evaluation (no lease or
 * process observation exists in the sample backend, so a granted consent
 * with a Live preference waits for observation rather than arming). */
function mockIntent(current: DashboardState): DashboardState["environment"]["automaticConnectionIntent"] {
  if (!current.environment.liveConsentGranted) {
    return current.config.backgroundPreview.background ? "unavailable" : "off";
  }
  if (!current.environment.livePublicationAvailable) return "unavailable";
  if (!current.config.discord.appId || current.config.discord.appId !== current.environment.liveConsentAppId) {
    return "withheld";
  }
  if (current.config.discord.mode !== "live") return "off";
  if (current.selection.mode === "paused") return "withheld";
  return "waitingForObservation";
}

export function getMockState(): DashboardState {
  // A dashboard read is not a transport acknowledgement. Pending clears settle
  // only from the simulated acknowledgement timer.
  return clone(state);
}

function localDateKey(date: Date): string {
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

let mockRecapCleared = false;

function mockRecapView(): ActivityRecapView {
  const today = new Date();
  const samples: Array<Array<{ appId: string; label: string; seconds: number }>> = [
    [{ appId: "opencode", label: "OpenCode", seconds: 1800 }],
    [
      { appId: "opencode", label: "OpenCode", seconds: 3600 },
      { appId: "vscode", label: "Visual Studio Code", seconds: 1800 },
    ],
    [],
    [{ appId: "blender", label: "Blender", seconds: 7200 }],
    [{ appId: "vscode", label: "Visual Studio Code", seconds: 3600 }],
    [
      { appId: "opencode", label: "OpenCode", seconds: 5400 },
      { appId: "vscode", label: "Visual Studio Code", seconds: 3600 },
    ],
    [
      { appId: "opencode", label: "OpenCode", seconds: 2400 },
      { appId: "vscode", label: "Visual Studio Code", seconds: 900 },
      { appId: "blender", label: "Blender", seconds: 423 },
    ],
  ];
  const days = samples.map((apps, index) => {
    const date = new Date(today.getFullYear(), today.getMonth(), today.getDate() - (6 - index));
    const effective = mockRecapCleared ? [] : apps;
    return {
      date: localDateKey(date),
      seconds: effective.reduce((sum, app) => sum + app.seconds, 0),
      apps: effective,
    };
  });
  const aggregate = (rows: ActivityRecapView["days"]) => {
    const byApp = new Map<string, ActivityRecapView["appsToday"][number]>();
    for (const day of rows) {
      for (const app of day.apps) {
        const existing = byApp.get(app.appId);
        if (existing) existing.seconds += app.seconds;
        else byApp.set(app.appId, { ...app });
      }
    }
    return [...byApp.values()].sort((a, b) => b.seconds - a.seconds);
  };
  const todayRow = days[days.length - 1]!;
  return {
    todaySeconds: todayRow.seconds,
    last7Seconds: days.reduce((sum, day) => sum + day.seconds, 0),
    days,
    appsToday: aggregate([todayRow]),
    appsLast7: aggregate(days),
  };
}

export function getMockLogs(limit: number): LogsPayload {
  return {
    entries: mockLogs.slice(-limit).map((entry) => clone(entry)),
    fileDisplay: "%LOCALAPPDATA%\\SIGNAL\\profiles\\profile-daily\\logs\\signal.log",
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
      if (JSON.stringify(config.automation) !== JSON.stringify(state.config.automation)
        || JSON.stringify(config.universalApps) !== JSON.stringify(state.config.universalApps)) {
        throw new Error("Application rules or preview policy changed. Reload settings before saving.");
      }
      const background = config.backgroundPreview === undefined
        ? baseConfig.backgroundPreview
        : config.backgroundPreview;
      const savedBackground = state.config.backgroundPreview;
      if (background?.version !== savedBackground.version
        || (background.background === undefined ? false : background.background) !== savedBackground.background
        || (background.startup === undefined ? false : background.startup) !== savedBackground.startup
        || (background.tray === undefined ? false : background.tray) !== savedBackground.tray
        || Object.keys(background).some((key) => !Object.hasOwn(baseConfig.backgroundPreview, key))) {
        throw new Error("Background preview preferences changed. Reload settings before saving.");
      }
      if (config.startup.enabled !== state.config.startup.enabled) {
        throw new Error("Startup registration can only be changed with the Start SIGNAL with Windows toggle.");
      }
      rejectFailedSave();
      setState((draft) => {
        const wasLiveArmed = draft.environment.livePublicationAvailable && draft.connection.mode === "live";
        draft.config = clone(config);
        draft.config.backgroundPreview = clone(savedBackground);
        draft.config.discord.mode =
          wasLiveArmed && config.discord.mode === "live" ? "live" : "mock";
        if (draft.selection.mode === "paused") {
          draft.config.selection.mode = "paused";
        }
        draft.connection.mode = draft.config.discord.mode;
        draft.connection.appIdConfigured = draft.config.discord.appId !== null;
        if (draft.config.discord.appId !== draft.environment.liveConsentAppId) {
          draft.environment.liveConsentGranted = false;
        }
        draft.environment.automaticConnectionIntent = mockIntent(draft);
        draft.connection.lastError = null;
        draft.selection.mode = draft.config.selection.mode;
        draft.selection.pinnedProfileId = draft.config.selection.pinnedProfileId;
        draft.detected = draft.detected.map((item) => {
          const over = overrideFor(draft.config, item.profileId);
          return {
            ...item,
            enabled: over.enabled ?? item.enabled,
            priority: over.priority ?? item.priority,
            bridgeEnabled: over.bridgeEnabled,
          };
        });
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
          draft.selection.currentProfileId = null;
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
    case "set_background_preview": {
      const { preference, enabled } = args;
      if ((preference !== "background" && preference !== "startup" && preference !== "tray")
        || typeof enabled !== "boolean") {
        throw new Error("Invalid background preview preference.");
      }
      rejectFailedSave();
      state.config.backgroundPreview[preference] = enabled;
      state.environment.automaticConnectionIntent = mockIntent(state);
      notify();
      return getMockState();
    }
    case "set_approved_app_automation": {
      rejectFailedSave();
      if (typeof args.enabled !== "boolean" || state.environment.livePublicationAvailable) {
        throw new Error("Approved-app selection is available in offline preview.");
      }
      setState((draft) => {
        const wasAutomatic = draft.config.automation.enabled;
        draft.config.automation.enabled = args.enabled as boolean;
        if (wasAutomatic && !draft.config.automation.enabled && draft.selection.mode !== "paused") {
          selectFixtureActivity(draft, false);
        }
      });
      return getMockState();
    }
    case "set_automatic_exclusion": {
      rejectFailedSave();
      const key = args.key;
      if (typeof key !== "string" || !isAutomaticPackageKey(key) || typeof args.excluded !== "boolean"
        || (args.excluded && !state.config.universalApps.some((rule) => rule.key === key))) {
        throw new Error("Choose a saved application package.");
      }
      const keys = new Set(state.config.automation.excludedPackageKeys);
      if (args.excluded) keys.add(key);
      else keys.delete(key);
      if (keys.size > 200) throw new Error("Provide at most 200 canonical package keys.");
      setState((draft) => {
        draft.config.automation.excludedPackageKeys = [...keys].sort();
      });
      return getMockState();
    }
    case "set_selection_mode": {
      const mode = args.mode as DashboardState["selection"]["mode"];
      if (mode !== "paused") rejectFailedSave();
      if (mode === "pinned" && !state.config.selection.pinnedProfileId) {
        throw new Error("Choose an application to pin first.");
      }
      setState((draft) => {
        if (draft.selection.mode === "paused" && mode !== "paused") return;
        applySelectionMode(draft, mode);
      });
      return getMockState();
    }
    case "pin_profile": {
      const profileId = (args.profileId as string | null) ?? null;
      rejectFailedSave();
      if (profileId && !appById(profileId)?.enabled) {
        throw new Error("Enable the application before pinning it.");
      }
      if (profileId && state.config.automation.enabled
        && !state.config.universalApps.some((rule) =>
          universalProfileId(rule.key) === profileId && hasApprovedPackageRule(state.config, rule, profileId),
        )) {
        throw new Error("This profile is unavailable for approved-app preview.");
      }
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
          draft.selection.currentProfileId = target?.running ? profileId : null;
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
      rejectFailedSave();
      const profileId = args.profileId as string;
      const enabled = args.enabled as boolean;
      const known =
        state.detected.some((item) => item.profileId === profileId) ||
        state.config.universalApps.some((item) => universalProfileId(item.key) === profileId) ||
        state.config.customProfiles.some((item) => item.id === profileId);
      if (!known) {
        throw new Error("Unknown application profile.");
      }
      setState((draft) => {
        draft.detected = draft.detected.map((item) =>
          item.profileId === profileId ? { ...item, enabled } : item,
        );
        const universal = draft.config.universalApps.find(
          (item) => universalProfileId(item.key) === profileId,
        );
        if (universal) {
          universal.enabled = enabled;
          draft.running = draft.running.map((item) =>
            item.profileId === profileId ? { ...item, enabled } : item,
          );
        } else {
          const custom = draft.config.customProfiles.find((item) => item.id === profileId);
          if (custom) {
            custom.enabled = enabled;
          } else {
            const over = overrideFor(draft.config, profileId);
            draft.config.profileOverrides[profileId] = { ...over, enabled };
          }
        }
        if (!draft.config.automation.enabled && !enabled && draft.config.selection.pinnedProfileId === profileId) {
          draft.config.selection.pinnedProfileId = null;
          draft.selection.pinnedProfileId = null;
          if (draft.config.selection.mode === "pinned") {
            draft.config.selection.mode = "foreground";
            draft.selection.mode = "foreground";
          }
        }
        if (!enabled && draft.selection.currentProfileId === profileId) {
          draft.presence = null;
          draft.selection.currentProfileId = null;
          draft.selection.source = null;
        }
      });
      return getMockState();
    }
    case "set_profile_priority": {
      rejectFailedSave();
      const profileId = args.profileId as string;
      const priority = args.priority as number;
      setState((draft) => {
        draft.detected = draft.detected.map((item) =>
          item.profileId === profileId ? { ...item, priority } : item,
        );
        const universal = draft.config.universalApps.find(
          (item) => universalProfileId(item.key) === profileId,
        );
        if (universal) {
          universal.priority = priority;
          return;
        }
        const over = overrideFor(draft.config, profileId);
        draft.config.profileOverrides[profileId] = { ...over, priority };
      });
      return getMockState();
    }
    case "move_profile_priority": {
      rejectFailedSave();
      const profileId = args.profileId as string;
      const direction = args.direction as "up" | "down";
      if (direction !== "up" && direction !== "down") {
        throw new Error("Invalid priority direction.");
      }
      setState((draft) => {
        const ordered = [...draft.detected].sort(
          (a, b) =>
            b.priority - a.priority ||
            a.displayName.toLowerCase().localeCompare(b.displayName.toLowerCase()) ||
            a.profileId.localeCompare(b.profileId),
        );
        const ids = ordered.map((item) => item.profileId);
        const index = ids.indexOf(profileId);
        if (index < 0) throw new Error("Unknown application profile.");
        const target = direction === "up" ? index - 1 : index + 1;
        if (target < 0 || target >= ids.length) return;
        [ids[index], ids[target]] = [ids[target]!, ids[index]!];
        const span = 1000;
        const priorityById = new Map<string, number>();
        ids.forEach((id, rank) => {
          priorityById.set(id, span - Math.floor((rank * span) / Math.max(1, ids.length - 1)));
        });
        draft.detected = draft.detected.map((item) => ({
          ...item,
          priority: priorityById.get(item.profileId) ?? item.priority,
        }));
        for (const item of draft.detected) {
          const priority = item.priority;
          const universal = draft.config.universalApps.find(
            (rule) => universalProfileId(rule.key) === item.profileId,
          );
          if (universal) {
            universal.priority = priority;
            continue;
          }
          const custom = draft.config.customProfiles.find(
            (rule) => rule.id === item.profileId,
          );
          if (custom) {
            custom.priority = priority;
            continue;
          }
          const over = overrideFor(draft.config, item.profileId);
          draft.config.profileOverrides[item.profileId] = { ...over, priority };
        }
      });
      return getMockState();
    }
    case "mute_observed_app":
    case "unmute_observed_app": {
      rejectFailedSave();
      const rawKey = args.key;
      if (typeof rawKey !== "string") {
        throw new Error("Use a canonical application key to hide an observed app.");
      }
      const key = rawKey.trim().toLowerCase();
      if (
        !key ||
        /[\s\\/\u0000-\u001f]/.test(key) ||
        !(key.startsWith("pkg:") || key.startsWith("exe:"))
      ) {
        throw new Error("Use a canonical application key to hide an observed app.");
      }
      setState((draft) => {
        if (!Array.isArray(draft.config.mutedApps)) draft.config.mutedApps = [];
        if (command === "mute_observed_app") {
          if (!draft.config.mutedApps.includes(key)) {
            if (draft.config.mutedApps.length >= 256) {
              throw new Error("At most 256 muted applications are supported.");
            }
            draft.config.mutedApps.push(key);
          }
        } else {
          draft.config.mutedApps = draft.config.mutedApps.filter((item) => item !== key);
        }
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
          source: "custom",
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
    case "upsert_universal_app": {
      rejectFailedSave();
      const draft = args.app as UniversalAppDraft;
      const profileId = universalProfileId(draft.key);
      const observation =
        runningObservations.find((item) => item.key === draft.key) ??
        mockCatalog().entries.find((item) => item.key === draft.key);
      const existing = state.config.universalApps.find((item) => item.key === draft.key);
      if (isAutomaticPackageKey(draft.key) && (existing?.enabled ?? null) !== (draft.existingEnabled ?? null)) {
        throw new Error("Application approval changed. Reload the rule before saving.");
      }
      const observedExe = observation?.exeName ?? "app.exe";
      const observedPackage = observation?.packageFamily ?? null;
      const observedCompany =
        observation && "company" in observation ? observation.company : null;
      const rule: UniversalApp = {
        key: draft.key,
        displayName: draft.displayName,
        exeNames: existing?.exeNames ?? [observedExe.toLowerCase()],
        packageFamily: existing?.packageFamily ?? observedPackage,
        company: existing?.company ?? observedCompany,
        installDirHint: existing?.installDirHint ?? null,
        category: draft.category,
        activityLabel: draft.activityLabel,
        enabled: draft.enabled,
        priority: draft.priority,
        discordAppId: draft.discordAppId,
        details: draft.details,
        state: draft.state,
        showSessionTimer: draft.showSessionTimer,
        artwork: draft.artwork,
        iconUrl: draft.iconUrl ?? null,
        buttons: draft.buttons ?? [],
        addedAtMs: existing?.addedAtMs ?? now(),
      };
      setState((next) => {
        const index = next.config.universalApps.findIndex((item) => item.key === rule.key);
        if (index >= 0) next.config.universalApps[index] = rule;
        else next.config.universalApps.push(rule);
        next.running = next.running.map((item) =>
          item.key === rule.key
            ? { ...item, configured: true, enabled: rule.enabled, profileId }
            : item,
        );
        const runningMatch = next.running.find((item) => item.key === rule.key);
        const detected = app(profileId, rule.displayName, rule.category, {
          priority: rule.priority,
          enabled: rule.enabled,
          running: Boolean(runningMatch),
          processCount: runningMatch?.processCount ?? 0,
          sessionStartMs: runningMatch?.sessionStartMs ?? null,
          foreground: runningMatch?.foreground ?? false,
          appKey: rule.key,
          source: "universal",
          activityLabel: rule.activityLabel,
        });
        next.detected = [
          ...next.detected.filter((item) => item.profileId !== profileId),
          detected,
        ];
      });
      return getMockState();
    }
    case "delete_universal_app": {
      rejectFailedSave();
      const key = args.key as string;
      const profileId = universalProfileId(key);
      setState((next) => {
        next.config.universalApps = next.config.universalApps.filter(
          (item) => item.key !== key,
        );
        next.running = next.running.map((item) =>
          item.key === key
            ? { ...item, configured: false, enabled: false, profileId: null }
            : item,
        );
        next.detected = next.detected.filter((item) => item.profileId !== profileId);
        if (!next.config.automation.enabled && next.config.selection.pinnedProfileId === profileId) {
          next.config.selection.pinnedProfileId = null;
          next.selection.pinnedProfileId = null;
          if (next.config.selection.mode === "pinned") {
            next.config.selection.mode = "foreground";
            next.selection.mode = "foreground";
          }
        }
      });
      return getMockState();
    }
    case "complete_onboarding": {
      setState((next) => {
        next.config.experience.onboardingCompleted = true;
      });
      return getMockState();
    }
    case "list_installed_apps":
      return mockCatalog();
    case "get_app_icon":
      return { key: args.key as string, dataUrl: null, width: 0, height: 0 };
    case "activate_live_publication":
      throw new Error("Live publication is not available in the sample backend.");
    case "grant_live_consent": {
      if (!state.config.discord.appId) {
        throw new Error("Add a public Discord application ID before granting live consent.");
      }
      state.environment.liveConsentGranted = true;
      state.environment.liveConsentAppId = state.config.discord.appId;
      state.environment.automaticConnectionIntent = mockIntent(state);
      notify();
      return getMockState();
    }
    case "revoke_live_consent": {
      state.environment.liveConsentGranted = false;
      state.environment.liveConsentAppId = null;
      state.config.discord.mode = "mock";
      state.connection.mode = "mock";
      state.environment.automaticConnectionIntent = mockIntent(state);
      notify();
      return getMockState();
    }
    case "sanitize_activity_preview": {
      if (failNextPreviewSanitize > 0) {
        failNextPreviewSanitize -= 1;
        throw new Error("Preview sanitizer unavailable");
      }
      const redact = (value: unknown): string | null => {
        if (typeof value !== "string" || !value.trim()) return null;
        return value
          .replace(/"[A-Za-z]:\\[^"]*"/g, "[path hidden]")
          .replace(/\b[A-Za-z]:\\[^\r\n]*/g, "[path hidden]")
          .replace(/\{[a-zA-Z]+\}/g, "");
      };
      const activityLabel = redact(args.activityLabel);
      return {
        displayName: redact(args.displayName) ?? activityLabel,
        details: redact(args.details) ?? activityLabel,
        state: redact(args.state),
        largeText: redact(args.largeText),
        smallText: redact(args.smallText),
      };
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
      if (!revocationClearPending) cancelClearSettle();
      if (!revocationClearPending &&
        (state.connection.clearPending || state.connection.clearRequestedAt !== null)) {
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
          draft.connection.clearRequestedAt = null;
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
        if (!simulateFailure) draft.connection.lastSentAt = now();
        draft.connection.clearRequestedAt = requestedAt;
        draft.connection.clearPending = true;
        draft.connection.clearUnconfirmed = simulateFailure;
        draft.connection.publicationPending = true;
      });
      if (!simulateFailure) scheduleClearSettle();
      return clone(state);
    }
    case "set_startup_enabled": {
      const enabled = args.enabled;
      if (typeof enabled !== "boolean") {
        throw new Error("Invalid startup preference.");
      }
      if (!state.environment.startupChangeAllowed) {
        throw new Error("Startup registration requires a reusable LocalAppData profile.");
      }
      rejectFailedSave();
      state.config.startup.enabled = enabled;
      state.environment.startupRegistered = enabled;
      notify();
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
          if (revocationClearPending && draft.connection.clearPending) {
            draft.connection.clearUnconfirmed = false;
          }
        });
        if (revocationClearPending) scheduleClearSettle();
      }, 500);
      return undefined;
    case "get_activity_recap":
      return mockRecapView();
    case "clear_activity_recap":
      mockRecapCleared = true;
      return mockRecapView();
    case "get_logs":
      return getMockLogs(Number(args.limit ?? 200));
    case "check_for_updates": {
      const force = Boolean(args.force);
      const currentVersion = state.environment.version;
      if (!force && !state.config.checkForUpdates) {
        return {
          status: "unavailable",
          currentVersion,
          latestVersion: null,
          releaseUrl: null,
          checkedAt: null,
        };
      }
      return {
        status: "upToDate",
        currentVersion,
        latestVersion: currentVersion,
        releaseUrl: `https://github.com/Skiidig/SIGNAL/releases/tag/v${currentVersion}`,
        checkedAt: Date.now(),
      };
    }
    case "open_discord_portal":
    case "open_bridge_folder":
    case "open_log_folder":
    case "quit_app":
      return undefined;
    default:
      throw new Error(`Unsupported development command: ${command}`);
  }
}
