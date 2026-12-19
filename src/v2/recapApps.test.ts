import { describe, expect, it } from "vitest";
import { groupRecapAppsByLabel, resolveRecapIcon } from "./recapApps";
import type { UiRule, UiRunningApp } from "./types";

function rule(overrides: Partial<UiRule>): UiRule {
  return {
    id: "opencode",
    key: "exe:opencode-desktop.exe#opencode",
    displayName: "OpenCode",
    exeNames: ["opencode-desktop.exe"],
    exeName: "opencode-desktop.exe",
    company: "OpenCode",
    category: "agent",
    packageFamily: null,
    identity: "verifiedMetadata",
    source: "builtin",
    enabled: true,
    priority: 100,
    details: "",
    state: "",
    showSessionTimer: true,
    bridgeSupported: true,
    bridgeEnabled: false,
    artwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
    iconUrl: null,
    buttons: [],
    discordAppId: null,
    capability: "L1",
    activityLabel: "AI coding agent",
    addedAtMs: 0,
    running: true,
    sessionStartMs: 1_000,
    shownStatus: "explicit",
    ...overrides,
  };
}

function running(overrides: Partial<UiRunningApp>): UiRunningApp {
  return {
    key: "exe:opencode-desktop.exe#opencode",
    displayName: "OpenCode",
    exeName: "opencode-desktop.exe",
    company: "OpenCode",
    category: "agent",
    packageFamily: null,
    identity: "verifiedMetadata",
    foreground: true,
    profileId: "opencode",
    windowCount: 1,
    processCount: 3,
    configured: true,
    enabled: true,
    sessionStartMs: 1_000,
    shownStatus: "explicit",
    ...overrides,
  };
}

describe("groupRecapAppsByLabel", () => {
  it("merges duplicate labels across legacy app IDs and keeps totals", () => {
    const merged = groupRecapAppsByLabel([
      { appId: "opencode", label: "OpenCode", seconds: 600 },
      { appId: "u-89027233cc1b1447", label: "OpenCode", seconds: 1_800 },
      { appId: "vscode", label: "Visual Studio Code", seconds: 900 },
    ]);
    expect(merged).toEqual([
      { appId: "u-89027233cc1b1447", label: "OpenCode", seconds: 2_400 },
      { appId: "vscode", label: "Visual Studio Code", seconds: 900 },
    ]);
  });
});

describe("resolveRecapIcon", () => {
  it("resolves a legacy duplicate OpenCode app ID to the built-in profile by label", () => {
    const resolved = resolveRecapIcon(
      "u-89027233cc1b1447",
      "OpenCode",
      [rule({})],
      [running({})],
    );
    expect(resolved.profileId).toBe("opencode");
    expect(resolved.category).toBe("agent");
  });

  it("resolves a universal app by ID with its stable key for native icons", () => {
    const zen = rule({
      id: "u-zenfixture",
      key: "exe:zen.exe#mozilla-corporation",
      displayName: "Zen Browser",
      exeNames: ["zen.exe"],
      exeName: "zen.exe",
      company: "Mozilla Corporation",
      category: "browser",
      source: "universal",
    });
    const resolved = resolveRecapIcon("u-zenfixture", "Zen Browser", [zen], []);
    expect(resolved.profileId).toBe("u-zenfixture");
    expect(resolved.appKey).toBe("exe:zen.exe#mozilla-corporation");
    expect(resolved.category).toBe("browser");
  });

  it("falls back to the raw app ID for unknown apps", () => {
    const resolved = resolveRecapIcon("removed-app", "Removed App", [], []);
    expect(resolved.profileId).toBe("removed-app");
    expect(resolved.appKey).toBeUndefined();
    expect(resolved.exeName).toBeUndefined();
    expect(resolved.category).toBe("other");
  });

  it("resolves exeName from the matched rule for bundled-icon fallback", () => {
    const zen = rule({
      id: "u-zenfixture",
      key: "exe:zen.exe#mozilla-corporation",
      displayName: "Zen Browser",
      exeNames: ["zen.exe"],
      exeName: "zen.exe",
      category: "browser",
      source: "universal",
    });
    const resolved = resolveRecapIcon("u-zenfixture", "Zen Browser", [zen], []);
    expect(resolved.appKey).toBe("exe:zen.exe#mozilla-corporation");
    expect(resolved.exeName).toBe("zen.exe");
  });

  it("resolves exeName from a running app when no rule matches", () => {
    const resolved = resolveRecapIcon(
      "some-legacy-id",
      "Firefox",
      [],
      [
        running({
          key: "exe:firefox.exe",
          displayName: "Firefox",
          exeName: "firefox.exe",
          profileId: null,
        }),
      ],
    );
    expect(resolved.appKey).toBe("exe:firefox.exe");
    expect(resolved.exeName).toBe("firefox.exe");
  });
});
