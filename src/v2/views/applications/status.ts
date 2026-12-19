import { getBuiltinProfileIdForExe } from "../../../lib/appArtwork";
import { smartBlockReason, type ShownStatus } from "../../autoShow";
import { resolveSmartDefaults } from "../../smartDefaults";
import type { UiCatalogEntry, UiRule, UiRunningApp, UiSettings } from "../../types";

export interface EffectiveAppStatus {
  /** Whether SIGNAL has a saved rule/profile for this app. */
  configured: boolean;
  /** Switch state: effectively shown on Discord. */
  shown: boolean;
  shownStatus: ShownStatus;
}

/** Effective status for a running app, preferring its matching rule. */
export function runningAppStatus(rule: UiRule | null, app: UiRunningApp): EffectiveAppStatus {
  return {
    configured: Boolean(rule) || app.configured,
    shown: rule ? rule.enabled : app.enabled,
    shownStatus: rule ? rule.shownStatus : app.shownStatus,
  };
}

/** Category for an installed entry: its rule's, else the smart-default guess. */
export function installedCategory(rule: UiRule | null, entry: UiCatalogEntry) {
  return rule?.category ?? resolveSmartDefaults(entry).category;
}

function installedOverride(
  rule: UiRule | null,
  entry: UiCatalogEntry,
  overrides: UiSettings["autoShowOverrides"] | undefined,
) {
  if (!overrides) return null;
  const keys = [
    entry.key,
    rule?.id,
    rule?.key,
    getBuiltinProfileIdForExe(entry.exeName) ?? undefined,
  ].filter((key): key is string => typeof key === "string" && key.length > 0);
  for (const key of keys) {
    const value = overrides[key];
    if (value) return value;
  }
  return null;
}

/**
 * Effective status for an installed catalog entry. Unconfigured entries have
 * no backend profile yet, so mirror the Smart Auto gate locally to explain
 * whether opening the app would show it or why Smart Auto would hide it.
 * Explicit Smart Auto overrides (by catalog key, rule id/key, or the
 * built-in profile owning the exe) take precedence in Smart mode.
 */
export function installedAppStatus(
  rule: UiRule | null,
  entry: UiCatalogEntry,
  settings: Pick<UiSettings, "autoShowMode" | "smartAutoIncludeBrowsers"> & {
    autoShowOverrides?: UiSettings["autoShowOverrides"];
  },
): EffectiveAppStatus {
  const configured = Boolean(rule);
  if (settings.autoShowMode === "smart") {
    const override = installedOverride(rule, entry, settings.autoShowOverrides);
    if (override === "mute") {
      return { configured, shown: false, shownStatus: "muted" };
    }
    if (override === "allow") {
      return {
        configured,
        shown: true,
        shownStatus: rule ? "explicit" : "auto",
      };
    }
  }
  const shown = Boolean(rule?.enabled);
  if (rule) {
    return { configured, shown, shownStatus: rule.shownStatus };
  }
  if (settings.autoShowMode !== "smart") {
    return { configured, shown, shownStatus: "off" };
  }
  const reason = smartBlockReason({
    exeNames: [entry.exeName],
    displayName: entry.displayName,
    category: installedCategory(null, entry),
    packageFamily: entry.packageFamily,
  });
  const allowed =
    reason === null || (reason === "browser" && settings.smartAutoIncludeBrowsers);
  return { configured, shown, shownStatus: allowed ? "auto" : "blocked" };
}

export function ruleStatus(rule: UiRule): EffectiveAppStatus {
  return { configured: true, shown: rule.enabled, shownStatus: rule.shownStatus };
}
