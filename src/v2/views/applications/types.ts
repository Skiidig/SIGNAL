import { getBuiltinProfileIdForExe } from "../../../lib/appArtwork";
import type { Category, PresenceButton } from "../../../lib/types";
import type { ShownStatus } from "../../autoShow";
import type { UiRule } from "../../types";

export type AppsTab = "running" | "installed" | "configured";
export type StatusFilter = "all" | "active" | "smartHidden" | "notShown" | "unconfigured";
export type CategoryFilter = "all" | Category;

/**
 * Mutually exclusive bucket used by the status filter chips and counts.
 * Smart Auto hidden takes precedence over "active"/"not configured" so the
 * "Hidden by Smart Auto" filter always explains why an app is not shown.
 */
export type AppStatusBucket = "active" | "smartHidden" | "notShown" | "unconfigured";

/** "All categories" passes everything; otherwise an exact category match. */
export function matchesCategoryFilter(filter: CategoryFilter, category: Category): boolean {
  return filter === "all" || filter === category;
}

export function classifyAppStatus(input: {
  shown: boolean;
  shownStatus: ShownStatus;
  configured: boolean;
}): AppStatusBucket {
  if (input.shownStatus === "blocked") return "smartHidden";
  if (input.shown) return "active";
  if (!input.configured) return "unconfigured";
  return "notShown";
}

export function matchesStatusFilter(filter: StatusFilter, bucket: AppStatusBucket): boolean {
  return filter === "all" || filter === bucket;
}

export type PendingNavigation =
  | { kind: "rule"; ruleId: string }
  | { kind: "newRule"; rule: UiRule }
  | { kind: "custom" }
  | { kind: "closeDrawer" };

export interface RunningAppLookup {
  key: string;
  profileId?: string | null;
  exeName?: string;
  displayName?: string;
}

/**
 * The saved rule that owns a running app, matched in order by profile ID,
 * app key, executable name, then (only when unambiguous) display name.
 * Built-in rules built from `detected` may carry no exe names, and a
 * running app's profileId/key can disagree across exe variants
 * (e.g. "T3 Code (Beta).exe"), so every identity SIGNAL has is tried
 * before an app is treated as unconfigured.
 */
export function findRuleForRunning(rules: UiRule[], app: RunningAppLookup): UiRule | null {
  if (app.profileId) {
    const byId = rules.find((rule) => rule.id === app.profileId);
    if (byId) return byId;
  }
  const byKey = rules.find((rule) => rule.key === app.key);
  if (byKey) return byKey;
  const exe = app.exeName?.trim().toLowerCase();
  if (exe) {
    const byExe = rules.find(
      (rule) =>
        (rule.exeName !== "" && rule.exeName.toLowerCase() === exe) ||
        rule.exeNames.some((name) => name.toLowerCase() === exe),
    );
    if (byExe) return byExe;
    const builtinId =
      exe === "claude.exe" && app.displayName && /desktop/i.test(app.displayName)
        ? "claude-desktop"
        : getBuiltinProfileIdForExe(exe);
    if (builtinId) {
      const byBuiltin = rules.find((rule) => rule.id === builtinId);
      if (byBuiltin) return byBuiltin;
    }
  }
  const name = app.displayName?.trim().toLowerCase();
  if (name) {
    const byName = rules.filter((rule) => rule.displayName.trim().toLowerCase() === name);
    if (byName.length === 1) return byName[0];
  }
  return null;
}

export interface InstalledAppLookup {
  key: string;
  exeName?: string;
  displayName?: string;
}

function exeFromCatalogKey(key: string): string | null {
  const trimmed = key.trim();
  if (!trimmed.toLowerCase().startsWith("exe:")) return null;
  const exe = trimmed.slice("exe:".length).split("#")[0]?.trim().toLowerCase() ?? "";
  return exe.length > 0 ? exe : null;
}

function builtinProfileIdForLookup(exeName: string | undefined, displayName?: string): string | null {
  if (!exeName) return null;
  const exe = exeName.trim().toLowerCase();
  if (exe === "claude.exe" && displayName && /desktop/i.test(displayName)) {
    return "claude-desktop";
  }
  return getBuiltinProfileIdForExe(exe);
}

/** The built-in rule owning an executable, matched by profile id or exe names. */
export function findBuiltinRuleForExe(
  rules: UiRule[],
  exeName: string,
  displayName?: string,
): UiRule | null {
  const exe = exeName.trim().toLowerCase();
  const builtinId = builtinProfileIdForLookup(exe, displayName);
  if (builtinId) {
    const byId =
      rules.find((rule) => rule.source === "builtin" && rule.id === builtinId) ??
      rules.find((rule) => rule.id === builtinId);
    if (byId) return byId;
  }
  if (!exe) return null;
  return (
    rules.find(
      (rule) =>
        rule.source === "builtin" &&
        ((rule.exeName !== "" && rule.exeName.toLowerCase() === exe) ||
          rule.exeNames.some((name) => name.toLowerCase() === exe)),
    ) ?? null
  );
}

/**
 * The saved rule that owns an Installed catalog entry. Catalog keys carry a
 * publisher suffix (`exe:code.exe#microsoft`) that rarely equals a rule key,
 * so match by exact key, then by the built-in profile owning the exe, then
 * by exe name, then (only when unambiguous) by display name.
 */
export function findRuleForInstalled(rules: UiRule[], entry: InstalledAppLookup): UiRule | null {
  const byKey = rules.find((rule) => rule.key === entry.key);
  if (byKey) {
    // A pre-existing universal duplicate for a built-in's exe must not hide
    // the built-in: prefer the built-in owner when the exe maps to one.
    const builtin = entry.exeName
      ? findBuiltinRuleForExe(rules, entry.exeName, entry.displayName)
      : null;
    if (builtin && builtin.id !== byKey.id && byKey.source !== "builtin") return builtin;
    return byKey;
  }
  const candidateExes = [entry.exeName, exeFromCatalogKey(entry.key) ?? undefined].filter(
    (value): value is string => typeof value === "string" && value.trim().length > 0,
  );
  for (const exe of candidateExes) {
    const builtin = findBuiltinRuleForExe(rules, exe, entry.displayName);
    if (builtin) return builtin;
  }
  const exe = candidateExes[0]?.trim().toLowerCase();
  if (exe) {
    const byExe = rules.find(
      (rule) =>
        (rule.exeName !== "" && rule.exeName.toLowerCase() === exe) ||
        rule.exeNames.some((name) => name.toLowerCase() === exe),
    );
    if (byExe) return byExe;
  }
  const name = entry.displayName?.trim().toLowerCase();
  if (name) {
    const byName = rules.filter((rule) => rule.displayName.trim().toLowerCase() === name);
    if (byName.length === 1) return byName[0];
  }
  return null;
}

/**
 * Resolve a deep-link candidate (a rule ID, a `new:<key>` synthetic draft
 * ID, an app key, a profile ID, or an exe name) to the rule ID to select.
 * A pending draft wins over a saved rule for the same key so the
 * customization panel opens on the draft the user just created.
 */
export function resolveDeepLinkRuleId(
  rules: UiRule[],
  runningApps: RunningAppLookup[],
  candidate: string | null,
  pendingRule: UiRule | null,
): string | null {
  if (!candidate) return null;
  if (pendingRule && (pendingRule.id === candidate || pendingRule.key === candidate)) {
    return pendingRule.id;
  }
  const byId = rules.find((rule) => rule.id === candidate);
  if (byId) return byId.id;
  const bare = candidate.startsWith("new:") ? candidate.slice("new:".length) : candidate;
  if (pendingRule && pendingRule.key === bare) return pendingRule.id;
  const byKeyOrId = rules.find((rule) => rule.key === bare || rule.id === bare);
  if (byKeyOrId) return byKeyOrId.id;
  const bareExe = bare.trim().toLowerCase();
  if (bareExe) {
    const byExe = rules.find(
      (rule) =>
        (rule.exeName !== "" && rule.exeName.toLowerCase() === bareExe) ||
        rule.exeNames.some((name) => name.toLowerCase() === bareExe),
    );
    if (byExe) return byExe.id;
  }
  const running =
    runningApps.find(
      (app) =>
        app.key === bare ||
        app.profileId === bare ||
        app.exeName?.trim().toLowerCase() === bareExe,
    ) ?? null;
  if (running) {
    if (pendingRule && pendingRule.key === running.key) return pendingRule.id;
    const rule = findRuleForRunning(rules, running);
    if (rule) return rule.id;
  }
  return pendingRule && pendingRule.id === candidate ? pendingRule.id : null;
}

export type SanitizedDraft = {
  displayName: string;
  details: string;
  state: string;
  largeText: string;
  smallText: string;
  status: "pending" | "ready" | "error";
};

export const emptySanitizedDraft: SanitizedDraft = {
  displayName: "",
  details: "",
  state: "",
  largeText: "",
  smallText: "",
  status: "ready",
};

/** Raw identity of an app that has no saved SIGNAL rule yet. */
export interface NewRuleSource {
  key: string;
  displayName: string;
  exeName: string;
  company: string;
  category: Category;
  packageFamily: string | null;
  identity: UiRule["identity"];
}

/** Fields accepted by the custom-rule creation flow. */
export interface CustomRuleDraftInput {
  displayName: string;
  exeName: string;
  pathContains: string;
  excludePath: string;
  category: Category;
  priority: number;
  iconUrl?: string;
  buttons?: PresenceButton[];
}
