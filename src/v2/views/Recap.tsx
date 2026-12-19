// Local Activity Recap: 100% offline totals from the native recap store.
// Only app IDs, display labels, local dates and active seconds reach this
// view — no window titles, paths or project names exist in the data.

import { useCallback, useEffect, useId, useMemo, useState } from "react";
import type { ActivityRecapView } from "../../lib/types";
import { commands, errorMessage } from "../../lib/bridge";
import { Button, Segmented } from "../Primitives";
import { AppIcon } from "../Icons";
import type { UiRule, UiRunningApp } from "../types";
import { groupRecapAppsByLabel, resolveRecapIcon } from "../recapApps";
import { formatDuration } from "../recapFormat";
import { buildRecapSummary } from "../recapSummary";

export { formatDuration } from "../recapFormat";

type Period = "today" | "last7";
type NotifyTone = "default" | "accent" | "warn" | "danger";

function weekdayLabel(date: string): string {
  const [year, month, day] = date.split("-").map(Number);
  if (!year || !month || !day) return date;
  return new Date(year, month - 1, day).toLocaleDateString(undefined, {
    weekday: "short",
  });
}

export function Recap({
  onNotify,
  rules = [],
  runningApps = [],
}: {
  onNotify: (tone: NotifyTone, message: string) => void;
  rules?: UiRule[];
  runningApps?: UiRunningApp[];
}) {
  const [data, setData] = useState<ActivityRecapView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [copying, setCopying] = useState(false);
  const [period, setPeriod] = useState<Period>("last7");
  const [confirmingClear, setConfirmingClear] = useState(false);
  const [clearing, setClearing] = useState(false);
  const appsTitleId = useId();
  const daysTitleId = useId();

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setData(await commands.getActivityRecap());
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const total = period === "today" ? (data?.todaySeconds ?? 0) : (data?.last7Seconds ?? 0);
  const apps = groupRecapAppsByLabel(
    period === "today" ? (data?.appsToday ?? []) : (data?.appsLast7 ?? []),
  );
  const days = data?.days ?? [];
  const maxApp = useMemo(() => apps.reduce((max, app) => Math.max(max, app.seconds), 0), [apps]);
  const maxDay = useMemo(
    () => days.reduce((max, day) => Math.max(max, day.seconds), 0),
    [days],
  );
  const hasAnyActivity = data !== null && data.last7Seconds > 0;
  const periodHasActivity = total > 0;

  const clearRecap = async () => {
    setClearing(true);
    try {
      const view = await commands.clearActivityRecap();
      setData(view);
      setConfirmingClear(false);
      onNotify("accent", "Local recap cleared");
    } catch (cause) {
      onNotify("warn", errorMessage(cause));
    } finally {
      setClearing(false);
    }
  };

  const copySummary = async () => {
    if (!data || !periodHasActivity) return;
    const summary = buildRecapSummary({ period, totalSeconds: total, apps, days });
    setCopying(true);
    try {
      await navigator.clipboard.writeText(summary);
      onNotify("accent", "Recap summary copied");
    } catch {
      onNotify("warn", "Could not copy the summary to the clipboard");
    } finally {
      setCopying(false);
    }
  };

  return (
    <div className="recap-layout">
      <section className="panel recap-panel" aria-label="Local activity recap">
        <div className="panel-head">
          <div>
            <h2 className="panel-title">Local activity recap</h2>
            <p className="panel-desc">
              Active time per application, stored only on this device. Shows today and the last 7
              days; history is pruned after 90 days.
            </p>
          </div>
          <div className="recap-head-actions">
            <Button
              variant="ghost"
              size="sm"
              icon="copy"
              onClick={() => void copySummary()}
              disabled={loading || copying || !data || !periodHasActivity}
              ariaBusy={copying}
            >
              {copying ? "Copying…" : "Copy summary"}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              icon="refresh"
              onClick={() => void load()}
              disabled={loading}
              ariaBusy={loading}
            >
              {loading ? "Reading…" : "Refresh"}
            </Button>
          </div>
        </div>

        {error && data ? (
          <div className="inline-alert is-danger" role="alert">
            <span>{error}</span>
          </div>
        ) : null}

        <div className="recap-controls">
          <Segmented<Period>
            label="Recap period"
            value={period}
            options={[
              { value: "today", label: "Today" },
              { value: "last7", label: "Last 7 days" },
            ]}
            onChange={(next) => {
              setPeriod(next);
              setConfirmingClear(false);
            }}
          />
          <div
            className="recap-total"
            aria-label={`${period === "today" ? "Today" : "Last 7 days"} total`}
          >
            <span className="recap-total-value tabular">{formatDuration(total)}</span>
            <span className="recap-total-label">
              {period === "today" ? "tracked today" : "tracked in the last 7 days"}
            </span>
          </div>
        </div>

        {loading && !data ? (
          <p className="field-hint" role="status">
            Reading local recap…
          </p>
        ) : error && !data ? (
          <div className="recap-empty recap-empty-error" role="alert">
            <p>Could not read local recap.</p>
            <p className="field-hint">{error}</p>
            <Button
              variant="secondary"
              size="sm"
              icon="refresh"
              onClick={() => void load()}
              disabled={loading}
              ariaBusy={loading}
            >
              {loading ? "Reading…" : "Try again"}
            </Button>
          </div>
        ) : !data || !hasAnyActivity ? (
          <div className="recap-empty" role="status">
            <p>No tracked activity yet.</p>
            <p className="field-hint">
              Time appears here while SIGNAL is actively tracking a selected application. Paused,
              idle and suspended time is not counted.
            </p>
          </div>
        ) : (
          <>
            <section className="recap-section" aria-labelledby={appsTitleId}>
              <h3 id={appsTitleId} className="recap-section-title">
                By application
              </h3>
              {apps.length === 0 || !periodHasActivity ? (
                <div className="recap-empty recap-empty-period" role="status">
                  <p>
                    {period === "today"
                      ? "Nothing tracked today yet."
                      : "No tracked applications for this period."}
                  </p>
                  {period === "today" ? (
                    <p className="field-hint">
                      Switch to Last 7 days to see earlier activity.
                    </p>
                  ) : null}
                  {period === "today" ? (
                    <Button variant="secondary" size="sm" onClick={() => setPeriod("last7")}>
                      View last 7 days
                    </Button>
                  ) : null}
                </div>
              ) : (
                <ul className="recap-rows" aria-label="Active time by application">
                  {apps.map((app) => {
                    const icon = resolveRecapIcon(app.appId, app.label, rules, runningApps);
                    return (
                      <li
                        key={app.appId}
                        className={`recap-row ${app.seconds <= 0 ? "is-zero" : ""}`.trim()}
                      >
                        <span className="recap-row-label">
                          <AppIcon
                            profileId={icon.profileId}
                            appKey={icon.appKey}
                            name={app.label}
                            category={icon.category}
                            size={24}
                          />
                          <span className="recap-app-name">{app.label}</span>
                        </span>
                        <span className="recap-bar" aria-hidden="true">
                          <span
                            className="recap-bar-fill"
                            style={{ width: `${maxApp > 0 ? (app.seconds / maxApp) * 100 : 0}%` }}
                          />
                        </span>
                        <span className="recap-row-value tabular">{formatDuration(app.seconds)}</span>
                      </li>
                    );
                  })}
                </ul>
              )}
            </section>

            <section className="recap-section" aria-labelledby={daysTitleId}>
              <div className="recap-section-head">
                <h3 id={daysTitleId} className="recap-section-title">
                  Daily breakdown
                </h3>
                <span className="recap-section-meta">Last 7 days</span>
              </div>
              {days.length === 0 ? (
                <p className="field-hint">No daily totals for the last 7 days.</p>
              ) : (
                <ul className="recap-rows" aria-label="Active time by day, last 7 days">
                  {days.map((day, index, all) => {
                    const isToday = index === all.length - 1;
                    return (
                      <li
                        key={day.date}
                        className={`recap-row${day.seconds <= 0 ? " is-zero" : ""}${
                          isToday ? " is-today" : ""
                        }`}
                      >
                        <span className="recap-row-label">
                          <span className="recap-day-name">
                            {isToday ? "Today" : weekdayLabel(day.date)}
                          </span>
                          <span className="recap-row-date mono tabular">{day.date}</span>
                        </span>
                        <span className="recap-bar" aria-hidden="true">
                          <span
                            className="recap-bar-fill"
                            style={{ width: `${maxDay > 0 ? (day.seconds / maxDay) * 100 : 0}%` }}
                          />
                        </span>
                        <span className="recap-row-value tabular">
                          {formatDuration(day.seconds)}
                        </span>
                      </li>
                    );
                  })}
                </ul>
              )}
            </section>
          </>
        )}

        <div className="recap-clear">
          {confirmingClear ? (
            <div
              className="recap-clear-confirm"
              role="alertdialog"
              aria-label="Confirm clearing local recap"
            >
              <span>Clear all local recap history? This cannot be undone.</span>
              <Button
                variant="danger"
                size="sm"
                icon="trash"
                onClick={() => void clearRecap()}
                disabled={clearing}
                ariaBusy={clearing}
              >
                {clearing ? "Clearing…" : "Clear all recap history"}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setConfirmingClear(false)}
                disabled={clearing}
              >
                Cancel
              </Button>
            </div>
          ) : (
            <Button
              variant="ghost"
              size="sm"
              icon="trash"
              onClick={() => setConfirmingClear(true)}
              disabled={!hasAnyActivity || clearing}
            >
              Clear local recap
            </Button>
          )}
        </div>
      </section>
    </div>
  );
}
