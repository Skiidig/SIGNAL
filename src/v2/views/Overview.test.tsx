import { cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ConnectionInfo, PresenceSnapshot } from "../../lib/types";
import type { UiRule, UiSettings, UiTrace } from "../types";
import { Overview } from "./Overview";

vi.mock("../../lib/bridge", () => ({
  commands: {
    getAppIcon: vi.fn(async () => ({ key: "", dataUrl: null, width: 0, height: 0 })),
  },
}));

const settings = {
  selectionMode: "foreground",
  pinnedProfileId: null,
  discordMode: "mock",
  livePublicationAvailable: false,
  showRunningApps: true,
  allowBridgeMetadata: true,
  showModelNames: true,
  showReasoning: false,
  showTaskState: false,
  richContextEnabled: false,
  showProjectName: false,
  showFileName: false,
  showActivityDetail: false,
  switchDebounceMs: 1200,
  fallbackToPriority: true,
  smartAfkEnabled: false,
  smartAfkTimeoutMinutes: 15,
  mutedApps: [],
  autoShowMode: "manual",
  smartAutoIncludeBrowsers: false,
  autoShowOverrides: {},
  density: "compact",
  reducedMotion: false,
  neutralArtwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
  discordAppId: null,
  usingBuiltinDiscordAppId: true,
  effectiveDiscordAppId: "000000000000000000",
  clearOnExit: true,
  maxRunningApps: 60,
  maxCatalogEntries: 500,
  trayAvailable: true,
  liveConsentGranted: false,
  publisherLeaseHeld: false,
  competingPublisherDetected: false,
  ownsRuntime: true,
  closeToTray: true,
  startMinimized: false,
  startupEnabled: false,
  startupRegistered: false,
  startupChangeAllowed: true,
  automaticConnectionIntent: "off",
  logLevel: "info",
  retainEntries: 200,
  checkForUpdates: true,
} as unknown as UiSettings;

function zenRule(overrides: Partial<UiRule> = {}): UiRule {
  return {
    id: "u-zenfixture",
    key: "exe:zen.exe#mozilla-corporation",
    displayName: "Zen Browser",
    exeNames: ["zen.exe"],
    exeName: "zen.exe",
    company: "Mozilla Corporation",
    category: "browser",
    packageFamily: null,
    identity: "verifiedMetadata",
    source: "universal",
    enabled: true,
    priority: 50,
    details: "Browsing",
    state: "",
    showSessionTimer: true,
    bridgeSupported: false,
    bridgeEnabled: false,
    artwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
    iconUrl: null,
    buttons: [],
    discordAppId: null,
    capability: "L1",
    activityLabel: "Browsing",
    addedAtMs: 0,
    running: true,
    sessionStartMs: null,
    shownStatus: "explicit",
    ...overrides,
  };
}

function traceWith(rule: UiRule | null, reason = ""): UiTrace {
  return {
    selectedRule: rule,
    selectedRunning: null,
    selectedSessionStartMs: null,
    reason,
    source: null,
    previewBlockedReason: null,
    fallbackName: null,
    idle: false,
    amwinAutoPaused: false,
  };
}

function renderOverview(options: { presence?: PresenceSnapshot | null; rule?: UiRule | null; todayRecap?: unknown; connection?: ConnectionInfo; reason?: string } = {}) {
  return render(
    <Overview
      presence={options.presence ?? null}
      connection={options.connection}
      settings={settings}
      rules={options.rule ? [options.rule] : []}
      runningApps={[]}
      trace={traceWith(options.rule ?? null, options.reason ?? "")}
      todayRecap={(options.todayRecap as never) ?? null}
      onSetMode={vi.fn()}
      onPin={vi.fn()}
      onResume={vi.fn()}
      onEditApp={vi.fn()}
      onConfigureRunning={vi.fn()}
      onOpenApplications={vi.fn()}
      onOpenSettings={vi.fn()}
      onSetObservedAppMuted={vi.fn()}
    />,
  );
}

afterEach(() => {
  cleanup();
});

describe("Overview appKey/exeName icon threading", () => {
  it("passes the active rule key/exe name into the presence preview fallback", () => {
    const presence: PresenceSnapshot = {
      profileId: "unknown-profile",
      displayName: "Mystery App",
      category: "other",
      capability: "L1",
      activity: {
        name: "Mystery App",
        details: "Browsing",
        assets: { largeImage: "owner_custom_key", largeText: "Mystery App" },
      },
      discordAppId: null,
      source: "foreground",
      sessionStartMs: 0,
      updatedAtMs: 0,
      model: null,
      reasoning: null,
    };
    const { container } = renderOverview({ presence, rule: zenRule() });
    expect(
      container.querySelector(".now-preview .app-icon-box img.app-icon-img")?.getAttribute("src"),
    ).toBe("/assets/icons/zen-browser.png");
  });

  it("passes recap exeName into today's AppIcon rows", () => {
    const { container } = renderOverview({
      rule: zenRule(),
      todayRecap: {
        todaySeconds: 60,
        last7Seconds: 60,
        days: [],
        appsToday: [{ appId: "legacy-zen-id", label: "Zen Browser", seconds: 60 }],
        appsLast7: [],
      },
    });
    expect(
      container.querySelector('.today-apps img.app-icon-img')?.getAttribute("src"),
    ).toBe("/assets/icons/zen-browser.png");
  });
});

describe("Overview pending delivery honesty", () => {
  function makeConnection(overrides: Partial<ConnectionInfo> = {}): ConnectionInfo {
    return {
      state: "ready",
      mode: "live",
      appIdConfigured: true,
      connectedAppId: "123456789012345678",
      lastError: null,
      nextAttemptAt: null,
      queued: false,
      rateLimited: false,
      reconnectAttempt: 0,
      lastSentAt: 3_000,
      clearPending: false,
      clearUnconfirmed: false,
      clearRequestedAt: null,
      clearAckAt: null,
      clearNoopAt: null,
      publicationPending: false,
      dynamicName: "unknown",
      lastAckedName: "OpenCode",
      ...overrides,
    };
  }

  const presence: PresenceSnapshot = {
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
    capability: "L1",
    activity: { name: "OpenCode", details: "AI coding agent" },
    discordAppId: "123456789012345678",
    source: "foreground",
    sessionStartMs: 0,
    updatedAtMs: 2_000,
    model: null,
    reasoning: null,
  };

  it("shows Updating + still-showing note on a rate-limited live switch", () => {
    const { container } = renderOverview({
      presence,
      reason: "Foreground application",
      connection: makeConnection({
        queued: true,
        rateLimited: true,
        publicationPending: true,
        lastSentAt: 1_000,
        lastAckedName: "Claude Desktop",
      }),
    });
    expect(
      container.querySelector("#overview-now-heading")?.textContent,
    ).toBe("Updating Discord status");
    const subLines = Array.from(container.querySelectorAll(".now-sub")).map((el) => el.textContent);
    expect(subLines).toEqual([
      "Foreground application",
      "Discord still showing Claude Desktop · waiting for update",
    ]);
    expect(container.textContent).not.toContain("Now showing on Discord");
  });

  it("shows Now showing on Discord when the presence is delivered", () => {
    const { container } = renderOverview({
      presence,
      reason: "Foreground application",
      connection: makeConnection(),
    });
    expect(
      container.querySelector("#overview-now-heading")?.textContent,
    ).toBe("Now showing on Discord");
    expect(container.textContent).not.toContain("waiting for update");
  });
});
