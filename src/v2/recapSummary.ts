// Plain-text summary for the local Recap view. Uses only data already shown
// in the UI (display labels, local dates and durations); no paths or project
// names exist in the recap payload.

import type { RecapDayTotal } from "../lib/types";
import { formatDuration } from "./recapFormat";
import type { MergedRecapApp } from "./recapApps";

export type RecapPeriod = "today" | "last7";

export interface RecapSummaryInput {
  period: RecapPeriod;
  totalSeconds: number;
  apps: MergedRecapApp[];
  days: RecapDayTotal[];
}

export function buildRecapSummary({
  period,
  totalSeconds,
  apps,
  days,
}: RecapSummaryInput): string {
  const todayDate = days.length > 0 ? days[days.length - 1].date : null;
  const periodLabel =
    period === "today"
      ? `Today${todayDate ? ` (${todayDate})` : ""}`
      : "Last 7 days";

  const lines: string[] = [
    "SIGNAL local activity recap",
    `Period: ${periodLabel}`,
    `Total: ${formatDuration(totalSeconds)}`,
  ];

  if (apps.length > 0) {
    lines.push("", "By application:");
    for (const app of apps) {
      lines.push(`- ${app.label}: ${formatDuration(app.seconds)}`);
    }
  }

  if (period === "last7" && days.length > 0) {
    lines.push("", "Daily breakdown:");
    days.forEach((day, index) => {
      const label = index === days.length - 1 ? `Today (${day.date})` : day.date;
      lines.push(`- ${label}: ${formatDuration(day.seconds)}`);
    });
  }

  return lines.join("\n");
}
