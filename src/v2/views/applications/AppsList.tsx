import { useRef, useState } from "react";
import type { AutoShowVisibility } from "../../../lib/types";
import { shownStatusLabel } from "../../autoShow";
import type { UiCatalogEntry, UiRule, UiRunningApp, UiSettings, UiTrace } from "../../types";
import { formatSessionClock } from "../../sessionClock";
import { SessionClock } from "../../sessionClockView";
import { AppIcon } from "../../Icons";
import { Button, EmptyState, IconButton } from "../../Primitives";
import type { AppsTab, NewRuleSource } from "./types";

function sourceFromRunning(app: UiRunningApp): NewRuleSource {
  return {
    key: app.key,
    displayName: app.displayName,
    exeName: app.exeName,
    company: app.company ?? "",
    category: app.category,
    packageFamily: app.packageFamily,
    identity: app.identity,
  };
}

function sourceFromInstalled(entry: UiCatalogEntry): NewRuleSource {
  return {
    key: entry.key,
    displayName: entry.displayName,
    exeName: entry.exeName,
    company: entry.company,
    category: entry.category,
    packageFamily: entry.packageFamily,
    identity: entry.identity,
  };
}

function SelectedIndicator({ live }: { live: boolean }) {
  return (
    <span className={`status-line${live ? " is-live" : ""}`.trim()}>
      <span className={`status-dot ${live ? "is-live" : "is-active"}`} aria-hidden="true" />
      <span className="status-text">{live ? "Live" : "Selected"}</span>
    </span>
  );
}

function RowSwitch({
  name,
  checked,
  pending,
  onChange,
}: {
  name: string;
  checked: boolean;
  pending: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={`Show on Discord: ${name}`}
      title="Show on Discord"
      aria-disabled={pending || undefined}
      aria-busy={pending || undefined}
      className="switch-btn row-switch"
      onClick={() => {
        if (!pending) onChange(!checked);
      }}
    >
      <span className="switch-track" aria-hidden="true">
        <span className="switch-thumb" />
      </span>
    </button>
  );
}

export interface AppsListProps {
  tab: AppsTab;
  rules: UiRule[];
  running: UiRunningApp[];
  allRunningApps: UiRunningApp[];
  hiddenRunningCount: number;
  showHiddenApps: boolean;
  onToggleShowHidden: () => void;
  noiseHiddenCount: number;
  installed: UiCatalogEntry[];
  configured: UiRule[];
  hasConfiguredRules: boolean;
  selectedRuleId: string | null;
  trace: UiTrace;
  isLiveTransport: boolean;
  settings: UiSettings;
  mutedAppKeys: Set<string>;
  filtersActive: boolean;
  movingRuleId: string | null;
  onOpenRule: (ruleId: string) => void;
  onCustomizeNew: (source: NewRuleSource) => void;
  onToggleRule: (rule: UiRule, enabled: boolean) => Promise<boolean>;
  onEnableUnconfigured: (source: NewRuleSource) => Promise<boolean>;
  onSetObservedAppMuted: (key: string, muted: boolean) => void;
  onSetAutoShowOverride: (key: string, visibility: AutoShowVisibility) => Promise<boolean>;
  onMovePriority: (ruleId: string, direction: "up" | "down") => void;
}

export function AppsList({
  tab,
  rules,
  running,
  allRunningApps,
  hiddenRunningCount,
  showHiddenApps,
  onToggleShowHidden,
  noiseHiddenCount,
  installed,
  configured,
  hasConfiguredRules,
  selectedRuleId,
  trace,
  isLiveTransport,
  settings,
  mutedAppKeys,
  filtersActive,
  movingRuleId,
  onOpenRule,
  onCustomizeNew,
  onToggleRule,
  onEnableUnconfigured,
  onSetObservedAppMuted,
  onSetAutoShowOverride,
  onMovePriority,
}: AppsListProps) {
  const pendingRef = useRef<Set<string>>(new Set());
  const [pendingKeys, setPendingKeys] = useState<Set<string>>(() => new Set());

  const runToggle = async (pendingKey: string, action: () => Promise<boolean>) => {
    if (pendingRef.current.has(pendingKey)) return;
    pendingRef.current.add(pendingKey);
    setPendingKeys(new Set(pendingRef.current));
    try {
      await action();
    } finally {
      pendingRef.current.delete(pendingKey);
      setPendingKeys(new Set(pendingRef.current));
    }
  };

  const showPriorityOrder = settings.selectionMode === "priority" && !filtersActive;
  const hiddenToggleLabel = `${showHiddenApps ? "Hide hidden" : "Show hidden"} (${hiddenRunningCount})`;
  const hiddenMutedEmpty = hiddenRunningCount > 0 && !showHiddenApps;
  const noiseOnlyEmpty = !filtersActive && noiseHiddenCount > 0;

  return (
    <section className="apps-list-pane" aria-label="Applications list">
      {tab === "running" && settings.showRunningApps && hiddenRunningCount > 0 ? (
        <div className="hidden-filter-row">
          <Button
            variant="ghost"
            size="sm"
            icon={showHiddenApps ? "eyeOff" : "eye"}
            ariaPressed={showHiddenApps}
            ariaLabel={hiddenToggleLabel}
            onClick={onToggleShowHidden}
          >
            {hiddenToggleLabel}
          </Button>
        </div>
      ) : null}

      {tab === "running" ? (
        !settings.showRunningApps ? (
          <EmptyState
            icon="shield"
            title="Running apps are off"
            body="Turn on Show running applications in Settings → Privacy to see apps as they open."
          />
        ) : running.length === 0 ? (
          <EmptyState
            icon={hiddenMutedEmpty ? "eyeOff" : "apps"}
            title={
              hiddenMutedEmpty
                ? "No visible running apps"
                : noiseOnlyEmpty
                  ? "No apps to show"
                  : "No matching running apps"
            }
            body={
              hiddenMutedEmpty
                ? "Hidden apps can be restored at any time with Show hidden."
                : noiseOnlyEmpty
                  ? "System apps are hidden from this list. Search for an app by name to find it."
                  : "Try a different search or filter, or switch to Installed to add an app."
            }
          />
        ) : (
          <>
            <ul className="app-list">
              {running.map((app) => {
                const rule =
                  rules.find((r) => r.key === app.key || r.id === app.profileId) ?? null;
                const name = rule?.displayName ?? app.displayName;
                const shown = rule ? rule.enabled : app.enabled;
                const statusText = rule
                  ? shownStatusLabel(rule.shownStatus, true)
                  : shownStatusLabel(app.shownStatus, true);
                const isMuted = !rule && mutedAppKeys.has(app.key);
                const isSelectedForPreview = trace.selectedRunning?.key === app.key;
                const isInspected = rule !== null && selectedRuleId === rule.id;
                const pendingKey = rule ? rule.id : app.key;
                const pending = pendingKeys.has(pendingKey);
                const source = sourceFromRunning(app);

                return (
                  <li
                    key={app.key}
                    className={`app-row ${isInspected ? "is-selected" : ""}`.trim()}
                  >
                    <button
                      type="button"
                      className="app-row-trigger"
                      onClick={() => (rule ? onOpenRule(rule.id) : onCustomizeNew(source))}
                    >
                      <AppIcon
                        profileId={rule?.id}
                        appKey={rule?.key ?? app.key}
                        name={name}
                        category={rule?.category ?? app.category}
                        size={32}
                      />
                      <div className="app-row-copy">
                        <div className="app-row-title-line">
                          <span className="app-row-name">{name}</span>
                          {isSelectedForPreview ? (
                            <SelectedIndicator live={isLiveTransport} />
                          ) : null}
                        </div>
                        <span className="app-row-intent">
                          <span>{app.foreground ? "Running · In focus" : "Running"}</span>
                          <span aria-hidden="true"> · </span>
                          <span>{statusText}</span>
                        </span>
                      </div>
                    </button>

                    <div className="app-row-meta">
                      <SessionClock
                        startMs={app.sessionStartMs}
                        className="app-clock"
                        format={(elapsed) =>
                          elapsed !== null ? formatSessionClock(elapsed) : "—"
                        }
                      />
                      <RowSwitch
                        name={name}
                        checked={shown}
                        pending={pending}
                        onChange={(next) => {
                          if (rule) {
                            void runToggle(pendingKey, () => onToggleRule(rule, next));
                          } else if (settings.autoShowMode === "smart") {
                            void runToggle(pendingKey, () =>
                              onSetAutoShowOverride(app.key, next ? "allow" : "mute"),
                            );
                          } else if (next) {
                            void runToggle(pendingKey, () => onEnableUnconfigured(source));
                          }
                        }}
                      />
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => (rule ? onOpenRule(rule.id) : onCustomizeNew(source))}
                      >
                        Customize
                      </Button>
                      {!rule ? (
                        <IconButton
                          icon={isMuted ? "eye" : "eyeOff"}
                          label={
                            isMuted ? `Restore ${app.displayName}` : `Hide ${app.displayName}`
                          }
                          onClick={() => onSetObservedAppMuted(app.key, !isMuted)}
                        />
                      ) : null}
                    </div>
                  </li>
                );
              })}
            </ul>
            {noiseHiddenCount > 0 ? (
              <p className="apps-noise-note">
                System apps are hidden from this list. Search for an app by name to find it.
              </p>
            ) : null}
          </>
        )
      ) : null}

      {tab === "installed" ? (
        installed.length === 0 ? (
          <EmptyState
            icon="apps"
            title="No matching installed apps"
            body="Try a different search or filter, or use Rescan to refresh Start Menu shortcuts and Windows registrations."
          />
        ) : (
          <ul className="app-list">
            {installed.map((entry) => {
              const rule = rules.find((r) => r.key === entry.key) ?? null;
              const name = rule?.displayName ?? entry.displayName;
              const shown = Boolean(rule?.enabled);
              const isInspected = rule !== null && selectedRuleId === rule.id;
              const pendingKey = rule ? rule.id : entry.key;
              const pending = pendingKeys.has(pendingKey);
              const source = sourceFromInstalled(entry);
              const openRow = () => (rule ? onOpenRule(rule.id) : onCustomizeNew(source));

              return (
                <li
                  key={entry.key}
                  className={`app-row ${isInspected ? "is-selected" : ""}`.trim()}
                >
                  <button type="button" className="app-row-trigger" onClick={openRow}>
                    <AppIcon
                      profileId={rule?.id}
                      appKey={rule?.key ?? entry.key}
                      name={name}
                      category={rule?.category ?? entry.category}
                      size={32}
                    />
                    <div className="app-row-copy">
                      <div className="app-row-title-line">
                        <span className="app-row-name">{name}</span>
                        {!rule && entry.identity === "basenameOnly" ? (
                          <span className="status-line is-warn">
                            <span className="status-dot is-warn" aria-hidden="true" />
                            <span className="status-text">Review identity</span>
                          </span>
                        ) : null}
                      </div>
                      <span className="app-row-intent">
                        <span>
                          {entry.company || "Publisher unavailable"} · {entry.sourceLabel}
                        </span>
                        <span aria-hidden="true"> · </span>
                        <span>
                          {rule ? shownStatusLabel(rule.shownStatus, false) : "Not shown"}
                        </span>
                      </span>
                    </div>
                  </button>

                  <div className="app-row-meta">
                    <RowSwitch
                      name={name}
                      checked={shown}
                      pending={pending}
                      onChange={(next) => {
                        if (rule) {
                          void runToggle(pendingKey, () => onToggleRule(rule, next));
                        } else if (next) {
                          void runToggle(pendingKey, () => onEnableUnconfigured(source));
                        }
                      }}
                    />
                    <Button variant="ghost" size="sm" onClick={openRow}>
                      Customize
                    </Button>
                  </div>
                </li>
              );
            })}
          </ul>
        )
      ) : null}

      {tab === "configured" ? (
        configured.length === 0 ? (
          <EmptyState
            icon="apps"
            title={hasConfiguredRules ? "No configured apps match" : "No apps configured yet"}
            body={
              hasConfiguredRules
                ? "Try a different search or filter, or create a Custom rule to add another app."
                : "Create a Custom rule, or turn on Show on Discord for an app in Running or Installed."
            }
          />
        ) : (
          <ul className="app-list">
            {configured.map((rule, index) => {
              const isRunning =
                rule.running ||
                allRunningApps.some((r) => r.key === rule.key || r.profileId === rule.id);
              const isSelectedForPreview = trace.selectedRule?.id === rule.id;
              const isInspected = selectedRuleId === rule.id;
              const shown = rule.enabled;
              const pending = pendingKeys.has(rule.id);

              return (
                <li
                  key={rule.id}
                  className={`app-row ${isInspected ? "is-selected" : ""}`.trim()}
                >
                  <button
                    type="button"
                    className="app-row-trigger"
                    onClick={() => onOpenRule(rule.id)}
                  >
                    <AppIcon
                      profileId={rule.id}
                      appKey={rule.key}
                      name={rule.displayName}
                      category={rule.category}
                      size={32}
                    />
                    <div className="app-row-copy">
                      <div className="app-row-title-line">
                        <span className="app-row-name">{rule.displayName}</span>
                        {isSelectedForPreview ? (
                          <SelectedIndicator live={isLiveTransport} />
                        ) : null}
                      </div>
                      <span className="app-row-intent">
                        <span>{isRunning ? "Running" : "Not running"}</span>
                        <span aria-hidden="true"> · </span>
                        <span>{shownStatusLabel(rule.shownStatus, isRunning)}</span>
                      </span>
                    </div>
                  </button>

                  <div className="app-row-meta">
                    {showPriorityOrder ? (
                      <>
                        <IconButton
                          icon="chevronUp"
                          label={`Move ${rule.displayName} up`}
                          disabled={index === 0 || movingRuleId !== null}
                          onClick={() => onMovePriority(rule.id, "up")}
                        />
                        <IconButton
                          icon="chevronDown"
                          label={`Move ${rule.displayName} down`}
                          disabled={index === configured.length - 1 || movingRuleId !== null}
                          onClick={() => onMovePriority(rule.id, "down")}
                        />
                      </>
                    ) : null}
                    <RowSwitch
                      name={rule.displayName}
                      checked={shown}
                      pending={pending}
                      onChange={(next) => {
                        void runToggle(rule.id, () => onToggleRule(rule, next));
                      }}
                    />
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => onOpenRule(rule.id)}
                    >
                      Customize
                    </Button>
                  </div>
                </li>
              );
            })}
          </ul>
        )
      ) : null}
    </section>
  );
}
