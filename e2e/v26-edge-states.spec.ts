// v2.6 Wave 1 (W8) — real-world frontend edge states.
//
// Scenarios A/B/D drive the production UI through a deterministic Tauri IPC
// shim installed with page.addInitScript (no src/ changes): the shim answers
// get_dashboard_state / get_logs / get_activity_recap / check_for_updates and
// the plugin:event|listen registration that @tauri-apps/api/event uses to
// subscribe to "signal:state", then a window.__signalTestEmit helper delivers
// full DashboardState snapshots to the registered handler, exactly like the
// native backend's signal:state emissions. Scenario C uses the default
// browser mock backend (no shim) to exercise icon-URL validation.
//
// Known mapping notes (verified against this tree, applied below):
// - App.tsx TopbarStatusPill collapses live backoff/error to
//   "Live · Needs attention" and any other non-ready live state (incl.
//   disconnected) to "Live · Connecting". The granular labels
//   "Live · Disconnected" / "Live · Waiting to retry" are rendered by
//   Overview's transportStatus (and DiscordPreviewCard.liveStatePill), so
//   scenario B asserts those strings on the Overview status line.
// - The frontend https-URL validator (isValidHttpsIconUrl) rejects http: and
//   javascript: URLs inline, but does not special-case loopback IPs the way
//   the Rust validator does; https://127.0.0.1/... instead fails cleanly via
//   the icon preview load-error hint. Scenario C asserts "flagged" as either
//   signal, with zero pageerrors either way.
import { expect, test, type Page } from "@playwright/test";
import type {
  ConnectionInfo,
  DashboardState,
  DetectedApp,
  PresenceSnapshot,
  RunningApp,
} from "../src/lib/types";
import { DEFAULT_DISCORD_APPLICATION_ID } from "../src/lib/types";

const APP_ID = DEFAULT_DISCORD_APPLICATION_ID;
const MINUTE = 60_000;

// ---------------------------------------------------------------------------
// Live-state fixture builders (Node side; plain serializable snapshots)
// ---------------------------------------------------------------------------

const ARTWORK_KEY: Record<string, string> = {
  opencode: "app_opencode",
  vscode: "app_vscode",
  blender: "app_blender",
};

function detectedApp(
  profileId: string,
  displayName: string,
  category: DetectedApp["category"],
  options: Partial<DetectedApp> = {},
): DetectedApp {
  return {
    profileId,
    displayName,
    category,
    activityLabel: category === "agent" ? "AI coding agent" : "In use",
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
    recommendedArtworkKey: ARTWORK_KEY[profileId] ?? null,
    appKey: null,
    source: "builtin",
    ...options,
  };
}

function runningApp(
  profileId: string,
  displayName: string,
  exeName: string,
  category: RunningApp["category"],
  options: Partial<RunningApp> = {},
): RunningApp {
  return {
    key: `exe:${exeName.toLowerCase()}`,
    displayName,
    exeName,
    category,
    configured: true,
    enabled: true,
    profileId,
    source: "builtin",
    windowCount: 1,
    processCount: 2,
    foreground: false,
    sessionStartMs: null,
    packageFamily: null,
    identity: "basenameOnly",
    ...options,
  };
}

interface LiveSpec {
  now: number;
  profileId: string;
  displayName: string;
  category: PresenceSnapshot["category"];
  foreground?: boolean;
}

/** Settled, delivered live snapshot; tests mutate connection/presence after. */
function makeLiveState(spec: LiveSpec): DashboardState {
  const { now, profileId, displayName, category } = spec;
  const sessionStartMs = now - 24 * MINUTE;
  const presence: PresenceSnapshot = {
    profileId,
    displayName,
    category,
    capability: "L1",
    activity: {
      name: displayName,
      details: category === "agent" ? "AI coding agent" : "In use",
      timestamps: { start: Math.floor(sessionStartMs / 1000) },
      assets: { largeImage: ARTWORK_KEY[profileId] ?? "signal_neutral", largeText: displayName },
    },
    discordAppId: APP_ID,
    source: "foreground",
    sessionStartMs,
    updatedAtMs: now,
    model: null,
    reasoning: null,
  };
  const connection: ConnectionInfo = {
    state: "ready",
    mode: "live",
    appIdConfigured: true,
    connectedAppId: APP_ID,
    lastError: null,
    nextAttemptAt: null,
    queued: false,
    rateLimited: false,
    reconnectAttempt: 0,
    lastSentAt: now,
    clearPending: false,
    clearUnconfirmed: false,
    clearRequestedAt: null,
    clearAckAt: null,
    clearNoopAt: null,
    publicationPending: false,
    dynamicName: "unknown",
    lastAckedName: displayName,
  };
  return {
    config: {
      version: 2,
      discord: {
        mode: "live",
        appId: APP_ID,
        clearOnExit: true,
        neutralArtwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
      },
      selection: {
        mode: "foreground",
        pinnedProfileId: null,
        switchDebounceMs: 1200,
        fallbackToPriority: true,
      },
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
      compatibility: { autoPauseWithAmwin: false },
      appearance: { density: "compact", motion: "system" },
      diagnostics: { logLevel: "info", retainEntries: 200 },
      profileOverrides: {},
      customProfiles: [],
      universalApps: [],
      mutedApps: [],
      autoShowMode: "manual",
      smartAutoIncludeBrowsers: false,
      autoShowOverrides: {},
      discovery: { showRunningApps: true, maxRunningApps: 60, maxCatalogEntries: 500 },
      experience: { onboardingCompleted: true },
      checkForUpdates: false,
    },
    configIssues: [],
    connection,
    presence,
    selection: {
      mode: "foreground",
      pinnedProfileId: null,
      currentProfileId: profileId,
      source: "foreground",
      reason: "Foreground application",
      idle: false,
      amwinAutoPaused: false,
    },
    detected: [
      detectedApp("opencode", "OpenCode", "agent", {
        priority: 100,
        running: true,
        processCount: 3,
        sessionStartMs,
        foreground: profileId === "opencode",
      }),
      detectedApp("vscode", "Visual Studio Code", "development", {
        priority: 60,
        running: true,
        processCount: 7,
        sessionStartMs: now - 3 * 60 * MINUTE,
        foreground: profileId === "vscode",
      }),
      detectedApp("blender", "Blender", "creative", {
        priority: 55,
        running: true,
        processCount: 2,
        sessionStartMs: now - 30 * MINUTE,
        foreground: profileId === "blender",
      }),
    ],
    running: [
      runningApp("opencode", "OpenCode", "OpenCode.exe", "agent", {
        foreground: profileId === "opencode",
        sessionStartMs,
      }),
      runningApp("vscode", "Visual Studio Code", "Code.exe", "development", {
        foreground: profileId === "vscode",
        sessionStartMs: now - 3 * 60 * MINUTE,
      }),
      runningApp("blender", "Blender", "Blender.exe", "creative", {
        foreground: profileId === "blender",
        sessionStartMs: now - 30 * MINUTE,
      }),
    ],
    environment: {
      discordDetected: true,
      amwinDetected: false,
      startupRegistered: false,
      bridgeDirectoryDisplay: "%LOCALAPPDATA%\\SIGNAL\\bridge",
      version: "2.5.0",
      publicationScope: "Live (test shim)",
      livePublicationAvailable: true,
      liveConsentGranted: true,
      liveConsentAppId: APP_ID,
      publisherLeaseHeld: true,
      competingPublisherDetected: false,
      ownsRuntime: true,
      trayAvailable: false,
      startupChangeAllowed: false,
      automaticConnectionIntent: "eligible",
      dataDirectoryDisplay: "%LOCALAPPDATA%\\SIGNAL\\config",
    },
    timestamps: { lastDetectionAt: now, lastUpdateAt: now },
  };
}

// ---------------------------------------------------------------------------
// Tauri IPC shim (self-contained: serialized by Playwright, no closures)
// ---------------------------------------------------------------------------

function installSignalShim(initialState: DashboardState): void {
  const w = window as unknown as Record<string, unknown>;
  let current: DashboardState = structuredClone(initialState);
  const callbacks = new Map<number, { cb: (payload: unknown) => void; once: boolean }>();
  const listeners = new Map<string, { handlerId: number; eventId: number }>();
  let nextCallbackId = 1;
  let nextEventId = 1;

  const clone = <T,>(value: T): T => structuredClone(value);

  function runCallback(id: number, payload: unknown): void {
    const entry = callbacks.get(id);
    if (!entry) return;
    if (entry.once) callbacks.delete(id);
    entry.cb(payload);
  }

  const recap = {
    todaySeconds: 0,
    last7Seconds: 0,
    days: [],
    appsToday: [],
    appsLast7: [],
  };

  async function shimInvoke(
    cmd: string,
    args: Record<string, unknown> = {},
  ): Promise<unknown> {
    switch (cmd) {
      case "get_dashboard_state":
        return clone(current);
      case "get_logs":
        return {
          entries: [],
          fileDisplay: "%LOCALAPPDATA%\\SIGNAL\\logs\\signal.log",
          logLevel: "info",
        };
      case "get_activity_recap":
      case "clear_activity_recap":
        return clone(recap);
      case "check_for_updates":
        return {
          available: false,
          status: "unavailable",
          currentVersion: "2.5.0",
          latestVersion: null,
          releaseUrl: null,
          checkedAt: null,
        };
      case "list_installed_apps":
        return {
          entries: [],
          scannedAtMs: Date.now(),
          partial: false,
          skipped: 0,
          errors: 0,
          error: null,
        };
      case "get_app_icon":
        return { key: typeof args.key === "string" ? args.key : "", dataUrl: null, width: 0, height: 0 };
      case "plugin:event|listen": {
        const event = typeof args.event === "string" ? args.event : "";
        const handlerId = Number(args.handler);
        const eventId = nextEventId++;
        listeners.set(event, { handlerId, eventId });
        return eventId;
      }
      case "plugin:event|unlisten": {
        const event = typeof args.event === "string" ? args.event : "";
        const existing = listeners.get(event);
        if (existing && existing.eventId === Number(args.eventId)) listeners.delete(event);
        return null;
      }
      case "plugin:event|emit":
      case "plugin:event|emit_to":
        return null;
      case "sanitize_activity_preview": {
        const str = (value: unknown): string | null => (typeof value === "string" ? value : null);
        const rawButtons = Array.isArray(args.buttons) ? args.buttons : [];
        const buttons = rawButtons
          .slice(0, 2)
          .map((button) => {
            const record = (button ?? {}) as Record<string, unknown>;
            const label = typeof record.label === "string" ? record.label : "";
            const url = typeof record.url === "string" ? record.url : "";
            return label && url.startsWith("https://") ? { label, url } : null;
          })
          .filter((button): button is { label: string; url: string } => button !== null);
        return {
          displayName: str(args.displayName),
          details: str(args.details),
          state: str(args.state),
          largeText: str(args.largeText),
          smallText: str(args.smallText),
          buttons,
        };
      }
      case "update_config": {
        if (args.config && typeof args.config === "object") {
          current = { ...current, config: clone(args.config) as DashboardState["config"] };
        }
        return clone(current);
      }
      default:
        // Every other bridge command the shell may issue returns the current
        // authoritative snapshot (pause/resume/pin/etc. are not exercised here).
        return clone(current);
    }
  }

  w.__TAURI_INTERNALS__ = {
    invoke: shimInvoke,
    transformCallback: (cb: (payload: unknown) => void, once = false): number => {
      const id = nextCallbackId++;
      callbacks.set(id, { cb, once: Boolean(once) });
      return id;
    },
    unregisterCallback: (id: number): void => {
      callbacks.delete(id);
    },
    runCallback,
  };
  w.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: (event: string, eventId: number): void => {
      const existing = listeners.get(event);
      if (existing && existing.eventId === eventId) listeners.delete(event);
    },
  };
  w.__signalTestReady = (): boolean => listeners.has("signal:state");
  w.__signalTestGetState = (): DashboardState => clone(current);
  w.__signalTestEmit = (next: DashboardState): void => {
    current = clone(next);
    for (const [event, listener] of listeners) {
      runCallback(listener.handlerId, {
        event,
        id: listener.eventId,
        payload: clone(current),
      });
    }
  };
}

// ---------------------------------------------------------------------------
// Playwright helpers
// ---------------------------------------------------------------------------

function watchPageErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  return errors;
}

async function expectNoHorizontalOverflow(page: Page, label: string): Promise<void> {
  const overflow = await page.evaluate(() => {
    const root = document.documentElement;
    return Math.max(root.scrollWidth, document.body.scrollWidth) - window.innerWidth;
  });
  expect(overflow, `${label} should not overflow horizontally`).toBeLessThanOrEqual(1);
}

function topbarPill(page: Page) {
  return page.locator(".topbar-status .pill");
}

function overviewStatus(page: Page) {
  return page.locator(".now-status .status-text");
}

function previewCard(page: Page) {
  return page.locator('[aria-label="Discord Rich Presence preview"]').first();
}

async function emitState(page: Page, next: DashboardState): Promise<void> {
  await expect
    .poll(
      async () =>
        page.evaluate(() => {
          const w = window as unknown as { __signalTestReady?: () => boolean };
          return w.__signalTestReady?.() ?? false;
        }),
      { timeout: 5_000, intervals: [50, 100, 250] },
    )
    .toBe(true);
  await page.evaluate((state) => {
    const w = window as unknown as { __signalTestEmit?: (next: unknown) => void };
    w.__signalTestEmit?.(state);
  }, next);
}

async function openShimOverview(page: Page, initial: DashboardState): Promise<void> {
  await page.addInitScript(installSignalShim, initial);
  await page.goto("/");
  await page.addStyleTag({
    content: "*,*::before,*::after{animation-duration:0s!important;transition-duration:0s!important}",
  });
  await expect(page.getByRole("heading", { level: 1, name: "Overview" })).toBeVisible();
}

async function dismissIntro(page: Page): Promise<void> {
  const intro = page.getByRole("dialog", { name: /Your activity. Your presence./ });
  if (await intro.isVisible().catch(() => false)) {
    await intro.getByRole("button", { name: "Continue" }).click();
    await expect(intro).toBeHidden();
  }
}

// ---------------------------------------------------------------------------
// Scenario A — rapid app switch: Live · Syncing -> Live · Connected
// ---------------------------------------------------------------------------

test("A: rapid app switch shows Live · Syncing then settles to Live · Connected", async ({
  page,
}) => {
  const pageErrors = watchPageErrors(page);
  const now = Date.now();
  const settled = makeLiveState({
    now,
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
  });
  await openShimOverview(page, settled);

  // Settled delivery: topbar Connected, Overview Delivered, OpenCode preview.
  await expect(topbarPill(page)).toHaveText(/Live · Connected/);
  await expect(overviewStatus(page)).toHaveText(/Live · Delivered/);
  await expect(previewCard(page)).toContainText("OpenCode");
  await expectNoHorizontalOverflow(page, "A settled");

  // Rapid switches OpenCode -> VS Code -> Blender -> VS Code while the
  // publication is still queued/rate-limited and lastSentAt lags the newest
  // presence update: the UI must say Syncing / Update pending, never claim
  // the new presence is already delivered.
  const rapidSwitches: Array<{ profileId: string; displayName: string; category: PresenceSnapshot["category"] }> = [
    { profileId: "vscode", displayName: "Visual Studio Code", category: "development" },
    { profileId: "blender", displayName: "Blender", category: "creative" },
    { profileId: "vscode", displayName: "Visual Studio Code", category: "development" },
  ];
  let lastSyncing: DashboardState | null = null;
  for (const [index, target] of rapidSwitches.entries()) {
    const updatedAtMs = now + 1_000 * (index + 1);
    const syncing = makeLiveState({ now: updatedAtMs, ...target });
    syncing.connection.queued = true;
    syncing.connection.rateLimited = index === 1;
    syncing.connection.publicationPending = true;
    syncing.connection.lastSentAt = now; // lags every presence update above
    syncing.connection.lastAckedName = "OpenCode";
    lastSyncing = syncing;
    await emitState(page, syncing);
  }

  await expect(topbarPill(page)).toHaveText(/Live · Syncing/);
  await expect(overviewStatus(page)).toHaveText(/Live · Update pending/);
  await expect(previewCard(page)).toContainText("Visual Studio Code");
  await expect(page.getByText(/Discord still showing OpenCode · waiting for update/)).toBeVisible();
  await expectNoHorizontalOverflow(page, "A syncing");
  expect(lastSyncing?.presence?.profileId).toBe("vscode");

  // Settled delivery of the final presence: back to Connected / Delivered.
  const deliveredAt = now + 4_000;
  const settledFinal = makeLiveState({
    now: deliveredAt,
    profileId: "vscode",
    displayName: "Visual Studio Code",
    category: "development",
  });
  settledFinal.connection.lastSentAt = deliveredAt;
  await emitState(page, settledFinal);

  await expect(topbarPill(page)).toHaveText(/Live · Connected/);
  await expect(overviewStatus(page)).toHaveText(/Live · Delivered/);
  await expect(previewCard(page)).toContainText("Visual Studio Code");
  await expectNoHorizontalOverflow(page, "A delivered");
  expect(pageErrors, "no uncaught page errors in scenario A").toEqual([]);
});

// ---------------------------------------------------------------------------
// Scenario B — disconnected / backoff / error / rate-limited / empty
// ---------------------------------------------------------------------------

test("B: disconnected, backoff, error, rate-limited and empty states stay honest", async ({
  page,
}) => {
  const pageErrors = watchPageErrors(page);
  const now = Date.now();
  const base = makeLiveState({
    now,
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
  });
  await openShimOverview(page, base);
  await expect(overviewStatus(page)).toHaveText(/Live · Delivered/);

  // Disconnected: Overview reads Live · Disconnected; the topbar pill maps
  // any non-ready live state to Live · Connecting in this build (App.tsx) —
  // assert both so the mapping is pinned, neither claims connected/delivered.
  const disconnected = makeLiveState({
    now: now + 1_000,
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
  });
  disconnected.connection.state = "disconnected";
  disconnected.connection.connectedAppId = null;
  disconnected.connection.lastSentAt = null;
  await emitState(page, disconnected);
  await expect(overviewStatus(page)).toHaveText(/Live · Disconnected/);
  await expect(topbarPill(page)).toHaveText(/Live · Connecting/);
  await expect(topbarPill(page)).not.toHaveText(/Connected|Delivered/);
  await expectNoHorizontalOverflow(page, "B disconnected");

  // Backoff with a scheduled next attempt: Overview Waiting to retry,
  // topbar Needs attention (App.tsx collapses backoff/error there).
  const backoff = makeLiveState({
    now: now + 2_000,
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
  });
  backoff.connection.state = "backoff";
  backoff.connection.connectedAppId = null;
  backoff.connection.nextAttemptAt = now + 32_000;
  backoff.connection.reconnectAttempt = 2;
  await emitState(page, backoff);
  await expect(overviewStatus(page)).toHaveText(/Live · Waiting to retry/);
  await expect(topbarPill(page)).toHaveText(/Live · Needs attention/);
  await expectNoHorizontalOverflow(page, "B backoff");

  // Error with lastError: both surfaces Needs attention and App.tsx surfaces
  // the (fixture) error text in a danger alert.
  const errored = makeLiveState({
    now: now + 3_000,
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
  });
  errored.connection.state = "error";
  errored.connection.connectedAppId = null;
  errored.connection.lastError = "Discord IPC pipe unavailable (test fixture)";
  await emitState(page, errored);
  await expect(overviewStatus(page)).toHaveText(/Live · Needs attention/);
  await expect(topbarPill(page)).toHaveText(/Live · Needs attention/);
  await expect(page.getByRole("alert").filter({ hasText: "Discord IPC pipe unavailable" })).toBeVisible();
  await expectNoHorizontalOverflow(page, "B error");

  // Ready but rate-limited: Syncing / Update pending, not Delivered.
  const rateLimited = makeLiveState({
    now: now + 4_000,
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
  });
  rateLimited.connection.rateLimited = true;
  rateLimited.connection.queued = true;
  rateLimited.connection.lastSentAt = now; // lags presence.updatedAtMs
  await emitState(page, rateLimited);
  await expect(topbarPill(page)).toHaveText(/Live · Syncing/);
  await expect(overviewStatus(page)).toHaveText(/Live · Update pending/);
  await expectNoHorizontalOverflow(page, "B rate-limited");

  // Empty: no presence, nothing running. Honest empty states only — no
  // fabricated active app in the preview and no invented session timer.
  const empty = makeLiveState({
    now: now + 5_000,
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
  });
  empty.presence = null;
  empty.running = [];
  empty.selection.currentProfileId = null;
  empty.selection.source = null;
  empty.selection.reason = "No eligible application";
  empty.connection.lastAckedName = null;
  await emitState(page, empty);

  const emptyPreview = page.locator(".discord-empty");
  await expect(emptyPreview).toBeVisible();
  await expect(emptyPreview).toContainText("No user-facing application is running");
  await expect(emptyPreview).not.toContainText("OpenCode");
  await expect(page.getByText("No applications running")).toBeVisible();
  await expect(page.locator(".now-timer-label")).toHaveText("Inactive");
  await expect(page.locator(".activity-hero-clock")).toHaveText("00:00:00");
  await expectNoHorizontalOverflow(page, "B empty");
  expect(pageErrors, "no uncaught page errors in scenario B").toEqual([]);
});

// ---------------------------------------------------------------------------
// Scenario C — custom artwork / icon URL validation (browser mock backend)
// ---------------------------------------------------------------------------

test("C: custom icon URL validation rejects invalid URLs and accepts a valid HTTPS URL", async ({
  page,
}) => {
  const pageErrors = watchPageErrors(page);
  await page.goto("/");
  await page.addStyleTag({
    content: "*,*::before,*::after{animation-duration:0s!important;transition-duration:0s!important}",
  });
  await expect(page.getByRole("heading", { level: 1, name: "Overview" })).toBeVisible();
  await dismissIntro(page);

  await page.getByRole("button", { name: /^Applications/ }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Applications" })).toBeVisible();
  await page.getByRole("radio", { name: "Configured" }).click();
  await page.getByLabel("Search applications").fill("opencode");
  const row = page.locator("li.app-row", { hasText: "OpenCode" }).first();
  await row.getByRole("button", { name: "Customize" }).last().click();

  const inspector = page.locator(".inspector-shell").last();
  await expect(
    inspector.getByRole("switch", { name: "Show on Discord", exact: true }),
  ).toBeVisible();

  // Built-ins start in Bundled/Automatic artwork mode; switch to a custom
  // HTTPS icon URL so the IconUrlField (the validated input) is mounted.
  await inspector.locator("#inspector-artwork-source").selectOption("custom");
  const iconInput = inspector.getByLabel("Icon URL (HTTPS)");
  await expect(iconInput).toBeVisible();
  const fieldError = inspector.locator(".icon-url-field .field-error");
  const thumbImg = inspector.locator(".icon-url-thumb img");

  const expectFlagged = async (url: string): Promise<void> => {
    await iconInput.fill(url);
    await expect
      .poll(
        async () => {
          const alertVisible = await fieldError.isVisible().catch(() => false);
          const loadHintVisible = await inspector
            .getByText(/Preview could not load/)
            .isVisible()
            .catch(() => false);
          return alertVisible || loadHintVisible;
        },
        { timeout: 6_000, intervals: [100, 250, 500] },
      )
      .toBe(true);
    expect(pageErrors, `no pageerror after ${url}`).toEqual([]);
  };

  // http:// and javascript: are rejected by the inline validator: the field
  // is marked invalid, the field-error alert explains why, and no preview
  // image is ever attempted with those schemes.
  for (const url of ["http://insecure.example/icon.png", "javascript:alert(1)"]) {
    await iconInput.fill(url);
    await expect(iconInput).toHaveAttribute("aria-invalid", "true");
    await expect(fieldError).toBeVisible();
    await expect(fieldError).toContainText("Must be a valid https:// URL");
    await expect(thumbImg).toHaveCount(0);
    expect(pageErrors, `no pageerror after ${url}`).toEqual([]);
  }

  // Loopback IP: the frontend validator accepts the https shape but the
  // preview load fails cleanly (load-error hint, thumbnail removed) — flagged
  // without crashing. (The Rust validator rejects loopback outright; see the
  // header mapping note.)
  await expectFlagged("https://127.0.0.1/icon.png");
  await expect(thumbImg).toHaveCount(0);

  // A well-formed public HTTPS URL is accepted cleanly: no field error, not
  // aria-invalid, value retained, and saving through the mock succeeds.
  const validUrl = "https://cdn.example.com/icon.png";
  await iconInput.fill(validUrl);
  await expect(iconInput).toHaveValue(validUrl);
  await expect(iconInput).not.toHaveAttribute("aria-invalid", "true");
  await expect(fieldError).toHaveCount(0);

  await inspector.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByText("Application updated")).toBeVisible();
  await expect(iconInput).toHaveValue(validUrl);
  await expectNoHorizontalOverflow(page, "C inspector after valid save");
  expect(pageErrors, "no uncaught page errors in scenario C").toEqual([]);
});

// ---------------------------------------------------------------------------
// Scenario D — layout & error hygiene across the edge states
// ---------------------------------------------------------------------------

test("D: zero pageerrors and zero horizontal overflow across live edge states", async ({
  page,
}) => {
  const pageErrors = watchPageErrors(page);
  const now = Date.now();
  const initial = makeLiveState({
    now,
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
  });
  await openShimOverview(page, initial);
  await expect(topbarPill(page)).toHaveText(/Live · Connected/);
  await expectNoHorizontalOverflow(page, "D settled");

  const states: Array<{ label: string; mutate: (state: DashboardState) => void }> = [
    {
      label: "D syncing",
      mutate: (state) => {
        state.connection.queued = true;
        state.connection.rateLimited = true;
        state.connection.publicationPending = true;
        state.connection.lastSentAt = now;
        state.presence = {
          ...(state.presence as PresenceSnapshot),
          profileId: "vscode",
          displayName: "Visual Studio Code",
          discordAppId: APP_ID,
          updatedAtMs: now + 9_000,
        };
        state.selection.currentProfileId = "vscode";
      },
    },
    {
      label: "D disconnected",
      mutate: (state) => {
        state.connection.state = "disconnected";
        state.connection.connectedAppId = null;
        state.connection.lastSentAt = null;
      },
    },
    {
      label: "D backoff",
      mutate: (state) => {
        state.connection.state = "backoff";
        state.connection.nextAttemptAt = now + 60_000;
        state.connection.reconnectAttempt = 3;
      },
    },
    {
      label: "D error",
      mutate: (state) => {
        state.connection.state = "error";
        state.connection.lastError = "Discord IPC pipe unavailable (test fixture)";
      },
    },
    {
      label: "D empty",
      mutate: (state) => {
        state.connection.state = "ready";
        state.connection.connectedAppId = APP_ID;
        state.connection.lastError = null;
        state.connection.nextAttemptAt = null;
        state.presence = null;
        state.running = [];
        state.selection.currentProfileId = null;
        state.selection.source = null;
        state.selection.reason = "No eligible application";
      },
    },
  ];

  for (const { label, mutate } of states) {
    const next = makeLiveState({
      now: now + 10_000,
      profileId: "opencode",
      displayName: "OpenCode",
      category: "agent",
    });
    mutate(next);
    await emitState(page, next);
    // The Overview heading stays mounted and the state applied; assert the
    // topbar never overflowed by giving React a tick to paint the new pill.
    await expect(page.getByRole("heading", { level: 1, name: "Overview" })).toBeVisible();
    await expectNoHorizontalOverflow(page, label);
    expect(pageErrors, `no uncaught page errors in ${label}`).toEqual([]);
  }

  expect(pageErrors, "no uncaught page errors across scenario D").toEqual([]);
});
