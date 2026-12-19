import { renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { getMockState } from "../dev/mock";
import type { DashboardState, DetectedApp } from "../lib/types";
import type { SignalActions } from "../state/useSignal";
import { useUiModel } from "./useUiModel";

function tier2App(overrides: Partial<DetectedApp> & Pick<DetectedApp, "profileId" | "displayName">): DetectedApp {
  const base = structuredClone(getMockState().detected[0]);
  return {
    ...base,
    category: "browser",
    enabled: true,
    priority: 10,
    running: false,
    processCount: 0,
    sessionStartMs: null,
    foreground: false,
    bridgeSupported: false,
    bridgeEnabled: false,
    appKey: null,
    source: "builtin",
    recommendedArtworkKey: "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/firefox.png",
    ...overrides,
  };
}

function stateWith(apps: DetectedApp[]): DashboardState {
  const state = getMockState();
  state.detected = apps;
  state.config.profileOverrides = {};
  state.presence = null;
  state.selection.currentProfileId = null;
  return state;
}

function makeActions() {
  const saveConfig = vi.fn(
    async (_config: DashboardState["config"], _message?: string) => true,
  );
  const actions = {
    saveConfig,
    saveCustom: vi.fn(async () => true),
    saveUniversal: vi.fn(async () => true),
    deleteProfile: vi.fn(async () => true),
    setEnabled: vi.fn(async () => true),
    pin: vi.fn(async () => true),
    pause: vi.fn(async () => true),
    resume: vi.fn(async () => true),
    clearActivity: vi.fn(async () => true),
    setMode: vi.fn(async () => true),
    activateLive: vi.fn(async () => true),
    setLiveConsent: vi.fn(async () => true),
    completeOnboarding: vi.fn(async () => true),
    setStartup: vi.fn(async () => true),
    openTarget: vi.fn(async () => true),
    reconnect: vi.fn(async () => true),
    setObservedAppMuted: vi.fn(async () => true),
    setAutoShowOverride: vi.fn(async () => true),
    moveProfilePriority: vi.fn(async () => true),
    refresh: vi.fn(async () => true),
  } as unknown as SignalActions;
  return { actions, saveConfig };
}

describe("URL-backed built-in artwork seeding (P0 #2)", () => {
  it("keeps a Tier-2 built-in in automatic mode and hydrates its exe names", () => {
    const firefox = tier2App({ profileId: "firefox", displayName: "Firefox" });
    const { actions } = makeActions();
    const { result, unmount } = renderHook(() => useUiModel(stateWith([firefox]), actions));

    const rule = result.current.rules.find((item) => item.id === "firefox");
    expect(rule).toBeDefined();
    expect(rule?.artwork.largeImage).toBeNull();
    expect(rule?.iconUrl).toBeNull();
    expect(rule?.exeNames).toContain("firefox.exe");
    expect(rule?.exeName).toBe("firefox.exe");
    unmount();
  });

  it("keeps a custom-ID Tier-1 built-in (URL recommendation) automatic", () => {
    const opencode = tier2App({
      profileId: "opencode",
      displayName: "OpenCode",
      category: "agent",
      recommendedArtworkKey:
        "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/app_opencode.png",
    });
    const { actions } = makeActions();
    const { result, unmount } = renderHook(() => useUiModel(stateWith([opencode]), actions));

    const rule = result.current.rules.find((item) => item.id === "opencode");
    expect(rule?.artwork.largeImage).toBeNull();
    expect(rule?.iconUrl).toBeNull();
    expect(rule?.exeNames).toContain("opencode.exe");
    unmount();
  });

  it("still seeds a real asset key for Tier-1 built-ins under the built-in ID", () => {
    const opencode = tier2App({
      profileId: "opencode",
      displayName: "OpenCode",
      category: "agent",
      recommendedArtworkKey: "app_opencode",
    });
    const { actions } = makeActions();
    const { result, unmount } = renderHook(() => useUiModel(stateWith([opencode]), actions));

    expect(result.current.rules[0]?.artwork.largeImage).toBe("app_opencode");
    unmount();
  });

  it("hydrates gimp exe names including gimp-3.0.exe for search/inspector", () => {
    const gimp = tier2App({
      profileId: "gimp",
      displayName: "GIMP",
      category: "creative",
      recommendedArtworkKey: "https://cdn.example.com/gimp.png",
    });
    const { actions } = makeActions();
    const { result, unmount } = renderHook(() => useUiModel(stateWith([gimp]), actions));

    const rule = result.current.rules[0];
    expect(rule?.exeNames).toContain("gimp-3.0.exe");
    expect(rule?.exeNames).toContain("gimp-2.10.exe");
    unmount();
  });
});

describe("built-in save submits automatic artwork cleanly (P0 #2)", () => {
  it("submits largeImage null, iconUrl null, artworkConfigured false for a Tier-2 edit", async () => {
    const firefox = tier2App({ profileId: "firefox", displayName: "Firefox" });
    const { actions, saveConfig } = makeActions();
    const { result, unmount } = renderHook(() => useUiModel(stateWith([firefox]), actions));

    const rule = result.current.rules[0];
    const ok = await result.current.saveRule({ ...rule, details: "  Browsing the web  " });
    expect(ok).toBe(true);
    expect(saveConfig).toHaveBeenCalledTimes(1);
    const savedConfig = saveConfig.mock.calls[0][0] as DashboardState["config"];
    const override = savedConfig.profileOverrides["firefox"];
    expect(override?.artwork.largeImage).toBeNull();
    expect(override?.artwork.smallImage).toBeNull();
    expect(override?.iconUrl ?? null).toBeNull();
    expect(override?.artworkConfigured).toBe(false);
    expect(override?.details).toBe("Browsing the web");
    unmount();
  });

  it("never submits an https URL as largeImage, even from a stale draft", async () => {
    const firefox = tier2App({ profileId: "firefox", displayName: "Firefox" });
    const { actions, saveConfig } = makeActions();
    const { result, unmount } = renderHook(() => useUiModel(stateWith([firefox]), actions));

    const stale = {
      ...result.current.rules[0],
      artwork: {
        ...result.current.rules[0].artwork,
        largeImage: "https://cdn.example.com/firefox.png",
      },
      iconUrl: null,
    };
    await result.current.saveRule(stale);
    const savedConfig = saveConfig.mock.calls[0][0] as DashboardState["config"];
    const override = savedConfig.profileOverrides["firefox"];
    expect(override?.artwork.largeImage).toBeNull();
    expect(override?.artworkConfigured).toBe(false);
    unmount();
  });

  it("marks artworkConfigured true when bundled artwork or a custom icon is kept", async () => {
    const firefox = tier2App({ profileId: "firefox", displayName: "Firefox" });
    const { actions, saveConfig } = makeActions();
    const { result, unmount } = renderHook(() => useUiModel(stateWith([firefox]), actions));
    const rule = result.current.rules[0];

    await result.current.saveRule({
      ...rule,
      artwork: { ...rule.artwork, largeImage: "signal_neutral" },
    });
    let savedConfig = saveConfig.mock.calls[0][0] as DashboardState["config"];
    expect(savedConfig.profileOverrides["firefox"]?.artwork.largeImage).toBe("signal_neutral");
    expect(savedConfig.profileOverrides["firefox"]?.artworkConfigured).toBe(true);

    await result.current.saveRule({
      ...rule,
      artwork: { ...rule.artwork, largeImage: null },
      iconUrl: "https://cdn.example.com/icon.png",
    });
    savedConfig = saveConfig.mock.calls[1][0] as DashboardState["config"];
    expect(savedConfig.profileOverrides["firefox"]?.iconUrl).toBe("https://cdn.example.com/icon.png");
    expect(savedConfig.profileOverrides["firefox"]?.artworkConfigured).toBe(true);
    unmount();
  });
});
