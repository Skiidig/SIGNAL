import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { AutoShowMode, AutoShowVisibility, Category, ConnectionInfo, PresenceButton } from "../../lib/types";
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
  classifyAppStatus,
  emptySanitizedDraft,
  findBuiltinRuleForExe,
  findRuleForInstalled,
  findRuleForRunning,
  matchesCategoryFilter,
  matchesStatusFilter,
  resolveDeepLinkRuleId,
  type AppsTab,
  type CategoryFilter,
  type NewRuleSource,
  type PendingNavigation,
  type SanitizedDraft,
  type StatusFilter,
} from "./applications/types";
import {
  installedAppStatus,
  installedCategory,
  ruleStatus,
  runningAppStatus,
} from "./applications/status";
import "../../styles/applications-wave3.css";

const CATEGORY_OPTIONS: Array<{ value: CategoryFilter; label: string }> = [
  { value: "all", label: "All" },
  { value: "agent", label: "Agents" },
  { value: "development", label: "Development" },
  { value: "creative", label: "Creative" },
  { value: "browser", label: "Browsers" },
  { value: "other", label: "Other" },
];

function ruleForRunning(rules: UiRule[], app: UiRunningApp): UiRule | null {
  return findRuleForRunning(rules, app);
}

function isRuleRunning(rules: UiRule[], runningApps: UiRunningApp[], ruleId: string): boolean {
  const rule = rules.find((candidate) => candidate.id === ruleId);
  if (rule?.running) return true;
  return runningApps.some((app) => findRuleForRunning(rules, app)?.id === ruleId);
}

export function ruleForInstalled(rules: UiRule[], entry: UiCatalogEntry): UiRule | null {
  return findRuleForInstalled(rules, entry);
}

export function areRulesEqual(a: UiRule | null, b: UiRule | null): boolean {
  if (!a || !b) return true;
  return (
    a.enabled === b.enabled &&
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

/** Mirrors the save-time cleaning in `useUiModel.saveRule` so a saved draft
 * resyncs cleanly instead of staying phantom-dirty on trimmed fields. */
function normalizeSavedDraft(rule: UiRule): UiRule {
  const assetKey = (value: string | null): string | null =>
    typeof value === "string" && value.trim().toLowerCase().startsWith("https://")
      ? null
      : value;
  return {
    ...rule,
    details: rule.details.trim(),
    state: rule.state.trim(),
    iconUrl: rule.iconUrl?.trim() || null,
    artwork: {
      ...rule.artwork,
      largeImage: assetKey(rule.artwork.largeImage),
      smallImage: assetKey(rule.artwork.smallImage),
    },
    buttons: (rule.buttons ?? [])
      .map((button) => ({ label: button.label.trim(), url: button.url.trim() }))
      .filter((button) => button.label.length > 0 || button.url.length > 0),
  };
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
  initialTab = null,
  initialPendingRule = null,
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
  onDirtyChange,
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
  /** Deep-link tab intent (e.g. Overview "Customize" opens on Running). */
  initialTab?: AppsTab | null;
  /** Synthetic unsaved draft for an unconfigured running app deep link. */
  initialPendingRule?: UiRule | null;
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
  /** Reports unsaved inspector edits so shell navigation can guard them. */
  onDirtyChange?: (dirty: boolean) => void;
}) {
  const isLiveTransport = connection?.mode === "live" || settings.discordMode === "live";
  const isUltrawide = useMediaQuery("(min-width: 1680px)");
  const narrowByMediaQuery = useMediaQuery("(max-width: 1079px)");
  // matchMedia is authoritative where available (the desktop WebView). Some
  // DOMs stub it to always-false (the jsdom test setup); detect that by
  // disagreement with the viewport width at mount and fall back to a
  // resize-tracked width read there, so tests keep the old width behavior.
  const [mediaQueryUnreliable] = useState<boolean>(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return true;
    try {
      return window.matchMedia("(max-width: 1079px)").matches !== (window.innerWidth < 1080);
    } catch {
      return true;
    }
  });
  const [narrowByFallbackWidth, setNarrowByFallbackWidth] = useState<boolean>(() =>
    typeof window !== "undefined" ? window.innerWidth < 1080 : false,
  );
  useEffect(() => {
    if (!mediaQueryUnreliable || typeof window === "undefined") return;
    const update = () => setNarrowByFallbackWidth(window.innerWidth < 1080);
    update();
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, [mediaQueryUnreliable]);
  const isNarrowLayout = mediaQueryUnreliable ? narrowByFallbackWidth : narrowByMediaQuery;
  const initialResolvedId = resolveDeepLinkRuleId(
    rules,
    runningApps,
    initialRuleId,
    initialPendingRule,
  );
  const [tab, setTab] = useState<AppsTab>(
    initialTab ??
      (initialResolvedId && isRuleRunning(rules, runningApps, initialResolvedId)
        ? "running"
        : initialRuleId
          ? "configured"
          : "running"),
  );
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<CategoryFilter>("all");
  const [status, setStatus] = useState<StatusFilter>("all");
  const [selectedRuleId, setSelectedRuleId] = useState<string | null>(
    initialResolvedId ?? initialRuleId ?? trace.selectedRule?.id ?? rules[0]?.id ?? null,
  );
  const [showHiddenApps, setShowHiddenApps] = useState(false);
  const [movingRuleId, setMovingRuleId] = useState<string | null>(null);
  const [creatingCustom, setCreatingCustom] = useState(false);
  const [pendingRule, setPendingRule] = useState<UiRule | null>(initialPendingRule);
  const [drawerOpen, setDrawerOpen] = useState(false);
  // The drawer is a narrow-layout surface only: at >=1080px the inspector lives
  // in the desktop pane, so a still-open drawer must never render (stranded
  // overlay) or suppress the desktop inspector on widen.
  const drawerVisible = drawerOpen && isNarrowLayout;
  const [pendingNav, setPendingNav] = useState<PendingNavigation | null>(null);
  const [saving, setSaving] = useState(false);

  const drawerCloseRef = useRef<HTMLButtonElement | null>(null);
  const drawerRef = useRef<HTMLDivElement | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);

  // Resizing across the 1080px breakpoint closes the drawer outright (not
  // just hides it), so narrowing again later does not resurrect a stale modal
  // and the desktop inspector is never stranded behind it.
  useEffect(() => {
    if (!isNarrowLayout) {
      setDrawerOpen(false);
    }
  }, [isNarrowLayout]);

  // "/" or Ctrl/Cmd+F jumps straight to the app search field unless the user
  // is already typing somewhere else.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const editable =
        target !== null &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);
      const isFind = (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f";
      const isSlash =
        event.key === "/" && !editable && !event.ctrlKey && !event.metaKey && !event.altKey;
      if (!isFind && !isSlash) return;
      event.preventDefault();
      searchRef.current?.focus();
      searchRef.current?.select();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    if (settings.autoShowMode !== "smart" && status === "smartHidden") {
      setStatus("all");
    }
  }, [settings.autoShowMode, status]);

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
  // Sanitized preview buttons live beside SanitizedDraft: raw draft buttons
  // are withheld from the preview until the sanitizer returns them.
  const [sanitizedButtons, setSanitizedButtons] = useState<PresenceButton[]>([]);

  useEffect(() => {
    if (!draft) {
      setSanitized({ ...emptySanitizedDraft, status: "ready" });
      setSanitizedButtons([]);
      return;
    }
    let cancelled = false;
    setSanitized((previous) => ({ ...previous, status: "pending" }));
    setSanitizedButtons([]);
    const timer = window.setTimeout(() => {
      void commands
        .sanitizeActivityPreview({
          displayName: draft.displayName || null,
          activityLabel: draft.activityLabel || null,
          details: draft.details || null,
          state: draft.state || null,
          largeText: draft.artwork.largeText || null,
          smallText: draft.artwork.smallText || null,
          buttons: (draft.buttons ?? []).map((button) => ({
            label: button.label,
            url: button.url,
          })),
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
            setSanitizedButtons(
              (result.buttons ?? []).map((button) => ({ label: button.label, url: button.url })),
            );
          }
        })
        .catch(() => {
          if (!cancelled) {
            setSanitized({ ...emptySanitizedDraft, status: "error" });
            setSanitizedButtons([]);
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
    draft?.buttons,
  ]);

  const isDirty = useMemo(
    () => !creatingCustom && !areRulesEqual(draft, selectedRule),
    [creatingCustom, draft, selectedRule],
  );

  const dirtyChangeRef = useRef(onDirtyChange);
  dirtyChangeRef.current = onDirtyChange;
  useEffect(() => {
    dirtyChangeRef.current?.(isDirty);
  }, [isDirty]);
  useEffect(
    () => () => {
      dirtyChangeRef.current?.(false);
    },
    [],
  );

  // Resync the draft when the saved rule changes underneath a clean draft
  // (priority moves, resets, external toggles, post-save canonical values).
  // Comparing against the previous saved rule distinguishes a clean draft
  // (equal to the previous rule) from real unsaved edits (not overwritten).
  const draftRef = useRef<UiRule | null>(draft);
  const previousSelectedRef = useRef<UiRule | null>(selectedRule);
  const forceDraftResyncRef = useRef(false);
  useEffect(() => {
    draftRef.current = draft;
  }, [draft]);
  useEffect(() => {
    const previous = previousSelectedRef.current;
    const currentDraft = draftRef.current;
    if (selectedRule && currentDraft && currentDraft.id === selectedRule.id) {
      const wasClean =
        previous !== null &&
        previous.id === selectedRule.id &&
        areRulesEqual(currentDraft, previous);
      const cleanNow = areRulesEqual(currentDraft, selectedRule);
      if ((wasClean || forceDraftResyncRef.current) && !cleanNow) {
        setDraft(structuredClone(selectedRule));
      }
      if (forceDraftResyncRef.current) forceDraftResyncRef.current = false;
    }
    previousSelectedRef.current = selectedRule;
    // draft is tracked via draftRef; selectedRule is the sync trigger.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedRule]);
  useEffect(() => {
    if (forceDraftResyncRef.current && !isDirty) {
      forceDraftResyncRef.current = false;
    }
  }, [isDirty]);

  useFocusTrap(drawerRef, drawerVisible, () => {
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
        buttons: [],
        artwork: { ...draft.artwork, largeText: null, smallText: null },
      };
    }
    if (sanitized.status === "pending") {
      return {
        ...draft,
        displayName: "Sanitizing preview…",
        details: "Draft text is checked locally before display.",
        state: "",
        buttons: [],
        artwork: { ...draft.artwork, largeText: null, smallText: null },
      };
    }
    return {
      ...draft,
      displayName: sanitized.displayName || "Application",
      details: sanitized.details || "In use",
      state: sanitized.state,
      buttons: sanitizedButtons.map((button) => ({ label: button.label, url: button.url })),
      artwork: {
        ...draft.artwork,
        largeText: sanitized.largeText || null,
        smallText: sanitized.smallText || null,
      },
    };
  }, [draft, sanitized, sanitizedButtons]);

  useEffect(() => {
    if (initialRuleId || initialPendingRule || initialTab) {
      const resolved =
        resolveDeepLinkRuleId(rules, runningApps, initialRuleId, initialPendingRule) ??
        initialRuleId;
      if (initialPendingRule) {
        setPendingRule(initialPendingRule);
      }
      if (resolved) {
        setSelectedRuleId(resolved);
      }
      setCreatingCustom(false);
      setPendingNav(null);
      setTab(
        initialTab ??
          (resolved && isRuleRunning(rules, runningApps, resolved)
            ? "running"
            : initialRuleId
              ? "configured"
              : "running"),
      );
      if (isNarrowLayout) {
        setDrawerOpen(true);
      }
      onClearInitialRule();
    }
    // rules/runningApps are read at navigation time; re-running on every
    // background state refresh would clobber the user's current selection.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialRuleId, initialTab, initialPendingRule, onClearInitialRule]);

  useEffect(() => {
    const next =
      rules.find((rule) => rule.id === selectedRuleId) ??
      (pendingRule && pendingRule.id === selectedRuleId ? pendingRule : null);
    setDraft(next ? structuredClone(next) : null);
    setPendingNav(null);
    forceDraftResyncRef.current = false;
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
    if (!drawerVisible) return;
    if (drawerCloseRef.current) {
      drawerCloseRef.current.focus();
      return;
    }
    const first = drawerRef.current?.querySelector<HTMLElement>(
      'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    );
    first?.focus();
  }, [drawerVisible, creatingCustom]);

  const executeNav = (nav: PendingNavigation) => {
    setPendingNav(null);
    if (nav.kind === "closeDrawer") {
      setDrawerOpen(false);
    } else if (nav.kind === "custom") {
      setCreatingCustom(true);
      if (isNarrowLayout) setDrawerOpen(true);
    } else if (nav.kind === "newRule") {
      setCreatingCustom(false);
      setPendingRule(nav.rule);
      setSelectedRuleId(nav.rule.id);
      if (isNarrowLayout) setDrawerOpen(true);
    } else {
      setCreatingCustom(false);
      setSelectedRuleId(nav.ruleId);
      if (isNarrowLayout) setDrawerOpen(true);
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
        if (status === "unconfigured") setStatus("all");
      }
      return ok;
    }
    setSaving(true);
    const result = await onSaveRule(draft);
    setSaving(false);
    const ok = result !== false;
    if (ok) {
      // Resync to the saved (trimmed/filtered) values now, and to the
      // backend-canonical rule when the refreshed state arrives.
      forceDraftResyncRef.current = true;
      setDraft((current) => (current ? normalizeSavedDraft(current) : current));
    }
    return ok;
  };

  const updateDraft = (updater: (current: UiRule) => UiRule) => {
    setDraft((current) => (current ? updater(current) : current));
  };

  const needle = query.trim().toLowerCase();

  const smartSettings = useMemo(
    () => ({
      autoShowMode: settings.autoShowMode,
      smartAutoIncludeBrowsers: settings.smartAutoIncludeBrowsers,
      autoShowOverrides: settings.autoShowOverrides,
    }),
    [
      settings.autoShowMode,
      settings.smartAutoIncludeBrowsers,
      settings.autoShowOverrides,
    ],
  );

  const mutedAppKeys = useMemo(() => new Set(settings.mutedApps ?? []), [settings.mutedApps]);

  const filteredRunningBase = useMemo(
    () =>
      runningApps.filter((app) => {
        const rule = ruleForRunning(rules, app);
        const name = rule?.displayName ?? app.displayName;
        if (!matchesCategoryFilter(category, rule?.category ?? app.category)) return false;
        const effective = runningAppStatus(rule, app);
        if (!matchesStatusFilter(status, classifyAppStatus(effective))) return false;
        if (!needle) return true;
        return (
          name.toLowerCase().includes(needle) ||
          app.exeName.toLowerCase().includes(needle) ||
          (app.company ?? "").toLowerCase().includes(needle)
        );
      }),
    [category, status, needle, rules, runningApps],
  );

  // System noise (Task Manager, Discord, Windows shell helpers) stays out of
  // the default Running list but reappears as soon as the user searches.
  const defaultRunningBase = useMemo(() => {
    if (needle) return filteredRunningBase;
    return filteredRunningBase.filter((app) => {
      const rule = ruleForRunning(rules, app);
      return Boolean(rule) || !isSystemNoiseApp(app);
    });
  }, [filteredRunningBase, needle, rules]);

  const noiseHiddenCount = useMemo(() => {
    if (needle) return 0;
    return filteredRunningBase.reduce((count, app) => {
      const rule = ruleForRunning(rules, app);
      return !rule && isSystemNoiseApp(app) ? count + 1 : count;
    }, 0);
  }, [filteredRunningBase, needle, rules]);

  const runningTabCount = useMemo(
    () =>
      runningApps.filter((app) => {
        const rule = ruleForRunning(rules, app);
        return Boolean(rule) || !isSystemNoiseApp(app);
      }).length,
    [rules, runningApps],
  );

  const hiddenRunningApps = useMemo(
    () =>
      defaultRunningBase.filter((app) => {
        const rule = ruleForRunning(rules, app);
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
        const rule = ruleForInstalled(rules, entry);
        if (!matchesCategoryFilter(category, installedCategory(rule, entry))) return false;
        const effective = installedAppStatus(rule, entry, smartSettings);
        if (!matchesStatusFilter(status, classifyAppStatus(effective))) return false;
        if (!needle) return true;
        return (
          entry.displayName.toLowerCase().includes(needle) ||
          entry.exeName.toLowerCase().includes(needle) ||
          entry.company.toLowerCase().includes(needle)
        );
      }),
    [catalog, category, status, needle, rules, smartSettings],
  );

  const filteredConfigured = useMemo(
    () =>
      rules.filter((rule) => {
        if (!matchesCategoryFilter(category, rule.category)) return false;
        if (!matchesStatusFilter(status, classifyAppStatus(ruleStatus(rule)))) {
          return false;
        }
        if (!needle) return true;
        return (
          rule.displayName.toLowerCase().includes(needle) ||
          rule.exeName.toLowerCase().includes(needle) ||
          rule.exeNames.some((e) => e.toLowerCase().includes(needle))
        );
      }),
    [category, status, needle, rules],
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

  const filtersActive = needle.length > 0 || category !== "all" || status !== "all";

  // Tab universe before search/category/status facets. Running applies the
  // existing system-noise and hidden-app visibility rules so counts match rows.
  const tabCandidates = useMemo(() => {
    if (tab === "running") {
      return runningApps
        .map((app) => {
          const rule = ruleForRunning(rules, app);
          const name = (rule?.displayName ?? app.displayName).toLowerCase();
          const effective = runningAppStatus(rule, app);
          return {
            category: rule?.category ?? app.category,
            bucket: classifyAppStatus(effective),
            rule,
            app,
            search: `${name}\n${app.exeName.toLowerCase()}\n${(app.company ?? "").toLowerCase()}`,
          };
        })
        .filter((candidate) => {
          if (!needle && !candidate.rule && isSystemNoiseApp(candidate.app)) return false;
          if (!showHiddenApps && !candidate.rule && mutedAppKeys.has(candidate.app.key)) {
            return false;
          }
          return true;
        });
    }
    if (tab === "installed") {
      return catalog.map((entry) => {
        const rule = ruleForInstalled(rules, entry);
        const effective = installedAppStatus(rule, entry, smartSettings);
        return {
          category: installedCategory(rule, entry),
          bucket: classifyAppStatus(effective),
          search: `${entry.displayName.toLowerCase()}\n${entry.exeName.toLowerCase()}\n${entry.company.toLowerCase()}`,
        };
      });
    }
    return rules.map((rule) => {
      const effective = ruleStatus(rule);
      return {
        category: rule.category,
        bucket: classifyAppStatus(effective),
        search: `${rule.displayName.toLowerCase()}\n${rule.exeName.toLowerCase()}\n${rule.exeNames.map((e) => e.toLowerCase()).join("\n")}`,
      };
    });
  }, [
    tab,
    runningApps,
    catalog,
    rules,
    smartSettings,
    needle,
    showHiddenApps,
    mutedAppKeys,
  ]);

  // Faceted counts: each row reflects the other active filters but not its own.
  const categoryCounts = useMemo(() => {
    const counts: Record<CategoryFilter, number> = {
      all: 0,
      agent: 0,
      development: 0,
      creative: 0,
      browser: 0,
      other: 0,
    };
    for (const candidate of tabCandidates) {
      if (!matchesStatusFilter(status, candidate.bucket)) continue;
      if (needle && !candidate.search.includes(needle)) continue;
      counts.all += 1;
      counts[candidate.category] += 1;
    }
    return counts;
  }, [tabCandidates, status, needle]);

  const statusCounts = useMemo(() => {
    const counts: Record<StatusFilter, number> = {
      all: 0,
      active: 0,
      smartHidden: 0,
      notShown: 0,
      unconfigured: 0,
    };
    for (const candidate of tabCandidates) {
      if (!matchesCategoryFilter(category, candidate.category)) continue;
      if (needle && !candidate.search.includes(needle)) continue;
      counts.all += 1;
      counts[candidate.bucket] += 1;
    }
    return counts;
  }, [tabCandidates, category, needle]);

  const statusOptions: Array<{ value: StatusFilter; label: string }> = [
    { value: "all", label: "All" },
    { value: "active", label: "Active" },
    ...(settings.autoShowMode === "smart"
      ? [{ value: "smartHidden" as const, label: "Hidden by Smart Auto" }]
      : []),
    { value: "notShown", label: "Not shown" },
    ...(tab !== "configured"
      ? [{ value: "unconfigured" as const, label: "Not configured" }]
      : []),
  ];

  const handleTabChange = (next: AppsTab) => {
    setTab(next);
    if (next === "configured" && status === "unconfigured") {
      setStatus("all");
    }
  };

  const clearFilters = () => {
    setQuery("");
    setCategory("all");
    setStatus("all");
    searchRef.current?.focus();
  };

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
    // (matched by executable name / built-in profile); open it instead.
    const builtin = findBuiltinRuleForExe(rules, source.exeName, source.displayName);
    if (builtin) {
      requestNav({ kind: "rule", ruleId: builtin.id });
      return;
    }
    // Queue the draft through the dirty guard: pendingRule/selection must
    // not change until the guard confirms (executeNav applies them).
    const rule = onAddAppRule({ ...source });
    requestNav({ kind: "newRule", rule });
  };

  const handleResetRule = (ruleId: string) => {
    forceDraftResyncRef.current = true;
    onResetRule(ruleId);
  };

  const handleToggleRule = (rule: UiRule, enabled: boolean): Promise<boolean> =>
    onToggleEnabled(rule.id, enabled);

  const handleEnableUnconfigured = (source: NewRuleSource): Promise<boolean> => {
    const builtin = findBuiltinRuleForExe(rules, source.exeName, source.displayName);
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
    handleTabChange("configured");
  };

  const inspectorBody = creatingCustom ? (
    <CustomRuleForm
      drawerOpen={drawerVisible}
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
      drawerOpen={drawerVisible}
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
      onResetRule={handleResetRule}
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
            onChange={handleTabChange}
          />

          <div className={`search-wrap${query ? " has-query" : ""}`}>
            <Icon name="search" size={14} className="search-wrap-icon" />
            <input
              ref={searchRef}
              type="search"
              className="input"
              aria-label="Search applications"
              aria-keyshortcuts="/ Control+F"
              placeholder="Search applications"
              autoComplete="off"
              spellCheck={false}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape" && query) {
                  e.preventDefault();
                  setQuery("");
                }
              }}
            />
            {query ? (
              <button
                type="button"
                className="search-clear"
                aria-label="Clear search"
                title="Clear search"
                onClick={() => {
                  setQuery("");
                  searchRef.current?.focus();
                }}
              >
                <Icon name="close" size={12} />
              </button>
            ) : null}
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

      <div className="apps-filter-bar" aria-label="Application filters">
        <div className="apps-filter-row" role="group" aria-label="Filter by category">
          <span className="apps-filter-label" aria-hidden="true">
            Category
          </span>
          {CATEGORY_OPTIONS.map((opt) => (
            <button
              key={opt.value}
              type="button"
              className="filter-chip"
              aria-pressed={category === opt.value}
              aria-label={`${opt.label} ${categoryCounts[opt.value]}`}
              onClick={() => setCategory(opt.value)}
            >
              <span>{opt.label}</span>
              <span className="filter-chip-count" aria-hidden="true">
                {` ${categoryCounts[opt.value]}`}
              </span>
            </button>
          ))}
        </div>
        <div className="apps-filter-row" role="group" aria-label="Filter by status">
          <span className="apps-filter-label" aria-hidden="true">
            Status
          </span>
          {statusOptions.map((opt) => (
            <button
              key={opt.value}
              type="button"
              className="filter-chip"
              aria-pressed={status === opt.value}
              aria-label={`${opt.label} ${statusCounts[opt.value]}`}
              onClick={() => setStatus(opt.value)}
            >
              <span>{opt.label}</span>
              <span className="filter-chip-count" aria-hidden="true">
                {` ${statusCounts[opt.value]}`}
              </span>
            </button>
          ))}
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
          totalCount={tabCandidates.length}
          selectedRuleId={selectedRuleId}
          trace={trace}
          isLiveTransport={isLiveTransport}
          settings={settings}
          mutedAppKeys={mutedAppKeys}
          filtersActive={filtersActive}
          movingRuleId={movingRuleId}
          onClearFilters={clearFilters}
          onBrowseInstalled={() => handleTabChange("installed")}
          onOpenRule={(ruleId) => requestNav({ kind: "rule", ruleId })}
          onCustomizeNew={handleConfigureNew}
          onToggleRule={handleToggleRule}
          onEnableUnconfigured={handleEnableUnconfigured}
          onSetObservedAppMuted={onSetObservedAppMuted}
          onSetAutoShowOverride={onSetAutoShowOverride}
          onMovePriority={(ruleId, direction) => void handleMovePriority(ruleId, direction)}
        />

        {!drawerVisible ? <DesktopInspectorSlot>{inspectorBody}</DesktopInspectorSlot> : null}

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

      {drawerVisible ? (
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
