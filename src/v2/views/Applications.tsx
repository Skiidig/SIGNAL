import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { AutoShowMode, AutoShowVisibility, Category, ConnectionInfo } from "../../lib/types";
import { AUTO_SHOW_MANUAL_HINT, AUTO_SHOW_SMART_HINT } from "../autoShow";
import type { UiCatalogEntry, UiRule, UiRunningApp, UiSettings, UiTrace } from "../types";
import { hasSessionStart } from "../sessionClock";
import { Icon } from "../Icons";
import { Button, EmptyState, Segmented } from "../Primitives";
import { commands } from "../../lib/bridge";
import { useFocusTrap } from "../useFocusTrap";
import { AppsList } from "./applications/AppsList";
import { areButtonsEqual } from "./applications/ButtonsEditor";
import { CustomRuleForm } from "./applications/CustomRuleForm";
import { DraftPreview, RuleInspector } from "./applications/RuleInspector";
import { isSystemNoiseApp } from "./applications/systemApps";
import { useMediaQuery } from "./applications/useMediaQuery";
import {
  emptySanitizedDraft,
  matchesCategoryFilter,
  type AppsTab,
  type CategoryFilter,
  type EligibilityFilter,
  type NewRuleSource,
  type PendingNavigation,
  type SanitizedDraft,
} from "./applications/types";
import "../../styles/applications-wave3.css";

function areRulesEqual(a: UiRule | null, b: UiRule | null): boolean {
  if (!a || !b) return true;
  return (
    a.displayName === b.displayName &&
    a.details === b.details &&
    a.state === b.state &&
    a.showSessionTimer === b.showSessionTimer &&
    a.priority === b.priority &&
    a.bridgeEnabled === b.bridgeEnabled &&
    a.discordAppId === b.discordAppId &&
    (a.iconUrl ?? "") === (b.iconUrl ?? "") &&
    areButtonsEqual(a.buttons ?? [], b.buttons ?? []) &&
    a.artwork.largeImage === b.artwork.largeImage &&
    a.artwork.largeText === b.artwork.largeText &&
    a.artwork.smallImage === b.artwork.smallImage &&
    a.artwork.smallText === b.artwork.smallText
  );
}

export function ApplicationsView({
  connection,
  settings,
  rules,
  runningApps,
  catalog,
  catalogScanning,
  catalogPartial,
  catalogError,
  trace,
  initialRuleId,
  onClearInitialRule,
  onToggleEnabled,
  onSaveRule,
  onSaveNewRule,
  onResetRule,
  onAddAppRule,
  onCreateCustomRule,
  onDeleteRule,
  onPin,
  onSetObservedAppMuted,
  onMoveProfilePriority,
  onRescanCatalog,
  onUpdateSettings,
  onSetAutoShowOverride,
}: {
  connection?: ConnectionInfo;
  settings: UiSettings;
  rules: UiRule[];
  runningApps: UiRunningApp[];
  catalog: UiCatalogEntry[];
  catalogScanning: boolean;
  catalogPartial: boolean;
  catalogError?: string | null;
  trace: UiTrace;
  initialRuleId: string | null;
  onClearInitialRule: () => void;
  onToggleEnabled: (ruleId: string, enabled: boolean) => Promise<boolean>;
  onSaveRule: (rule: UiRule) => Promise<boolean> | void;
  onSaveNewRule: (rule: UiRule) => Promise<boolean>;
  onResetRule: (ruleId: string) => void;
  onAddAppRule: (source: {
    key: string;
    displayName: string;
    exeName: string;
    company: string;
    category: Category;
    packageFamily: string | null;
    identity: UiRule["identity"];
  }) => UiRule;
  onCreateCustomRule: (draft: {
    displayName: string;
    exeName: string;
    pathContains: string;
    excludePath: string;
    category: Category;
    priority: number;
    iconUrl?: string;
    buttons?: UiRule["buttons"];
  }) => Promise<UiRule | null>;
  onDeleteRule: (ruleId: string) => void;
  onPin: (profileId: string | null) => void;
  onSetObservedAppMuted: (key: string, muted: boolean) => void;
  onMoveProfilePriority: (profileId: string, direction: "up" | "down") => Promise<boolean> | void;
  onRescanCatalog: () => void;
  onUpdateSettings: (mutate: (draft: UiSettings) => void, toast?: string) => void;
  onSetAutoShowOverride: (key: string, visibility: AutoShowVisibility) => Promise<boolean>;
}) {
  const isLiveTransport = connection?.mode === "live" || settings.discordMode === "live";
  const isUltrawide = useMediaQuery("(min-width: 1680px)");
  const [tab, setTab] = useState<AppsTab>(initialRuleId ? "configured" : "running");
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<CategoryFilter>("all");
  const [eligibility, setEligibility] = useState<EligibilityFilter>("all");
  const [selectedRuleId, setSelectedRuleId] = useState<string | null>(
    initialRuleId ?? trace.selectedRule?.id ?? rules[0]?.id ?? null,
  );
  const [showHiddenApps, setShowHiddenApps] = useState(false);
  const [movingRuleId, setMovingRuleId] = useState<string | null>(null);
  const [creatingCustom, setCreatingCustom] = useState(false);
  const [pendingRule, setPendingRule] = useState<UiRule | null>(null);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [pendingNav, setPendingNav] = useState<PendingNavigation | null>(null);
  const [saving, setSaving] = useState(false);

  const drawerCloseRef = useRef<HTMLButtonElement | null>(null);
  const drawerRef = useRef<HTMLDivElement | null>(null);

  const selectedRule = useMemo(() => {
    const existing = rules.find((r) => r.id === selectedRuleId) ?? null;
    if (existing) return existing;
    if (pendingRule && (pendingRule.id === selectedRuleId || pendingRule.key === selectedRuleId)) {
      return pendingRule;
    }
    return null;
  }, [rules, selectedRuleId, pendingRule]);
  const isNewRule = Boolean(pendingRule && selectedRule?.id === pendingRule.id);

  const [draft, setDraft] = useState<UiRule | null>(() =>
    selectedRule ? structuredClone(selectedRule) : null,
  );
  const [sanitized, setSanitized] = useState<SanitizedDraft>(() => ({
    ...emptySanitizedDraft,
    status: draft ? "pending" : "ready",
  }));

  useEffect(() => {
    if (!draft) {
      setSanitized({ ...emptySanitizedDraft, status: "ready" });
      return;
    }
    let cancelled = false;
    setSanitized((previous) => ({ ...previous, status: "pending" }));
    const timer = window.setTimeout(() => {
      void commands
        .sanitizeActivityPreview({
          displayName: draft.displayName || null,
          activityLabel: draft.activityLabel || null,
          details: draft.details || null,
          state: draft.state || null,
          largeText: draft.artwork.largeText || null,
          smallText: draft.artwork.smallText || null,
        })
        .then((result) => {
          if (!cancelled) {
            setSanitized({
              displayName: result.displayName ?? "",
              details: result.details ?? "",
              state: result.state ?? "",
              largeText: result.largeText ?? "",
              smallText: result.smallText ?? "",
              status: "ready",
            });
          }
        })
        .catch(() => {
          if (!cancelled) {
            setSanitized({ ...emptySanitizedDraft, status: "error" });
          }
        });
    }, 140);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [
    draft?.displayName,
    draft?.activityLabel,
    draft?.details,
    draft?.state,
    draft?.artwork.largeText,
    draft?.artwork.smallText,
  ]);

  const isDirty = useMemo(
    () => !creatingCustom && !areRulesEqual(draft, selectedRule),
    [creatingCustom, draft, selectedRule],
  );

  useFocusTrap(drawerRef, drawerOpen, () => {
    if (pendingNav) {
      setPendingNav(null);
      return;
    }
    if (creatingCustom) {
      setCreatingCustom(false);
      setDrawerOpen(false);
      return;
    }
    if (isDirty) {
      setPendingNav({ kind: "closeDrawer" });
    } else {
      setDrawerOpen(false);
    }
  });

  const draftStartMs = useMemo(() => {
    if (!draft) return null;
    const run = runningApps.find((r) => r.key === draft.key || r.profileId === draft.id);
    if (run && hasSessionStart(run.sessionStartMs)) return run.sessionStartMs;
    if (trace.selectedRule?.id === draft.id && hasSessionStart(trace.selectedSessionStartMs)) {
      return trace.selectedSessionStartMs;
    }
    return draft.sessionStartMs;
  }, [draft, runningApps, trace.selectedRule?.id, trace.selectedSessionStartMs]);

  const previewRule = useMemo<UiRule | null>(() => {
    if (!draft) return null;
    if (sanitized.status === "error") {
      return {
        ...draft,
        displayName: "Preview unavailable",
        details: "Draft text could not be shown safely.",
        state: "",
        artwork: { ...draft.artwork, largeText: null, smallText: null },
      };
    }
    if (sanitized.status === "pending") {
      return {
        ...draft,
        displayName: "Sanitizing preview…",
        details: "Draft text is checked locally before display.",
        state: "",
        artwork: { ...draft.artwork, largeText: null, smallText: null },
      };
    }
    return {
      ...draft,
      displayName: sanitized.displayName || "Application",
      details: sanitized.details || "In use",
      state: sanitized.state,
      artwork: {
        ...draft.artwork,
        largeText: sanitized.largeText || null,
        smallText: sanitized.smallText || null,
      },
    };
  }, [draft, sanitized]);

  useEffect(() => {
    if (initialRuleId) {
      setSelectedRuleId(initialRuleId);
      setCreatingCustom(false);
      setPendingNav(null);
      setTab("configured");
      if (window.innerWidth < 1080) {
        setDrawerOpen(true);
      }
      onClearInitialRule();
    }
  }, [initialRuleId, onClearInitialRule]);

  useEffect(() => {
    const next =
      rules.find((rule) => rule.id === selectedRuleId) ??
      (pendingRule && pendingRule.id === selectedRuleId ? pendingRule : null);
    setDraft(next ? structuredClone(next) : null);
    setPendingNav(null);
    // Reset only when the selected identity changes. A background state refresh
    // must not overwrite an in-progress draft.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedRuleId, pendingRule]);

  // A freshly-created custom rule is already persisted; drop the synthetic
  // "pending" wrapper once the real rule appears so it is not treated as new.
  useEffect(() => {
    if (pendingRule && rules.some((rule) => rule.id === pendingRule.id)) {
      setPendingRule(null);
    }
  }, [pendingRule, rules]);

  useEffect(() => {
    if (!drawerOpen) return;
    if (drawerCloseRef.current) {
      drawerCloseRef.current.focus();
      return;
    }
    const first = drawerRef.current?.querySelector<HTMLElement>(
      'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    );
    first?.focus();
  }, [drawerOpen, creatingCustom]);

  const executeNav = (nav: PendingNavigation) => {
    setPendingNav(null);
    if (nav.kind === "closeDrawer") {
      setDrawerOpen(false);
    } else if (nav.kind === "custom") {
      setCreatingCustom(true);
      if (window.innerWidth < 1080) setDrawerOpen(true);
    } else {
      setCreatingCustom(false);
      setSelectedRuleId(nav.ruleId);
      if (window.innerWidth < 1080) setDrawerOpen(true);
    }
  };

  const requestNav = (nav: PendingNavigation) => {
    if (isDirty) {
      setPendingNav(nav);
    } else {
      executeNav(nav);
    }
  };

  const requestCloseInspector = () => {
    if (creatingCustom) {
      setCreatingCustom(false);
      setDrawerOpen(false);
      return;
    }
    requestNav({ kind: "closeDrawer" });
  };

  const handleSave = async (): Promise<boolean> => {
    if (!draft) return false;
    if (isNewRule) {
      setSaving(true);
      const ok = await onSaveNewRule(draft);
      setSaving(false);
      if (ok) {
        setPendingRule(null);
        setSelectedRuleId(null);
        setDrawerOpen(false);
        setTab("configured");
      }
      return ok;
    }
    setSaving(true);
    const result = await onSaveRule(draft);
    setSaving(false);
    return result !== false;
  };

  const updateDraft = (updater: (current: UiRule) => UiRule) => {
    setDraft((current) => (current ? updater(current) : current));
  };

  const needle = query.trim().toLowerCase();

  const filteredRunningBase = useMemo(
    () =>
      runningApps.filter((app) => {
        const rule = rules.find((r) => r.key === app.key || r.id === app.profileId);
        const name = rule?.displayName ?? app.displayName;
        if (!matchesCategoryFilter(category, rule?.category ?? app.category)) return false;
        const effectiveShown = rule ? rule.enabled : app.enabled;
        if (eligibility === "enabled" && !effectiveShown) return false;
        if (eligibility === "disabled" && effectiveShown) return false;
        if (eligibility === "detected" && rule) return false;
        if (!needle) return true;
        return (
          name.toLowerCase().includes(needle) ||
          app.exeName.toLowerCase().includes(needle) ||
          (app.company ?? "").toLowerCase().includes(needle)
        );
      }),
    [category, eligibility, needle, rules, runningApps],
  );

  // System noise (Task Manager, Discord, Windows shell helpers) stays out of
  // the default Running list but reappears as soon as the user searches.
  const defaultRunningBase = useMemo(() => {
    if (needle) return filteredRunningBase;
    return filteredRunningBase.filter((app) => {
      const rule = rules.find((r) => r.key === app.key || r.id === app.profileId);
      return Boolean(rule) || !isSystemNoiseApp(app);
    });
  }, [filteredRunningBase, needle, rules]);

  const noiseHiddenCount = useMemo(() => {
    if (needle) return 0;
    return filteredRunningBase.reduce((count, app) => {
      const rule = rules.find((r) => r.key === app.key || r.id === app.profileId);
      return !rule && isSystemNoiseApp(app) ? count + 1 : count;
    }, 0);
  }, [filteredRunningBase, needle, rules]);

  const runningTabCount = useMemo(
    () =>
      runningApps.filter((app) => {
        const rule = rules.find((r) => r.key === app.key || r.id === app.profileId);
        return Boolean(rule) || !isSystemNoiseApp(app);
      }).length,
    [rules, runningApps],
  );

  const mutedAppKeys = useMemo(() => new Set(settings.mutedApps ?? []), [settings.mutedApps]);
  const hiddenRunningApps = useMemo(
    () =>
      defaultRunningBase.filter((app) => {
        const rule = rules.find((r) => r.key === app.key || r.id === app.profileId);
        return !rule && mutedAppKeys.has(app.key);
      }),
    [defaultRunningBase, mutedAppKeys, rules],
  );
  const filteredRunning = useMemo(() => {
    if (showHiddenApps) return defaultRunningBase;
    const hiddenKeys = new Set(hiddenRunningApps.map((app) => app.key));
    return defaultRunningBase.filter((app) => !hiddenKeys.has(app.key));
  }, [defaultRunningBase, hiddenRunningApps, showHiddenApps]);

  const filteredInstalled = useMemo(
    () =>
      catalog.filter((entry) => {
        const rule = rules.find((r) => r.key === entry.key);
        if (!matchesCategoryFilter(category, entry.category)) return false;
        if (eligibility === "enabled" && !rule?.enabled) return false;
        if (eligibility === "disabled" && (!rule || rule.enabled)) return false;
        if (eligibility === "detected" && rule) return false;
        if (!needle) return true;
        return (
          entry.displayName.toLowerCase().includes(needle) ||
          entry.exeName.toLowerCase().includes(needle) ||
          entry.company.toLowerCase().includes(needle)
        );
      }),
    [catalog, category, eligibility, needle, rules],
  );

  const filteredConfigured = useMemo(
    () =>
      rules.filter((rule) => {
        if (!matchesCategoryFilter(category, rule.category)) return false;
        if (eligibility === "enabled" && !rule.enabled) return false;
        if (eligibility === "disabled" && rule.enabled) return false;
        if (eligibility === "detected") return false;
        if (!needle) return true;
        return (
          rule.displayName.toLowerCase().includes(needle) ||
          rule.exeNames.some((e) => e.toLowerCase().includes(needle))
        );
      }),
    [category, eligibility, needle, rules],
  );

  const sortedConfigured = useMemo(
    () =>
      [...filteredConfigured].sort(
        (a, b) =>
          b.priority - a.priority ||
          a.displayName.toLowerCase().localeCompare(b.displayName.toLowerCase()) ||
          a.id.localeCompare(b.id),
      ),
    [filteredConfigured],
  );

  const filtersActive = needle.length > 0 || category !== "all" || eligibility !== "all";

  const handleMovePriority = async (profileId: string, direction: "up" | "down") => {
    if (movingRuleId) return;
    setMovingRuleId(profileId);
    try {
      await onMoveProfilePriority(profileId, direction);
    } finally {
      setMovingRuleId(null);
    }
  };

  const handleConfigureNew = (source: NewRuleSource) => {
    // Never create a universal duplicate for an app a built-in already owns
    // (matched by executable name); open the built-in profile instead.
    const builtin = rules.find(
      (rule) =>
        rule.source === "builtin" &&
        rule.exeNames.some((name) => name.toLowerCase() === source.exeName.toLowerCase()),
    );
    if (builtin) {
      requestNav({ kind: "rule", ruleId: builtin.id });
      return;
    }
    const rule = onAddAppRule({ ...source });
    setPendingRule(rule);
    setSelectedRuleId(rule.id);
    requestNav({ kind: "rule", ruleId: rule.id });
  };

  const handleToggleRule = (rule: UiRule, enabled: boolean): Promise<boolean> =>
    onToggleEnabled(rule.id, enabled);

  const handleEnableUnconfigured = (source: NewRuleSource): Promise<boolean> => {
    const builtin = rules.find(
      (rule) =>
        rule.source === "builtin" &&
        rule.exeNames.some((name) => name.toLowerCase() === source.exeName.toLowerCase()),
    );
    if (builtin) {
      return onToggleEnabled(builtin.id, true);
    }
    const rule = onAddAppRule({ ...source });
    return onSaveNewRule({ ...rule, enabled: true });
  };

  const handleDeleteRule = (ruleId: string) => {
    onDeleteRule(ruleId);
    setDrawerOpen(false);
  };

  const handleCustomCreated = (created: UiRule) => {
    setCreatingCustom(false);
    setPendingRule(created);
    setSelectedRuleId(created.id);
    setTab("configured");
  };

  const inspectorBody = creatingCustom ? (
    <CustomRuleForm
      drawerOpen={drawerOpen}
      drawerCloseRef={drawerCloseRef}
      onCreateRule={onCreateCustomRule}
      onCreated={handleCustomCreated}
      onCancel={requestCloseInspector}
    />
  ) : draft && selectedRule ? (
    <RuleInspector
      key={selectedRuleId ?? selectedRule.id}
      draft={draft}
      selectedRule={selectedRule}
      isNewRule={isNewRule}
      isDirty={isDirty}
      saving={saving}
      isLiveTransport={isLiveTransport}
      isSelectedForPreview={trace.selectedRule?.id === draft.id}
      isUltrawide={isUltrawide}
      drawerOpen={drawerOpen}
      drawerCloseRef={drawerCloseRef}
      pendingNav={pendingNav}
      previewRule={previewRule}
      sanitizedStatus={sanitized.status}
      previewStartMs={draftStartMs}
      connection={connection}
      settings={settings}
      runningApps={runningApps}
      updateDraft={updateDraft}
      onCloseRequest={requestCloseInspector}
      onSave={handleSave}
      onDiscardDraft={() => {
        if (selectedRule) setDraft(structuredClone(selectedRule));
      }}
      onDirtySave={async () => {
        if (!pendingNav) return;
        const nav = pendingNav;
        const ok = await handleSave();
        if (ok) executeNav(nav);
      }}
      onDirtyDiscard={() => {
        if (!pendingNav) return;
        const nav = pendingNav;
        if (selectedRule) setDraft(structuredClone(selectedRule));
        executeNav(nav);
      }}
      onDirtyStay={() => setPendingNav(null)}
      onToggleEnabled={onToggleEnabled}
      onResetRule={onResetRule}
      onDeleteRule={handleDeleteRule}
      onPin={onPin}
    />
  ) : (
    <EmptyState
      icon="apps"
      title="Select an app"
      body="Choose an app from the list to see how it looks on Discord and customize what it shows."
    />
  );

  return (
    <div className="apps-layout">
      <div className="toolbar">
        <div className="toolbar-group">
          <Segmented<AppsTab>
            label="Application list view"
            value={tab}
            options={[
              { value: "running", label: "Running", count: runningTabCount },
              { value: "installed", label: "Installed", count: catalog.length },
              { value: "configured", label: "Configured", count: rules.length },
            ]}
            onChange={(next) => setTab(next)}
          />

          <div className="search-wrap">
            <Icon name="search" size={14} className="search-wrap-icon" />
            <input
              type="search"
              className="input"
              aria-label="Search applications"
              placeholder="Search applications"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>

          <div className="toolbar-filters">
            <select
              className="select apps-filter-select"
              aria-label="Filter by category"
              value={category}
              onChange={(e) => setCategory(e.target.value as CategoryFilter)}
            >
              <option value="all">All categories</option>
              <option value="agent">Agents</option>
              <option value="development">Development</option>
              <option value="creative">Creative</option>
              <option value="browser">Browsers</option>
              <option value="other">Other</option>
            </select>

            <select
              className="select apps-filter-select apps-filter-select-wide"
              aria-label="Filter by Discord status"
              value={eligibility}
              onChange={(e) => setEligibility(e.target.value as EligibilityFilter)}
            >
              <option value="all">All apps</option>
              <option value="enabled">Shown on Discord</option>
              <option value="disabled">Not shown</option>
              <option value="detected">Not configured</option>
            </select>
          </div>
        </div>

        <div className="apps-toolbar-actions">
          {tab === "installed" ? (
            <Button
              variant="secondary"
              size="sm"
              icon="refresh"
              disabled={catalogScanning}
              onClick={onRescanCatalog}
            >
              {catalogScanning ? "Scanning…" : "Rescan"}
            </Button>
          ) : null}
          <Button
            variant="secondary"
            size="sm"
            icon="plus"
            onClick={() => requestNav({ kind: "custom" })}
          >
            Custom rule
          </Button>
        </div>
      </div>

      <div className="apps-autoshow-bar">
        <span className="field-label">Show apps</span>
        <Segmented<AutoShowMode>
          label="Show apps"
          value={settings.autoShowMode}
          options={[
            { value: "manual", label: "Manual" },
            { value: "smart", label: "Smart Auto" },
          ]}
          onChange={(mode) =>
            onUpdateSettings((draft) => {
              draft.autoShowMode = mode;
            })
          }
        />
        <span className="field-hint" role="status">
          {settings.autoShowMode === "smart" ? AUTO_SHOW_SMART_HINT : AUTO_SHOW_MANUAL_HINT}
        </span>
      </div>

      {tab === "installed" && catalogPartial ? (
        <div className="inline-alert" role="status">
          <span>
            Some installed apps could not be read from Start Menu shortcuts or Windows
            registrations.
          </span>
        </div>
      ) : null}

      {tab === "installed" && catalogError ? (
        <div className="inline-alert is-danger" role="alert">
          <span>{catalogError}</span>
        </div>
      ) : null}

      <div className="apps-split">
        <AppsList
          tab={tab}
          rules={rules}
          running={filteredRunning}
          allRunningApps={runningApps}
          hiddenRunningCount={hiddenRunningApps.length}
          showHiddenApps={showHiddenApps}
          onToggleShowHidden={() => setShowHiddenApps((current) => !current)}
          noiseHiddenCount={noiseHiddenCount}
          installed={filteredInstalled}
          configured={sortedConfigured}
          hasConfiguredRules={rules.length > 0}
          selectedRuleId={selectedRuleId}
          trace={trace}
          isLiveTransport={isLiveTransport}
          settings={settings}
          mutedAppKeys={mutedAppKeys}
          filtersActive={filtersActive}
          movingRuleId={movingRuleId}
          onOpenRule={(ruleId) => requestNav({ kind: "rule", ruleId })}
          onCustomizeNew={handleConfigureNew}
          onToggleRule={handleToggleRule}
          onEnableUnconfigured={handleEnableUnconfigured}
          onSetObservedAppMuted={onSetObservedAppMuted}
          onSetAutoShowOverride={onSetAutoShowOverride}
          onMovePriority={(ruleId, direction) => void handleMovePriority(ruleId, direction)}
        />

        {!drawerOpen ? <DesktopInspectorSlot>{inspectorBody}</DesktopInspectorSlot> : null}

        <aside className="apps-ultrawide-preview" aria-label="Discord appearance preview rail">
          {isUltrawide ? (
            creatingCustom ? (
              <div className="apps-preview-placeholder">
                <div className="discord-section-head">
                  <h3 className="discord-section-title">Discord appearance</h3>
                  <span className="status-line">
                    <span className="status-dot is-idle" aria-hidden="true" />
                    <span className="status-text">Draft preview</span>
                  </span>
                </div>
                <EmptyState
                  icon="apps"
                  title="Preview after you add it"
                  body="Finish the new custom rule to see how it will appear on Discord."
                />
              </div>
            ) : (
              <DraftPreview
                previewRule={previewRule}
                sanitizedStatus={sanitized.status}
                previewStartMs={draftStartMs}
                connection={connection}
                settings={settings}
                isDraft={isDirty || isNewRule}
              />
            )
          ) : null}
        </aside>
      </div>

      {drawerOpen ? (
        <div
          className="drawer-backdrop"
          onClick={(e) => {
            if (e.target === e.currentTarget) {
              requestCloseInspector();
            }
          }}
        >
          <div
            ref={drawerRef}
            className="drawer-panel"
            role="dialog"
            aria-modal="true"
            aria-label="Application inspector"
          >
            {inspectorBody}
          </div>
        </div>
      ) : null}
    </div>
  );
}

function DesktopInspectorSlot({ children }: { children: ReactNode }) {
  return <aside className="desktop-inspector-pane">{children}</aside>;
}
