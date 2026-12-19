// Smart Auto eligibility mirror for display labels and toggle state.
//
// The Rust core (`crates/signal-core/src/auto_show.rs`) is the canonical
// source of truth for what Smart Auto hides; publication always re-checks
// there. This module mirrors the same blocklist so the UI can explain an
// app's state ("Shown automatically", "Muted", "Hidden by Smart Auto")
// without a backend round-trip. Drift here can only mislabel, never
// publish the wrong thing.

import type { AutoShowMode, AutoShowVisibility, Category } from "../lib/types";
import { isSystemNoiseApp } from "./views/applications/systemApps";

export const AUTO_SHOW_MANUAL_HINT = "Only apps you turn on appear on Discord.";
export const AUTO_SHOW_SMART_HINT =
  "Open apps appear automatically. System tools, password managers, and browsers stay hidden unless you allow them.";

export type SmartBlockReason = "system" | "sensitive" | "browser";
export type ShownStatus = "auto" | "explicit" | "muted" | "blocked" | "off";
export type ShownKind = "builtin" | "configured" | "running";

export interface SmartGateInput {
  exeNames: string[];
  displayName: string;
  category: Category;
  packageFamily?: string | null;
}

export interface ShownStatusInput {
  mode: AutoShowMode;
  includeBrowsers: boolean;
  overrides: Record<string, AutoShowVisibility>;
  /** Override keys to try, in order (profile id before canonical key). */
  overrideKeys: string[];
  /** Stored enabled state; `null` only for untouched built-in profiles. */
  storedEnabled: boolean | null;
  kind: ShownKind;
  /** Backend-effective shown state (DetectedApp/RunningApp `enabled`). */
  backendShown: boolean;
  exeNames: string[];
  displayName: string;
  category: Category;
  packageFamily?: string | null;
}

const BROWSER_EXECUTABLES = new Set([
  "zen.exe",
  "chrome.exe",
  "msedge.exe",
  "firefox.exe",
  "brave.exe",
  "arc.exe",
  "vivaldi.exe",
  "opera.exe",
  "comet.exe",
]);

const SENSITIVE_EXECUTABLES = new Set([
  "bitwarden.exe",
  "1password.exe",
  "keepassxc.exe",
  "keepass.exe",
  "keepass2.exe",
  "protonpass.exe",
  "wireguard.exe",
  "openvpn.exe",
  "openvpn-gui.exe",
  "openvpnconnect.exe",
  "nordvpn.exe",
  "expressvpn.exe",
  "surfshark.exe",
  "protonvpn.exe",
  "mullvadvpn.exe",
  "ivpn.exe",
  "authy.exe",
]);

const SENSITIVE_KEYWORDS = [
  "bitwarden",
  "1password",
  "keepass",
  "protonpass",
  "proton pass",
  "nordvpn",
  "expressvpn",
  "surfshark",
  "protonvpn",
  "proton vpn",
  "wireguard",
  "openvpn",
  "mullvad",
  "tunnelbear",
  "authy",
];

function baseExeName(value: string): string {
  const normalized = value.trim().toLowerCase();
  if (!normalized) return "";
  return normalized.split(/[\\/]/).pop() ?? normalized;
}

function exeStem(value: string): string {
  const base = baseExeName(value);
  return base.endsWith(".exe") ? base.slice(0, -4) : base;
}

function containsKeyword(haystack: string, keyword: string): boolean {
  if (haystack.includes(keyword)) return true;
  const squashedHaystack = haystack.replace(/ /g, "");
  const squashedKeyword = keyword.replace(/ /g, "");
  return squashedKeyword.length > 0 && squashedHaystack.includes(squashedKeyword);
}

// Extra system processes from the Rust core `SYSTEM_PROCESS_NAMES` list
// (`crates/signal-core/src/identity.rs`) that the shared `isSystemNoiseApp`
// matcher does not cover. Mirrors the canonical list exactly, including the
// extensionless kernel names (`idle`, `memcompression`) and the
// Chromium/Electron helpers.
const SYSTEM_EXTRAS = new Set([
  "conhost.exe",
  "splwow64.exe",
  "tabtip.exe",
  "useroauth2.exe",
  "idle",
  "memcompression",
  "msedgewebview2.exe",
  "crashpad_handler.exe",
  "chrome_crashpad_handler.exe",
  "elevation_service.exe",
  "notification_helper.exe",
  "xboxgamebarwidgetbootstrap.exe",
]);

function isInstallerExe(exeName: string): boolean {
  const stem = exeStem(exeName);
  return (
    stem.includes("setup") ||
    stem.includes("install") ||
    stem.includes("updater") ||
    stem.endsWith("update") ||
    stem === "uninstall" ||
    stem === "unins000"
  );
}

function isSensitiveApp(exeNames: string[], displayName: string): boolean {
  const name = displayName.trim().toLowerCase();
  if (name && SENSITIVE_KEYWORDS.some((keyword) => containsKeyword(name, keyword))) {
    return true;
  }
  return exeNames.some((exe) => {
    const base = baseExeName(exe);
    if (!base) return false;
    if (SENSITIVE_EXECUTABLES.has(base)) return true;
    const stem = exeStem(base);
    return SENSITIVE_KEYWORDS.some((keyword) => containsKeyword(stem, keyword));
  });
}

/**
 * Why Smart Auto hides an app by default, mirroring the Rust gate.
 * System noise is delegated to the shared `isSystemNoiseApp` matcher so the
 * Running-list filter and the Smart Auto gate never diverge on shell apps.
 */
export function smartBlockReason(input: SmartGateInput): SmartBlockReason | null {
  const exeNames = input.exeNames ?? [];
  // System display-name / package-family checks run unconditionally, mirroring
  // Rust `smart_block_reason` (which refuses system identities before looking
  // at executables). Built-in rules carry `exeNames: []`, so delegating only
  // per-executable would skip this gate entirely for them.
  const isSystemIdentity = isSystemNoiseApp({
    displayName: input.displayName,
    exeName: "",
    packageFamily: input.packageFamily,
  });
  const isSystem =
    isSystemIdentity ||
    exeNames.some((exe) =>
      isSystemNoiseApp({ displayName: input.displayName, exeName: exe, packageFamily: input.packageFamily }),
    ) ||
    exeNames.some((exe) => SYSTEM_EXTRAS.has(baseExeName(exe))) ||
    exeNames.some(isInstallerExe);
  if (isSystem) return "system";
  if (isSensitiveApp(exeNames, input.displayName)) return "sensitive";
  if (
    input.category === "browser" ||
    exeNames.some((exe) => BROWSER_EXECUTABLES.has(baseExeName(exe)))
  ) {
    return "browser";
  }
  return null;
}

/** Whether the Smart Auto default gate lets this app show. */
export function smartGateAllows(input: SmartGateInput, includeBrowsers: boolean): boolean {
  const reason = smartBlockReason(input);
  if (reason === null) return true;
  if (reason === "browser") return includeBrowsers;
  return false;
}

function explicitOverride(
  overrides: Record<string, AutoShowVisibility>,
  keys: string[],
): AutoShowVisibility | null {
  for (const key of keys) {
    const value = overrides[key];
    if (value) return value;
  }
  return null;
}

/**
 * Classifies why an app is shown or hidden, mirroring the Rust resolution:
 * explicit override first, then stored state, then the Smart Auto gate.
 * Manual mode only ever yields "explicit" or "off".
 */
export function shownStatus(input: ShownStatusInput): ShownStatus {
  if (input.mode === "manual") {
    return input.backendShown ? "explicit" : "off";
  }
  const override = explicitOverride(input.overrides ?? {}, input.overrideKeys ?? []);
  if (override === "mute") return "muted";
  if (override === "allow") return "explicit";
  // An untouched built-in (`null`) follows the gate; a saved `false` is an
  // explicit mute. Untouched rules (`false`) also follow the gate, while a
  // stored `true` is an explicit allow.
  if (input.kind === "builtin" && input.storedEnabled === false) return "muted";
  const explicitStored =
    input.kind === "running"
      ? false
      : input.kind === "builtin"
        ? input.storedEnabled === true
        : input.storedEnabled === true;
  if (explicitStored) {
    return input.backendShown ? "explicit" : "off";
  }
  if (!input.backendShown) {
    const gateInput: SmartGateInput = {
      exeNames: input.exeNames,
      displayName: input.displayName,
      category: input.category,
      packageFamily: input.packageFamily,
    };
    return smartGateAllows(gateInput, input.includeBrowsers) ? "off" : "blocked";
  }
  return "auto";
}

/** Subtle status text for list/inspector rows. */
export function shownStatusLabel(status: ShownStatus, running: boolean): string {
  switch (status) {
    case "auto":
      return running ? "Shown automatically" : "Shown on Discord";
    case "explicit":
      return "Shown on Discord";
    case "muted":
      return "Muted";
    case "blocked":
      return "Hidden by Smart Auto";
    case "off":
      return "Not shown";
  }
}
