import { describe, expect, it } from "vitest";
import {
  shownStatus,
  shownStatusLabel,
  smartBlockReason,
  smartGateAllows,
  type ShownStatusInput,
} from "./autoShow";

function gateInput(exeName: string, displayName: string, category: ShownStatusInput["category"] = "other") {
  return { exeNames: [exeName], displayName, category, packageFamily: null };
}

function statusInput(overrides: Partial<ShownStatusInput>): ShownStatusInput {
  return {
    mode: "smart",
    includeBrowsers: false,
    overrides: {},
    overrideKeys: [],
    storedEnabled: false,
    kind: "running",
    backendShown: false,
    exeNames: ["notepad.exe"],
    displayName: "Notepad",
    category: "other",
    packageFamily: null,
    ...overrides,
  };
}

describe("Smart Auto gate mirror", () => {
  it("blocks system noise, sensitive apps, and browsers by default", () => {
    expect(smartBlockReason(gateInput("explorer.exe", "File Explorer"))).toBe("system");
    expect(smartBlockReason(gateInput("Discord.exe", "Discord"))).toBe("system");
    expect(smartBlockReason(gateInput("AMWin-RichPresence.exe", "AMWin"))).toBe("system");
    expect(smartBlockReason(gateInput("Bitwarden.exe", "Bitwarden"))).toBe("sensitive");
    expect(smartBlockReason(gateInput("KeePassXC.exe", "KeePassXC"))).toBe("sensitive");
    expect(smartBlockReason(gateInput("1Password.exe", "1Password"))).toBe("sensitive");
    expect(smartBlockReason(gateInput("chrome.exe", "Google Chrome"))).toBe("browser");
    expect(smartBlockReason(gateInput("zen.exe", "Zen Browser"))).toBe("browser");
    expect(smartBlockReason(gateInput("comet.exe", "Comet", "browser"))).toBe("browser");
    expect(smartGateAllows(gateInput("chrome.exe", "Google Chrome"), false)).toBe(false);
    expect(smartGateAllows(gateInput("chrome.exe", "Google Chrome"), true)).toBe(true);
    expect(smartGateAllows(gateInput("Bitwarden.exe", "Bitwarden"), true)).toBe(false);
    expect(smartGateAllows(gateInput("notepad.exe", "Notepad"), false)).toBe(true);
  });
});

describe("Smart Auto gate mirror — Rust parity", () => {
  // Every name in Rust `SYSTEM_PROCESS_NAMES`
  // (`crates/signal-core/src/identity.rs`) must block as "system" here,
  // including the Chromium/Electron helpers and extensionless kernel names
  // that the shared `isSystemNoiseApp` matcher does not cover.
  const SYSTEM_PROCESS_NAMES = [
    "idle",
    "memcompression",
    "msedgewebview2.exe",
    "crashpad_handler.exe",
    "chrome_crashpad_handler.exe",
    "elevation_service.exe",
    "notification_helper.exe",
    "xboxgamebarwidgetbootstrap.exe",
    "conhost.exe",
    "splwow64.exe",
    "tabtip.exe",
    "useroauth2.exe",
  ];

  it.each(SYSTEM_PROCESS_NAMES)("blocks system process %s by default", (exe) => {
    expect(smartBlockReason(gateInput(exe, "Something"))).toBe("system");
    expect(smartGateAllows(gateInput(exe, "Something"), true)).toBe(false);
  });

  it("runs system display/package checks even when exeNames is empty (built-ins)", () => {
    // Mirrors Rust `smart_block_reason`: display/package refusal happens
    // before (and independently of) the executable list, so a built-in rule
    // with no exe names is still blocked by its system identity.
    expect(
      smartBlockReason({ exeNames: [], displayName: "Task Manager", category: "other", packageFamily: null }),
    ).toBe("system");
    expect(
      smartBlockReason({
        exeNames: [],
        displayName: "Windows Shell",
        category: "other",
        packageFamily: "microsoft.windows.shellexperiencehost_abc123",
      }),
    ).toBe("system");
    expect(
      smartGateAllows(
        { exeNames: [], displayName: "Task Manager", category: "other", packageFamily: null },
        true,
      ),
    ).toBe(false);
    // Non-system built-ins with no exe list still pass / block by category.
    expect(
      smartBlockReason({ exeNames: [], displayName: "OpenCode", category: "agent", packageFamily: null }),
    ).toBeNull();
    expect(
      smartBlockReason({ exeNames: [], displayName: "Comet", category: "browser", packageFamily: null }),
    ).toBe("browser");
  });

  it("classifies an untouched built-in system identity as blocked in Smart mode", () => {
    expect(
      shownStatus(
        statusInput({
          kind: "builtin",
          storedEnabled: null,
          exeNames: [],
          displayName: "Task Manager",
          category: "other",
        }),
      ),
    ).toBe("blocked");
  });
});

describe("shownStatus classification", () => {
  it("is explicit/off only in manual mode regardless of the gate", () => {
    expect(
      shownStatus(statusInput({ mode: "manual", backendShown: true, exeNames: ["chrome.exe"] })),
    ).toBe("explicit");
    expect(
      shownStatus(
        statusInput({
          mode: "manual",
          backendShown: false,
          overrides: { "exe:chrome.exe": "allow" },
          overrideKeys: ["exe:chrome.exe"],
          exeNames: ["chrome.exe"],
          displayName: "Chrome",
        }),
      ),
    ).toBe("off");
  });

  it("marks untouched regular running apps as auto-shown in Smart mode", () => {
    expect(shownStatus(statusInput({ backendShown: true }))).toBe("auto");
    expect(shownStatusLabel("auto", true)).toBe("Shown automatically");
    expect(shownStatusLabel("auto", false)).toBe("Shown on Discord");
  });

  it("marks gate-blocked apps as blocked, browsers only until included", () => {
    const browser = statusInput({ exeNames: ["chrome.exe"], displayName: "Chrome" });
    expect(shownStatus(browser)).toBe("blocked");
    expect(shownStatus({ ...browser, includeBrowsers: true })).toBe("off");
    expect(
      shownStatus(
        statusInput({ exeNames: ["Bitwarden.exe"], displayName: "Bitwarden", includeBrowsers: true }),
      ),
    ).toBe("blocked");
    expect(shownStatusLabel("blocked", true)).toBe("Hidden by Smart Auto");
  });

  it("explicit mute and allow overrides win over the gate", () => {
    expect(
      shownStatus(
        statusInput({
          backendShown: false,
          overrides: { "exe:notepad.exe": "mute" },
          overrideKeys: ["exe:notepad.exe"],
        }),
      ),
    ).toBe("muted");
    expect(
      shownStatus(
        statusInput({
          backendShown: true,
          exeNames: ["chrome.exe"],
          displayName: "Chrome",
          overrides: { "exe:chrome.exe": "allow" },
          overrideKeys: ["exe:chrome.exe"],
        }),
      ),
    ).toBe("explicit");
    expect(shownStatusLabel("muted", true)).toBe("Muted");
  });

  it("distinguishes untouched built-ins from explicitly disabled ones", () => {
    const comet = statusInput({
      kind: "builtin",
      storedEnabled: null,
      exeNames: [],
      displayName: "Comet",
      category: "browser",
    });
    expect(shownStatus(comet)).toBe("blocked");
    expect(shownStatus({ ...comet, storedEnabled: false })).toBe("muted");
    expect(shownStatus({ ...comet, storedEnabled: true, backendShown: true })).toBe("explicit");
    expect(
      shownStatus({
        ...statusInput({ kind: "builtin", storedEnabled: null, displayName: "OpenCode", category: "agent" }),
        backendShown: true,
      }),
    ).toBe("auto");
  });

  // All nine built-in browser executables must mirror the Rust gate
  // (`BROWSER_EXECUTABLES`): blocked by default in Smart Auto, allowed only
  // via includeBrowsers or an explicit per-app allow.
  const BUILTIN_BROWSERS: Array<{ exe: string; name: string }> = [
    { exe: "zen.exe", name: "Zen Browser" },
    { exe: "chrome.exe", name: "Google Chrome" },
    { exe: "msedge.exe", name: "Microsoft Edge" },
    { exe: "firefox.exe", name: "Mozilla Firefox" },
    { exe: "brave.exe", name: "Brave" },
    { exe: "arc.exe", name: "Arc" },
    { exe: "vivaldi.exe", name: "Vivaldi" },
    { exe: "opera.exe", name: "Opera" },
    { exe: "comet.exe", name: "Comet" },
  ];

  it.each(BUILTIN_BROWSERS)("blocks built-in browser $name ($exe) by default in Smart Auto", ({ exe, name }) => {
    // By executable identity and by Browser category alike.
    expect(smartBlockReason(gateInput(exe, name, "browser"))).toBe("browser");
    expect(smartBlockReason(gateInput(exe, name, "other"))).toBe("browser");
    expect(smartGateAllows(gateInput(exe, name, "browser"), false)).toBe(false);
    expect(smartGateAllows(gateInput(exe, name, "browser"), true)).toBe(true);

    const blocked = statusInput({ exeNames: [exe], displayName: name, category: "browser" });
    expect(shownStatus(blocked)).toBe("blocked");
    expect(shownStatusLabel(shownStatus(blocked), true)).toBe("Hidden by Smart Auto");
    // Untouched built-in (storedEnabled null, no exe list on the rule) follows
    // the same Browser-category gate.
    expect(
      shownStatus(
        statusInput({ kind: "builtin", storedEnabled: null, exeNames: [], displayName: name, category: "browser" }),
      ),
    ).toBe("blocked");
  });

  it.each(BUILTIN_BROWSERS)("marks built-in browser $name ($exe) explicit when allowed", ({ exe, name }) => {
    const key = `exe:${exe}`;
    // Explicit per-app allow wins over the default browser block.
    expect(
      shownStatus(
        statusInput({
          exeNames: [exe],
          displayName: name,
          category: "browser",
          backendShown: true,
          overrides: { [key]: "allow" },
          overrideKeys: [key],
        }),
      ),
    ).toBe("explicit");
    expect(shownStatusLabel("explicit", true)).toBe("Shown on Discord");
    // Stored-enabled built-in is explicit too.
    expect(
      shownStatus(
        statusInput({
          kind: "builtin",
          storedEnabled: true,
          exeNames: [exe],
          displayName: name,
          category: "browser",
          backendShown: true,
        }),
      ),
    ).toBe("explicit");
    // Including browsers lifts the block (backend-shown running app: auto).
    expect(
      shownStatus(
        statusInput({
          exeNames: [exe],
          displayName: name,
          category: "browser",
          backendShown: true,
          includeBrowsers: true,
        }),
      ),
    ).toBe("auto");
    expect(
      shownStatus(
        statusInput({
          exeNames: [exe],
          displayName: name,
          category: "browser",
          backendShown: false,
          includeBrowsers: true,
        }),
      ),
    ).toBe("off");
  });

  it("treats a stored-enabled rule as explicit and an untouched rule as automatic", () => {
    expect(
      shownStatus(statusInput({ kind: "configured", storedEnabled: true, backendShown: true })),
    ).toBe("explicit");
    expect(
      shownStatus(statusInput({ kind: "configured", storedEnabled: false, backendShown: true })),
    ).toBe("auto");
  });
});
