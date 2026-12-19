// v2.6 Wave 2 (W2-6) — rich window context + upfront icon-URL rejection.
//
// Written against the pinned accessible-name contract implemented in parallel
// by W2-4 (Settings.tsx "Rich window context" section) and W2-5
// (appArtwork.ts loopback/private-IP rejection in isValidHttpsIconUrl).
// Those worktrees are not merged here, so this file is verified for TypeScript
// compilation and Playwright discovery only; live execution happens after the
// orchestrator merges Wave 2 onto main.
//
// Scenarios 1-2 drive the production UI through a deterministic Tauri IPC
// shim installed with page.addInitScript (same pattern as
// e2e/v26-edge-states.spec.ts), extended to record every update_config
// call's config.privacy payload and to persist each update into the shim's
// stored DashboardState so re-renders reflect the saved values. Scenario 3
// uses the default browser mock backend (no shim) for the Applications
// inspector icon-URL field.
import { expect, test, type Page } from "@playwright/test";
import type {
  DashboardState,
  DetectedApp,
  PresenceSnapshot,
  PrivacyConfig,
  RunningApp,
} from "../src/lib/types";
import { DEFAULT_DISCORD_APPLICATION_ID } from "../src/lib/types";

const APP_ID = DEFAULT_DISCORD_APPLICATION_ID;
const MINUTE = 60_000;

// ---------------------------------------------------------------------------
// Shim fixture (Node side; plain serializable snapshot, rich context off)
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

function makeInitialState(): DashboardState {
  const now = Date.now();
  const sessionStartMs = now - 24 * MINUTE;
  const presence: PresenceSnapshot = {
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
    capability: "L1",
    activity: {
      name: "OpenCode",
      details: "AI coding agent",
      timestamps: { start: Math.floor(sessionStartMs / 1000) },
      assets: { largeImage: "app_opencode", largeText: "OpenCode" },
    },
    discordAppId: APP_ID,
    source: "foreground",
    sessionStartMs,
    updatedAtMs: now,
    model: null,
    reasoning: null,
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
        richContextEnabled: false,
        showProjectName: false,
        showFileName: false,
        showActivityDetail: false,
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
    connection: {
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
      lastAckedName: "OpenCode",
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
    detected: [
      detectedApp("opencode", "OpenCode", "agent", {
        priority: 100,
        running: true,
        processCount: 3,
        sessionStartMs,
        foreground: true,
      }),
      detectedApp("vscode", "Visual Studio Code", "development", {
        priority: 60,
        running: true,
        processCount: 7,
        sessionStartMs: now - 3 * MINUTE,
      }),
      detectedApp("blender", "Blender", "creative", {
        priority: 55,
        running: true,
        processCount: 2,
        sessionStartMs: now - 30 * MINUTE,
      }),
    ],
    running: [
      runningApp("opencode", "OpenCode", "OpenCode.exe", "agent", {
        foreground: true,
        sessionStartMs,
      }),
      runningApp("vscode", "Visual Studio Code", "Code.exe", "development", {
        sessionStartMs: now - 3 * MINUTE,
      }),
      runningApp("blender", "Blender", "Blender.exe", "creative", {
        sessionStartMs: now - 30 * MINUTE,
      }),
    ],
    environment: {
      discordDetected: true,
      amwinDetected: false,
      startupRegistered: false,
      bridgeDirectoryDisplay: "%LOCALAPPDATA%\\SIGNAL\\bridge",
      version: "2.6.0",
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
// Tauri IPC shim (self-contained: serialized by Playwright, no closures over
// Node-side values except the initialState argument). Records the privacy
// payload of every update_config call on window.__v26PrivacyUpdates and
// persists each config into the stored state it returns, so subsequent
// re-renders (which derive UiSettings from that returned state) reflect the
// saved values exactly like the native backend would.
// ---------------------------------------------------------------------------

function installRichContextShim(initialState: DashboardState): void {
  const w = window as unknown as Record<string, unknown>;
  let current: DashboardState = structuredClone(initialState);
  const callbacks = new Map<number, { cb: (payload: unknown) => void; once: boolean }>();
  const listeners = new Map<string, { handlerId: number; eventId: number }>();
  let nextCallbackId = 1;
  let nextEventId = 1;
  const privacyUpdates: unknown[] = [];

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
          currentVersion: "2.6.0",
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
        const nextConfig = args.config as DashboardState["config"] | undefined;
        if (nextConfig && typeof nextConfig === "object") {
          current = { ...current, config: clone(nextConfig) };
          const privacy = (nextConfig as { privacy?: unknown }).privacy;
          if (privacy && typeof privacy === "object") {
            privacyUpdates.push(clone(privacy));
          }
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
  w.__v26PrivacyUpdates = privacyUpdates;
  w.__v26GetPrivacyUpdates = (): unknown[] => clone(privacyUpdates);
  w.__v26GetState = (): DashboardState => clone(current);
}

// ---------------------------------------------------------------------------
// Playwright helpers
// ---------------------------------------------------------------------------

function watchPageErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  return errors;
}

async function dismissIntro(page: Page): Promise<void> {
  const intro = page.getByRole("dialog", { name: /Your activity. Your presence./ });
  if (await intro.isVisible().catch(() => false)) {
    await intro.getByRole("button", { name: "Continue" }).click();
    await expect(intro).toBeHidden();
  }
}

async function recordedPrivacy(page: Page): Promise<PrivacyConfig[]> {
  return page.evaluate(() => {
    const w = window as unknown as { __v26GetPrivacyUpdates?: () => unknown[] };
    const updates = w.__v26GetPrivacyUpdates?.() ?? [];
    return updates as PrivacyConfig[];
  });
}

/**
 * Polls until the most recent recorded update_config privacy payload matches
 * every expected field. The last-call check (rather than "any call") pins the
 * click that just happened: each toggle must be the payload that persisted.
 */
async function expectLastPrivacyUpdate(
  page: Page,
  expected: Partial<PrivacyConfig>,
): Promise<void> {
  await expect
    .poll(
      async () => {
        const calls = await recordedPrivacy(page);
        const last = calls[calls.length - 1];
        if (!last) return false;
        return Object.entries(expected).every(
          ([key, value]) => last[key as keyof PrivacyConfig] === value,
        );
      },
      { timeout: 5_000, intervals: [50, 100, 250] },
    )
    .toBe(true);
}

const masterSwitch = (page: Page) =>
  page.getByRole("switch", { name: "Read active window titles", exact: true });
const projectSwitch = (page: Page) =>
  page.getByRole("switch", { name: "Show project or workspace name", exact: true });
const fileSwitch = (page: Page) =>
  page.getByRole("switch", { name: "Show active file or document", exact: true });
const detailSwitch = (page: Page) =>
  page.getByRole("switch", { name: "Show activity detail", exact: true });

const childSwitches = (page: Page) => [projectSwitch(page), fileSwitch(page), detailSwitch(page)];

/** Installs the shim, loads the app, and lands on Settings -> Privacy. */
async function openShimPrivacy(page: Page): Promise<void> {
  await page.addInitScript(installRichContextShim, makeInitialState());
  await page.goto("/");
  await page.addStyleTag({
    content: "*,*::before,*::after{animation-duration:0s!important;transition-duration:0s!important}",
  });
  await expect(page.getByRole("heading", { level: 1, name: "Overview" })).toBeVisible();
  await dismissIntro(page);
  await page.getByRole("button", { name: /^Settings/ }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Settings" })).toBeVisible();
  await page.getByRole("tab", { name: "Privacy" }).click();
  await expect(page.getByRole("heading", { name: "Rich window context" })).toBeVisible();
}

// ---------------------------------------------------------------------------
// Scenario 1 — Rich window context defaults off in Settings -> Privacy
// ---------------------------------------------------------------------------

test("1: Rich window context defaults off with child switches disabled", async ({ page }) => {
  const pageErrors = watchPageErrors(page);
  await openShimPrivacy(page);

  await expect(page.getByRole("heading", { name: "Rich window context", exact: true })).toBeVisible();

  const master = masterSwitch(page);
  await expect(master).toBeVisible();
  await expect(master).toHaveAttribute("aria-checked", "false");

  for (const child of childSwitches(page)) {
    await expect(child).toBeVisible();
    await expect(child).toBeDisabled();
    await expect(child).toHaveAttribute("aria-checked", "false");
  }

  expect(pageErrors, "no uncaught page errors in scenario 1").toEqual([]);
});

// ---------------------------------------------------------------------------
// Scenario 2 — Opt-in toggles persist through update_config, opt-out disables
// ---------------------------------------------------------------------------

test("2: Rich window context opt-in persists through update_config and disables on opt-out", async ({
  page,
}) => {
  const pageErrors = watchPageErrors(page);
  await openShimPrivacy(page);

  const master = masterSwitch(page);
  await expect(master).toHaveAttribute("aria-checked", "false");
  for (const child of childSwitches(page)) {
    await expect(child).toBeDisabled();
  }

  // Opt in: the master toggle must persist richContextEnabled=true and the
  // child switches must become enabled (re-render from the shim's persisted
  // state, not just local optimistic state).
  await master.click();
  await expectLastPrivacyUpdate(page, { richContextEnabled: true });
  await expect(master).toHaveAttribute("aria-checked", "true");
  for (const child of childSwitches(page)) {
    await expect(child).toBeEnabled();
  }

  // Enable project + detail only: the persisted payload must carry
  // showProjectName=true, showFileName=false, showActivityDetail=true.
  await projectSwitch(page).click();
  await expectLastPrivacyUpdate(page, {
    richContextEnabled: true,
    showProjectName: true,
  });
  await expect(projectSwitch(page)).toHaveAttribute("aria-checked", "true");

  await detailSwitch(page).click();
  await expectLastPrivacyUpdate(page, {
    richContextEnabled: true,
    showProjectName: true,
    showFileName: false,
    showActivityDetail: true,
  });
  await expect(projectSwitch(page)).toHaveAttribute("aria-checked", "true");
  await expect(fileSwitch(page)).toHaveAttribute("aria-checked", "false");
  await expect(detailSwitch(page)).toHaveAttribute("aria-checked", "true");

  // Opt out: richContextEnabled persists back to false and every child switch
  // is disabled again.
  await master.click();
  await expectLastPrivacyUpdate(page, { richContextEnabled: false });
  await expect(master).toHaveAttribute("aria-checked", "false");
  for (const child of childSwitches(page)) {
    await expect(child).toBeDisabled();
  }

  expect(pageErrors, "no uncaught page errors in scenario 2").toEqual([]);
});

// ---------------------------------------------------------------------------
// Scenario 3 — Loopback / private-IP icon URLs rejected upfront (mock backend)
// ---------------------------------------------------------------------------

const NON_PUBLIC_ICON_URLS = [
  "https://127.0.0.1/icon.png",
  "https://localhost/icon.png",
  "https://localhost./icon.png",
  "https://192.168.1.10/icon.png",
  "https://[::1]/icon.png",
  "https://127.1/icon.png",
] as const;

test("3: loopback and private-IP icon URLs are rejected upfront in the Applications inspector", async ({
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

  // Built-ins start in Automatic artwork mode; switch to a custom HTTPS icon
  // URL so the validated IconUrlField is mounted.
  await inspector.locator("#inspector-artwork-source").selectOption("custom");
  const iconInput = inspector.getByLabel("Icon URL (HTTPS)");
  await expect(iconInput).toBeVisible();
  const fieldError = inspector.locator(".icon-url-field .field-error");
  const thumbImg = inspector.locator(".icon-url-thumb img");

  // Every non-public host must be rejected immediately on fill: aria-invalid,
  // the inline field-error alert, no thumbnail load attempt, no page errors.
  for (const url of NON_PUBLIC_ICON_URLS) {
    await iconInput.fill(url);
    await expect(iconInput).toHaveAttribute("aria-invalid", "true");
    await expect(fieldError).toBeVisible();
    await expect(thumbImg).toHaveCount(0);
    expect(pageErrors, `no pageerror after ${url}`).toEqual([]);
  }

  // A public HTTPS URL is accepted cleanly and saving succeeds.
  const validUrl = "https://cdn.example.com/icon.png";
  await iconInput.fill(validUrl);
  await expect(iconInput).toHaveValue(validUrl);
  await expect(iconInput).not.toHaveAttribute("aria-invalid", "true");
  await expect(fieldError).toHaveCount(0);

  await inspector.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByText("Application updated")).toBeVisible();
  await expect(iconInput).toHaveValue(validUrl);
  expect(pageErrors, "no uncaught page errors in scenario 3").toEqual([]);
});
