import { describe, expect, it } from "vitest";
import {
  BUILTIN_PROFILE_ID_BY_EXE,
  getBuiltinExeNamesByProfileId,
  getBuiltinProfileIdForExe,
} from "../../../lib/appArtwork";
import type { UiCatalogEntry, UiRule } from "../../types";
import { areRulesEqual } from "../Applications";
import { deriveArtworkSource } from "./ArtworkSourceField";
import { installedAppStatus, installedCategory } from "./status";
import { findBuiltinRuleForExe, findRuleForInstalled } from "./types";

function makeRule(overrides: Partial<UiRule> & Pick<UiRule, "id" | "displayName">): UiRule {
  const { id, displayName, ...rest } = overrides;
  return {
    id,
    key: `exe:${id}.exe`,
    displayName,
    exeNames: [`${id}.exe`],
    exeName: `${id}.exe`,
    company: null,
    category: "other",
    packageFamily: null,
    identity: "basenameOnly",
    source: "builtin",
    enabled: false,
    priority: 10,
    details: "",
    state: "",
    showSessionTimer: true,
    bridgeSupported: false,
    bridgeEnabled: false,
    artwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
    iconUrl: null,
    buttons: [],
    discordAppId: null,
    capability: "L1",
    activityLabel: "In use",
    addedAtMs: 0,
    running: false,
    sessionStartMs: null,
    shownStatus: "off",
    ...rest,
  };
}

function makeEntry(overrides: Partial<UiCatalogEntry> = {}): UiCatalogEntry {
  return {
    key: "exe:unknown.exe#vendor",
    displayName: "Unknown",
    exeName: "unknown.exe",
    company: "Vendor",
    productName: "Unknown",
    packageFamily: null,
    category: "other",
    identity: "basenameOnly",
    sourceLabel: "Start Menu",
    ...overrides,
  };
}

describe("built-in exe reverse map (P0 #3)", () => {
  it("maps gimp-3.0.exe to gimp and reverses the map per profile", () => {
    expect(BUILTIN_PROFILE_ID_BY_EXE.get("gimp-3.0.exe")).toBe("gimp");
    expect(getBuiltinProfileIdForExe("gimp-3.0.exe")).toBe("gimp");
    expect(getBuiltinProfileIdForExe("C:\\Apps\\GIMP-3.0.EXE")).toBe("gimp");
    expect(getBuiltinExeNamesByProfileId("gimp")).toContain("gimp-3.0.exe");
    expect(getBuiltinExeNamesByProfileId("gimp")).toContain("gimp.exe");
    expect(getBuiltinExeNamesByProfileId("vscode")).toContain("code.exe");
    expect(getBuiltinExeNamesByProfileId("no-such-profile")).toEqual([]);
    expect(getBuiltinProfileIdForExe("unknown-tool.exe")).toBeNull();
  });
});

describe("Installed matching by built-in exe (P0 #3)", () => {
  it("matches a built-in by exe even when the rule carries no exeNames", () => {
    const gimp = makeRule({ id: "gimp", displayName: "GIMP", category: "creative", exeNames: [], exeName: "" });
    const entry = makeEntry({
      key: "exe:gimp-3.0.exe#gimp-project",
      displayName: "GIMP 3",
      exeName: "GIMP-3.0.exe",
    });
    expect(findRuleForInstalled([gimp], entry)?.id).toBe("gimp");
    expect(findBuiltinRuleForExe([gimp], "gimp-3.0.exe")?.id).toBe("gimp");
  });

  it("matches VS Code by Code.exe via the built-in profile map", () => {
    const vscode = makeRule({
      id: "vscode",
      displayName: "Visual Studio Code",
      category: "development",
      exeNames: ["vscode.exe"],
      exeName: "vscode.exe",
    });
    const entry = makeEntry({
      key: "exe:code.exe#microsoft",
      displayName: "Visual Studio Code",
      exeName: "Code.exe",
      company: "Microsoft",
    });
    expect(findRuleForInstalled([vscode], entry)?.id).toBe("vscode");
  });

  it("prefers the built-in owner over a universal duplicate with the catalog key", () => {
    const duplicate = makeRule({
      id: "new:exe:code.exe#microsoft",
      displayName: "Visual Studio Code",
      key: "exe:code.exe#microsoft",
      exeNames: ["code.exe"],
      exeName: "code.exe",
      source: "universal",
    });
    const vscode = makeRule({
      id: "vscode",
      displayName: "Visual Studio Code",
      category: "development",
      exeNames: ["code.exe"],
      exeName: "code.exe",
    });
    const entry = makeEntry({
      key: "exe:code.exe#microsoft",
      displayName: "Visual Studio Code",
      exeName: "Code.exe",
    });
    expect(findRuleForInstalled([duplicate, vscode], entry)?.id).toBe("vscode");
  });

  it("returns null for a genuinely unconfigured installed app", () => {
    const entry = makeEntry({ exeName: "unknowntool.exe", displayName: "Unknown Tool" });
    expect(findRuleForInstalled([makeRule({ id: "gimp", displayName: "GIMP" })], entry)).toBeNull();
  });
});

describe("Installed category + Smart Auto overrides (P1 #17a)", () => {
  const smart = {
    autoShowMode: "smart" as const,
    smartAutoIncludeBrowsers: false,
    autoShowOverrides: {},
  };

  it("resolves categories from smart defaults instead of the catalog 'other'", () => {
    expect(installedCategory(null, makeEntry({ exeName: "Code.exe", displayName: "Visual Studio Code" }))).toBe(
      "development",
    );
    expect(installedCategory(null, makeEntry({ exeName: "Figma.exe", displayName: "Figma" }))).toBe("creative");
    expect(installedCategory(null, makeEntry({ exeName: "zen.exe", displayName: "Zen Browser" }))).toBe("browser");
    const rule = makeRule({ id: "figma", displayName: "Figma", category: "creative" });
    expect(installedCategory(rule, makeEntry({ exeName: "Figma.exe" }))).toBe("creative");
  });

  it("reflects allow/mute overrides by catalog key in Smart mode", () => {
    const zen = makeEntry({
      key: "exe:zen.exe#mozilla",
      displayName: "Zen Browser",
      exeName: "zen.exe",
    });
    expect(installedAppStatus(null, zen, smart)).toEqual({
      configured: false,
      shown: false,
      shownStatus: "blocked",
    });
    expect(
      installedAppStatus(null, zen, {
        ...smart,
        autoShowOverrides: { "exe:zen.exe#mozilla": "allow" },
      }),
    ).toEqual({ configured: false, shown: true, shownStatus: "auto" });
    expect(
      installedAppStatus(null, zen, {
        ...smart,
        autoShowOverrides: { "exe:zen.exe#mozilla": "mute" },
      }),
    ).toEqual({ configured: false, shown: false, shownStatus: "muted" });
  });

  it("reflects overrides keyed by the built-in profile id for a matched rule", () => {
    const rule = makeRule({
      id: "zen-browser",
      displayName: "Zen Browser",
      category: "browser",
      exeNames: ["zen.exe"],
      exeName: "zen.exe",
      enabled: true,
      shownStatus: "explicit",
    });
    const entry = makeEntry({
      key: "exe:zen.exe#mozilla",
      displayName: "Zen Browser",
      exeName: "zen.exe",
      category: "browser",
    });
    expect(
      installedAppStatus(rule, entry, {
        ...smart,
        autoShowOverrides: { "zen-browser": "mute" },
      }),
    ).toEqual({ configured: true, shown: false, shownStatus: "muted" });
  });

  it("ignores overrides in manual mode", () => {
    const zen = makeEntry({ displayName: "Zen Browser", exeName: "zen.exe" });
    expect(
      installedAppStatus(null, zen, {
        autoShowMode: "manual",
        smartAutoIncludeBrowsers: false,
        autoShowOverrides: { [zen.key]: "allow" },
      }).shownStatus,
    ).toBe("off");
  });
});

describe("dirty equality includes enabled (P1 #16)", () => {
  it("treats an enabled-only change as a change", () => {
    const base = makeRule({ id: "opencode", displayName: "OpenCode", enabled: false });
    expect(areRulesEqual(base, { ...base, enabled: true })).toBe(false);
    expect(areRulesEqual(base, { ...base })).toBe(true);
  });
});

describe("artwork source derivation (P0 #2)", () => {
  it("treats an https artwork value as automatic, never bundled", () => {
    expect(deriveArtworkSource(null, "https://cdn.example.com/firefox.png")).toBe("automatic");
    expect(deriveArtworkSource(null, "app_opencode")).toBe("bundled");
    expect(deriveArtworkSource(null, null)).toBe("automatic");
    expect(deriveArtworkSource("https://cdn.example.com/icon.png", null)).toBe("custom");
  });
});
