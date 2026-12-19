import type { RecapAppTotal } from "../lib/types";
import type { UiRule, UiRunningApp } from "./types";

export interface MergedRecapApp {
  appId: string;
  label: string;
  seconds: number;
}

/**
 * Merge recap rows that share one display label (for example a built-in
 * profile and a legacy duplicate rule tracked under different app IDs).
 * Native totals are untouched; this only groups rows for display.
 */
export function groupRecapAppsByLabel(apps: RecapAppTotal[]): MergedRecapApp[] {
  const byLabel = new Map<string, MergedRecapApp>();
  const sorted = [...apps].sort((a, b) => b.seconds - a.seconds);
  for (const app of sorted) {
    const existing = byLabel.get(app.label);
    if (existing) {
      existing.seconds += app.seconds;
    } else {
      byLabel.set(app.label, { appId: app.appId, label: app.label, seconds: app.seconds });
    }
  }
  return [...byLabel.values()].sort((a, b) => b.seconds - a.seconds);
}

/**
 * Single icon-resolution path shared by Recap and Overview's activity card:
 * rule by app ID first, then by display label (covers legacy recap rows
 * credited to a since-removed duplicate rule, e.g. a universal OpenCode id
 * whose label now belongs to the built-in profile). Running apps supply the
 * stable app key for native icon lookup when no rule matches.
 */
export function resolveRecapIcon(
  appId: string,
  label: string,
  rules: UiRule[],
  runningApps: UiRunningApp[],
) {
  const normalizedLabel = label.trim().toLowerCase();
  const rule =
    rules.find((r) => r.id === appId) ??
    rules.find((r) => r.displayName.trim().toLowerCase() === normalizedLabel);
  const running = runningApps.find(
    (a) =>
      a.profileId === appId ||
      (rule !== undefined && a.key === rule.key) ||
      a.displayName.trim().toLowerCase() === normalizedLabel,
  );
  const appKey =
    rule?.key ??
    running?.key ??
    (appId.startsWith("pkg:") || appId.startsWith("exe:") ? appId : undefined);
  return {
    profileId: rule?.source === "builtin" ? rule.id : (rule?.id ?? running?.profileId ?? appId),
    appKey,
    exeName: rule?.exeName || running?.exeName || undefined,
    category: rule?.category ?? running?.category ?? ("other" as const),
  };
}
