import { useEffect, useMemo, useRef, useState } from "react";
import type { Category, ConnectionInfo, PresenceButton } from "../../lib/types";
import type {
  UiCatalogEntry,
  UiRule,
  UiRunningApp,
  UiSettings,
  UiTrace,
} from "../types";
import { elapsedMsSince, formatSessionClock } from "../sessionClock";
import {
  AUTHORIZED_ARTWORK_KEYS,
  AUTHORIZED_ARTWORK_LABELS,
  isValidButtonLabel,
  isValidHttpsButtonUrl,
  isValidHttpsIconUrl,
  MAX_BUTTON_LABEL_LENGTH,
  MAX_BUTTON_URL_LENGTH,
  MAX_ICON_URL_LENGTH,
  MAX_PRESENCE_BUTTONS,
  resolveAutoIconUrl,
} from "../../lib/appArtwork";
import { commands } from "../../lib/bridge";
import { AppIcon, Icon } from "../Icons";
import { DiscordPreviewCard } from "../DiscordPreviewCard";
import { useFocusTrap } from "../useFocusTrap";
import {
  Button,
  Disclosure,
  EmptyState,
  IconButton,
  NumberField,
  Segmented,
  StatusPill,
  SwitchRow,
  TextField,
} from "../Primitives";

type AppsTab = "running" | "installed" | "configured";
type EligibilityFilter = "all" | "enabled" | "disabled" | "detected";
type CategoryFilter = "all" | Category;

type PendingNavigation =
  | { kind: "rule"; ruleId: string }
  | { kind: "custom" }
  | { kind: "closeDrawer" };

type SanitizedDraft = {
  displayName: string;
  details: string;
  state: string;
  largeText: string;
  smallText: string;
  status: "pending" | "ready" | "error";
};

const emptySanitizedDraft: SanitizedDraft = {
  displayName: "",
  details: "",
  state: "",
  largeText: "",
  smallText: "",
  status: "ready",
};

function IconUrlField({
  id,
  value,
  appName = "",
  exeName = "",
  allowAutoIcon = true,
  onChange,
}: {
  id: string;
  value: string;
  appName?: string;
  exeName?: string;
  allowAutoIcon?: boolean;
  onChange: (value: string) => void;
}) {
  const trimmed = value.trim();
  const validUrl = trimmed.length > 0 && isValidHttpsIconUrl(trimmed);
  const invalidUrl = trimmed.length > 0 && !validUrl;
  const autoUrl =
    trimmed.length === 0 && allowAutoIcon ? resolveAutoIconUrl(appName, exeName) : null;
  const previewSrc = validUrl ? trimmed : autoUrl;
  const [loadError, setLoadError] = useState(false);

  useEffect(() => {
    setLoadError(false);
  }, [previewSrc]);

  return (
    <div className="field">
      <label className="field-label" htmlFor={id}>
        Icon URL (HTTPS)
      </label>
      <div className="icon-url-row">
        <div
          className={`icon-url-thumb${previewSrc && !loadError ? " is-loaded" : ""}`}
          aria-hidden="true"
          title={
            previewSrc
              ? loadError
                ? "Icon preview could not load"
                : validUrl
                  ? "Live icon preview"
                  : "Auto-detected icon preview"
              : "Automatic icon detection"
          }
        >
          {previewSrc && !loadError ? (
            <img
              src={previewSrc}
              alt=""
              width={24}
              height={24}
              draggable={false}
              onError={() => setLoadError(true)}
            />
          ) : (
            <Icon name="apps" size={15} />
          )}
        </div>
        <input
          id={id}
          type="url"
          className="input is-mono"
          value={value}
          placeholder="https://cdn.example.com/icon.png"
          maxLength={MAX_ICON_URL_LENGTH}
          aria-invalid={invalidUrl || undefined}
          onChange={(e) => onChange(e.target.value)}
        />
      </div>
      {invalidUrl ? (
        <span className="field-error" role="alert">
          Must be a valid https:// URL (max {MAX_ICON_URL_LENGTH} characters, no spaces).
        </span>
      ) : loadError ? (
        <span className="field-hint">
          Preview could not load. Leave blank for automatic icon detection.
        </span>
      ) : (
        <span className="field-hint">Leave blank for automatic icon detection.</span>
      )}
    </div>
  );
}

function areButtonsEqual(a: PresenceButton[], b: PresenceButton[]): boolean {
  if (a.length !== b.length) return false;
  return a.every((btn, i) => btn.label === b[i].label && btn.url === b[i].url);
}

function ButtonsEditor({
  idPrefix,
  buttons,
  onChange,
}: {
  idPrefix: string;
  buttons: PresenceButton[];
  onChange: (next: PresenceButton[]) => void;
}) {
  const canAdd = buttons.length < MAX_PRESENCE_BUTTONS;

  const updateRow = (index: number, patch: Partial<PresenceButton>) => {
    onChange(buttons.map((row, i) => (i === index ? { ...row, ...patch } : row)));
  };

  const removeRow = (index: number) => {
    onChange(buttons.filter((_, i) => i !== index));
  };

  const addRow = () => {
    if (!canAdd) return;
    onChange([...buttons, { label: "", url: "" }]);
  };

  return (
    <div className="field buttons-editor">
      <div className="buttons-editor-head">
        <span className="field-label">Buttons (max 2)</span>
        {canAdd ? (
          <Button variant="ghost" size="sm" onClick={addRow}>
            + Add button
          </Button>
        ) : null}
      </div>

      {buttons.map((button, index) => {
        const touched = button.label.trim().length > 0 || button.url.trim().length > 0;
        const labelInvalid = touched && !isValidButtonLabel(button.label);
        const urlInvalid = touched && !isValidHttpsButtonUrl(button.url.trim());
        return (
          <div key={`${idPrefix}-${index}`} className="buttons-editor-item">
            <div className="buttons-editor-row">
              <input
                id={`${idPrefix}-label-${index}`}
                type="text"
                className="input"
                value={button.label}
                placeholder={`Button ${index + 1} label`}
                aria-label={`Button ${index + 1} label`}
                maxLength={MAX_BUTTON_LABEL_LENGTH}
                aria-invalid={labelInvalid || undefined}
                onChange={(e) => updateRow(index, { label: e.target.value })}
              />
              <input
                id={`${idPrefix}-url-${index}`}
                type="url"
                className="input is-mono"
                value={button.url}
                placeholder="https://example.com"
                aria-label={`Button ${index + 1} URL (HTTPS)`}
                maxLength={MAX_BUTTON_URL_LENGTH}
                aria-invalid={urlInvalid || undefined}
                onChange={(e) => updateRow(index, { url: e.target.value })}
              />
              <button
                type="button"
                className="icon-btn"
                aria-label={`Remove button ${index + 1}`}
                title="Remove button"
                onClick={() => removeRow(index)}
              >
                <Icon name="trash" size={14} />
              </button>
            </div>
            {labelInvalid || urlInvalid ? (
              <span className="field-error" role="alert">
                {labelInvalid
                  ? `Label must be 1–${MAX_BUTTON_LABEL_LENGTH} characters.`
                  : `URL must be a valid https:// URL (max ${MAX_BUTTON_URL_LENGTH} characters, no spaces).`}
              </span>
            ) : null}
          </div>
        );
      })}

      <span className="field-hint">
        Up to 2 buttons. On Discord, buttons are only clickable by other users.
      </span>
    </div>
  );
}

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
    a.artwork.smallImage === b.artwork.smallImage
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
  trace,
  initialRuleId,
  onClearInitialRule,
  onToggleEnabled,
  onSetAutomaticExclusion,
  onSaveRule,
  onSaveNewRule,
  onResetRule,
  onAddAppRule,
  onCreateCustomRule,
  onDeleteRule,
  onPin,
  onMuteObservedApp,
  onUnmuteObservedApp,
  onMoveProfilePriority,
  onRescanCatalog,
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
  onSetAutomaticExclusion: (key: string, excluded: boolean) => Promise<boolean>;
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
    buttons?: PresenceButton[];
  }) => Promise<UiRule | null>;
  onDeleteRule: (ruleId: string) => void;
  onPin: (profileId: string | null) => void;
  onMuteObservedApp: (key: string) => void;
  onUnmuteObservedApp: (key: string) => void;
  onMoveProfilePriority: (profileId: string, direction: "up" | "down") => Promise<boolean> | void;
  onRescanCatalog: () => void;
}) {
  const isLiveTransport = connection?.mode === "live" || settings.discordMode === "live";
  const [tab, setTab] = useState<AppsTab>(initialRuleId ? "configured" : "running");
  const [savingApproval, setSavingApproval] = useState(false);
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

  const draftElapsedMs = useMemo(() => {
    if (!draft) return null;
    const run = runningApps.find((r) => r.key === draft.key || r.profileId === draft.id);
    if (run && run.elapsedMs !== null) return run.elapsedMs;
    if (trace.selectedRule?.id === draft.id && trace.selectedElapsedMs !== null) {
      return trace.selectedElapsedMs;
    }
    return elapsedMsSince(draft.sessionStartMs, Date.now());
  }, [draft, runningApps, trace.selectedRule?.id, trace.selectedElapsedMs]);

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

  const needle = query.trim().toLowerCase();

  const filteredRunningBase = useMemo(
    () =>
      runningApps.filter((app) => {
        const rule = rules.find((r) => r.key === app.key || r.id === app.profileId);
        const name = rule?.displayName ?? app.displayName;
        if (category !== "all" && (rule?.category ?? app.category) !== category) return false;
        if (eligibility === "enabled" && !rule?.enabled) return false;
        if (eligibility === "disabled" && (!rule || rule.enabled)) return false;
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

  const mutedAppKeys = useMemo(() => new Set(settings.mutedApps ?? []), [settings.mutedApps]);
  const hiddenRunningApps = useMemo(
    () =>
      filteredRunningBase.filter((app) => {
        const rule = rules.find((r) => r.key === app.key || r.id === app.profileId);
        return !rule && mutedAppKeys.has(app.key);
      }),
    [filteredRunningBase, mutedAppKeys, rules],
  );
  const filteredRunning = useMemo(() => {
    if (showHiddenApps) return filteredRunningBase;
    const hiddenKeys = new Set(hiddenRunningApps.map((app) => app.key));
    return filteredRunningBase.filter((app) => !hiddenKeys.has(app.key));
  }, [filteredRunningBase, hiddenRunningApps, showHiddenApps]);

  const filteredInstalled = useMemo(
    () =>
      catalog.filter((entry) => {
        const rule = rules.find((r) => r.key === entry.key);
        if (category !== "all" && entry.category !== category) return false;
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
        if (category !== "all" && rule.category !== category) return false;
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

  const handleMovePriority = async (profileId: string, direction: "up" | "down") => {
    if (movingRuleId) return;
    setMovingRuleId(profileId);
    try {
      await onMoveProfilePriority(profileId, direction);
    } finally {
      setMovingRuleId(null);
    }
  };

  const handleConfigureNew = (source: {
    key: string;
    displayName: string;
    exeName: string;
    company: string;
    category: Category;
    packageFamily: string | null;
    identity: UiRule["identity"];
  }) => {
    const rule = onAddAppRule(source);
    setPendingRule(rule);
    setSelectedRuleId(rule.id);
    requestNav({ kind: "rule", ruleId: rule.id });
  };

  const [customName, setCustomName] = useState("");
  const [customExe, setCustomExe] = useState("");
  const [customPath, setCustomPath] = useState("");
  const [customExclude, setCustomExclude] = useState("");
  const [customCategory, setCustomCategory] = useState<Category>("development");
  const [customPriority, setCustomPriority] = useState(60);
  const [customIconUrl, setCustomIconUrl] = useState("");
  const [customButtons, setCustomButtons] = useState<PresenceButton[]>([]);
  const [customError, setCustomError] = useState<string | null>(null);

  const submitCustomRule = async () => {
    if (!customName.trim()) {
      setCustomError("Enter a display name.");
      return;
    }
    if (!customExe.trim()) {
      setCustomError("Enter an executable name (for example, app.exe).");
      return;
    }
    if (customIconUrl.trim() && !isValidHttpsIconUrl(customIconUrl.trim())) {
      setCustomError("Icon URL must be a valid https:// URL.");
      return;
    }
    const nonEmptyButtons = customButtons
      .map((button) => ({ label: button.label.trim(), url: button.url.trim() }))
      .filter((button) => button.label.length > 0 || button.url.length > 0);
    if (
      nonEmptyButtons.some(
        (button) => !isValidButtonLabel(button.label) || !isValidHttpsButtonUrl(button.url),
      )
    ) {
      setCustomError("Each button needs a 1–32 char label and a valid https:// URL.");
      return;
    }
    setCustomError(null);
    const created = await onCreateCustomRule({
      displayName: customName,
      exeName: customExe,
      pathContains: customPath,
      excludePath: customExclude,
      category: customCategory,
      priority: customPriority,
      iconUrl: customIconUrl.trim() || undefined,
      buttons: nonEmptyButtons,
    });
    if (!created) {
      setCustomError("The rule could not be saved. Review the values and try again.");
      return;
    }
    setPendingRule(created);
    setCustomName("");
    setCustomExe("");
    setCustomPath("");
    setCustomExclude("");
    setCustomIconUrl("");
    setCustomButtons([]);
    setCreatingCustom(false);
    setSelectedRuleId(created.id);
    setTab("configured");
  };

  const inspectorBody = creatingCustom ? (
    <div className="inspector-shell" aria-label="Create custom rule">
      <div className="inspector-header">
        <div className="panel-head">
          <div>
            <h2 className="panel-title">New custom rule</h2>
            <p className="panel-desc">
              New rules start with sharing disabled until you explicitly turn them on.
            </p>
          </div>
          {drawerOpen ? (
            <button
              ref={drawerCloseRef}
              type="button"
              className="icon-btn"
              aria-label="Close inspector"
              onClick={() => {
                setCreatingCustom(false);
                setDrawerOpen(false);
              }}
            >
              <Icon name="close" size={16} />
            </button>
          ) : null}
        </div>
      </div>

      <div className="inspector-scroll">
        <TextField
          id="custom-name"
          label="Display name"
          value={customName}
          placeholder="e.g. Godot Engine"
          onChange={setCustomName}
        />
        <TextField
          id="custom-exe"
          label="Executable name"
          value={customExe}
          placeholder="e.g. Godot.exe"
          mono
          onChange={setCustomExe}
        />
        <TextField
          id="custom-path"
          label="Optional folder constraint"
          value={customPath}
          placeholder="e.g. Tools\\Godot"
          hint="Narrows matching without publishing any local path."
          mono
          onChange={setCustomPath}
        />
        <TextField
          id="custom-exclude"
          label="Optional exclusion fragment"
          value={customExclude}
          placeholder="e.g. WindowsApps\\Vendor"
          hint="Rejects a match when the image path contains this fragment."
          mono
          onChange={setCustomExclude}
        />
        <IconUrlField
          id="custom-icon-url"
          value={customIconUrl}
          appName={customName}
          exeName={customExe}
          allowAutoIcon
          onChange={setCustomIconUrl}
        />
        <ButtonsEditor
          idPrefix="custom-btn"
          buttons={customButtons}
          onChange={setCustomButtons}
        />
        <div className="form-grid-2">
          <div className="field">
            <label className="field-label" htmlFor="custom-category">
              Category
            </label>
            <select
              id="custom-category"
              className="select"
              value={customCategory}
              onChange={(e) => setCustomCategory(e.target.value as Category)}
            >
              <option value="agent">Agent</option>
              <option value="development">Development</option>
              <option value="creative">Creative</option>
              <option value="browser">Browser</option>
              <option value="other">Other</option>
            </select>
          </div>
          <NumberField
            id="custom-priority"
            label="Priority"
            value={customPriority}
            min={1}
            max={100}
            onChange={setCustomPriority}
          />
        </div>

        {customError ? (
          <p className="field-error" role="alert">
            {customError}
          </p>
        ) : null}
      </div>

      <div className="inspector-footer">
        <div style={{ display: "flex", gap: "8px" }}>
          <Button variant="primary" size="sm" onClick={submitCustomRule}>
            Create rule
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setCreatingCustom(false);
              if (drawerOpen) setDrawerOpen(false);
            }}
          >
            Cancel
          </Button>
        </div>
      </div>
    </div>
  ) : draft && selectedRule ? (
    <div className="inspector-shell" aria-label={`${draft.displayName} inspector`}>
      {/* Sticky Header */}
      <div className="inspector-header">
        <div className="panel-head">
          <div style={{ display: "flex", alignItems: "center", gap: "12px", minWidth: 0 }}>
            <AppIcon
              profileId={draft.id}
              appKey={draft.key}
              name={draft.displayName}
              category={draft.category}
              size={38}
            />
            <div style={{ minWidth: 0 }}>
              <h2 className="panel-title">{draft.displayName || "Untitled rule"}</h2>
              <p className="panel-desc">
                {draft.company ?? "Local rule"} ·{" "}
                {draft.source === "builtin"
                  ? "Built-in"
                  : draft.source === "custom"
                    ? "Custom rule"
                    : "Universal rule"}
                {isNewRule ? " · Suggested defaults applied" : ""}
              </p>
            </div>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
            {isDirty ? (
              <StatusPill tone="warn" dot>
                Unsaved changes
              </StatusPill>
            ) : trace.selectedRule?.id === draft.id ? (
              <StatusPill tone="accent" dot>
                {isLiveTransport ? "Active · Live" : "Selected"}
              </StatusPill>
            ) : draft.enabled ? (
              <StatusPill tone="accent">Sharing enabled</StatusPill>
            ) : (
              <StatusPill tone="muted">Sharing disabled</StatusPill>
            )}

            {isNewRule ? <StatusPill tone="accent">Suggested defaults</StatusPill> : null}

            {drawerOpen ? (
              <button
                ref={drawerCloseRef}
                type="button"
                className="icon-btn"
                aria-label="Close inspector"
                onClick={() => requestNav({ kind: "closeDrawer" })}
              >
                <Icon name="close" size={16} />
              </button>
            ) : null}
          </div>
        </div>

        {pendingNav ? (
          <div className="dirty-guard" role="alertdialog" aria-label="Unsaved changes confirmation">
            <span>
              You have unsaved edits to <strong>{selectedRule.displayName}</strong>.
            </span>
            <div className="dirty-guard-actions">
              <Button
                variant="primary"
                size="sm"
                onClick={async () => {
                  const ok = await handleSave();
                  if (ok) executeNav(pendingNav);
                }}
                disabled={saving}
              >
                Save &amp; continue
              </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  setDraft(structuredClone(selectedRule));
                  executeNav(pendingNav);
                }}
              >
                Discard changes
              </Button>
              <Button variant="ghost" size="sm" autoFocus onClick={() => setPendingNav(null)}>
                Stay
              </Button>
            </div>
          </div>
        ) : null}
      </div>

      {/* Scrollable Body */}
      <div className="inspector-scroll">
        <SwitchRow
          label="Eligible for sharing"
          description="When on, SIGNAL can select this app for preview (and live Discord when authorized). New rules default to off."
          checked={isNewRule ? draft.enabled : selectedRule.enabled}
          pending={savingApproval}
          onChange={async (checked) => {
            if (isNewRule) {
              setDraft({ ...draft, enabled: checked });
              return;
            }
            setSavingApproval(true);
            try {
              if (await onToggleEnabled(draft.id, checked)) {
                setDraft((current) =>
                  current?.id === draft.id ? { ...current, enabled: checked } : current,
                );
              }
            } finally {
              setSavingApproval(false);
            }
          }}
        />

        {!isNewRule && selectedRule.automaticPackageKey ? (
          <SwitchRow
            label="Exclude from approved-app preview"
            description="Keeps this package out of automatic preview, including when pinned."
            checked={Boolean(selectedRule.excludedFromAutomation)}
            pending={savingApproval}
            onChange={async (excluded) => {
              const key = selectedRule.automaticPackageKey;
              if (!key) return;
              setSavingApproval(true);
              try {
                await onSetAutomaticExclusion(key, excluded);
              } finally {
                setSavingApproval(false);
              }
            }}
          />
        ) : null}

        {draft.identity === "basenameOnly" ? (
          <div className="inline-alert">
            <span>
              <strong>Review identity:</strong> matched by executable name only without publisher
              metadata.
            </span>
          </div>
        ) : null}

        <div className="apps-inspector-inline-preview">
          {sanitized.status === "error" ? (
            <div className="inline-alert is-danger" role="alert">
              <span>
                Draft preview unavailable: the text could not be sanitized. Raw draft text is not
                shown here.
              </span>
            </div>
          ) : null}
          {previewRule ? (
            <DiscordPreviewCard
              rule={previewRule}
              connection={connection}
              elapsedMs={draftElapsedMs}
              mode={settings.selectionMode}
              neutralKey={settings.neutralArtwork.largeImage ?? "signal_neutral"}
              live={settings.discordMode === "live"}
              isDraft={isDirty || isNewRule}
            />
          ) : null}
        </div>

        <TextField
          id="inspector-display-name"
          label="Display name"
          value={draft.displayName}
          maxLength={64}
          onChange={(val) => setDraft({ ...draft, displayName: val })}
        />

        <TextField
          id="inspector-details"
          label="Activity details"
          value={draft.details}
          placeholder="e.g. Working in workspace"
          hint="Local file paths (C:\\...) and tokens are automatically redacted to [path hidden]."
          maxLength={128}
          onChange={(val) => setDraft({ ...draft, details: val })}
        />

        <TextField
          id="inspector-state"
          label="Activity state (optional)"
          value={draft.state}
          placeholder={
            draft.bridgeSupported && draft.bridgeEnabled && settings.allowBridgeMetadata
              ? "Blank uses opted-in bridge metadata"
              : "e.g. Editing components"
          }
          hint={
            draft.bridgeSupported
              ? "Manual text overrides bridge metadata; leave blank to use bridge metadata when enabled."
              : undefined
          }
          maxLength={128}
          onChange={(val) => setDraft({ ...draft, state: val })}
        />

        <IconUrlField
          id="inspector-icon-url"
          value={draft.iconUrl ?? ""}
          appName={draft.displayName}
          exeName={draft.exeName}
          allowAutoIcon={draft.source !== "builtin"}
          onChange={(val) => setDraft({ ...draft, iconUrl: val || null })}
        />

        <ButtonsEditor
          idPrefix="inspector-btn"
          buttons={draft.buttons ?? []}
          onChange={(buttons) => setDraft({ ...draft, buttons })}
        />

        <div className="field">
          <label className="field-label" htmlFor="inspector-artwork-select">
            Discord artwork
          </label>
          <select
            id="inspector-artwork-select"
            className="select"
            value={draft.artwork.largeImage ?? ""}
            onChange={(e) =>
              setDraft({
                ...draft,
                artwork: { ...draft.artwork, largeImage: e.target.value || null },
              })
            }
          >
            <option value="">Automatic (Auto-icon)</option>
            <option value="signal_neutral">SIGNAL neutral fallback</option>
            {AUTHORIZED_ARTWORK_KEYS
              .filter((key) => key !== "signal_neutral")
              .map((key) => (
                <option key={key} value={key}>
                  {AUTHORIZED_ARTWORK_LABELS[key] ?? key}
                </option>
              ))}
          </select>
        </div>

        <SwitchRow
          label="Show session elapsed timer"
          checked={draft.showSessionTimer}
          onChange={(checked) => setDraft({ ...draft, showSessionTimer: checked })}
        />

        <Disclosure
          title="Advanced & technical details"
          badge={<span className="pill pill-muted">{draft.capability}</span>}
        >
          <div className="form-grid-2">
            <TextField
              id="inspector-raw-asset"
              label="Raw artwork key"
              value={draft.artwork.largeImage ?? ""}
              placeholder="signal_neutral"
              mono
              onChange={(val) =>
                setDraft({
                  ...draft,
                  artwork: { ...draft.artwork, largeImage: val || null },
                })
              }
            />
            <NumberField
              id="inspector-priority"
              label="Selection priority"
              value={draft.priority}
              min={1}
              max={100}
              onChange={(val) => setDraft({ ...draft, priority: val })}
            />
          </div>

          <div className="form-grid-2">
            <TextField
              id="inspector-large-text"
              label="Large image text"
              value={draft.artwork.largeText ?? ""}
              maxLength={128}
              onChange={(val) =>
                setDraft({
                  ...draft,
                  artwork: { ...draft.artwork, largeText: val || null },
                })
              }
            />
            <TextField
              id="inspector-small-asset"
              label="Small image key"
              value={draft.artwork.smallImage ?? ""}
              maxLength={64}
              mono
              onChange={(val) =>
                setDraft({
                  ...draft,
                  artwork: { ...draft.artwork, smallImage: val || null },
                })
              }
            />
          </div>
          <TextField
            id="inspector-small-text"
            label="Small image text"
            value={draft.artwork.smallText ?? ""}
            maxLength={128}
            onChange={(val) =>
              setDraft({
                ...draft,
                artwork: { ...draft.artwork, smallText: val || null },
              })
            }
          />

          <TextField
            id="inspector-appid-override"
            label="Per-app Discord Application ID (optional)"
            value={draft.discordAppId ?? ""}
            placeholder="Uses global ID if blank"
            mono
            maxLength={20}
            onChange={(val) => setDraft({ ...draft, discordAppId: val || null })}
          />

          {draft.bridgeSupported ? (
            <SwitchRow
              label="Use local bridge metadata"
              description="Reads opt-in local JSON bridge metadata only when Activity state is blank and privacy allows it."
              checked={draft.bridgeEnabled}
              onChange={(checked) => setDraft({ ...draft, bridgeEnabled: checked })}
            />
          ) : null}

          <dl className="kv-list">
            <div className="kv-item">
              <dt>Executable(s)</dt>
              <dd className="mono">{draft.exeNames.join(", ")}</dd>
            </div>
            <div className="kv-item">
              <dt>Canonical key</dt>
              <dd className="mono">{draft.key}</dd>
            </div>
            <div className="kv-item">
              <dt>Identity confidence</dt>
              <dd>{draft.identity}</dd>
            </div>
            <div className="kv-item">
              <dt>Observed counts</dt>
              <dd>
                {(() => {
                  const run = runningApps.find(
                    (r) => r.key === draft.key || r.profileId === draft.id,
                  );
                  return run
                    ? `${run.windowCount} window · ${run.processCount} processes`
                    : draft.running
                      ? "Running (Running list hidden)"
                      : "Not running";
                })()}
              </dd>
            </div>
          </dl>
        </Disclosure>
      </div>

      {/* Sticky Action Footer */}
      <div className="inspector-footer">
        <div style={{ display: "flex", gap: "8px", flexWrap: "wrap" }}>
          <Button
            variant="primary"
            size="sm"
            disabled={saving || (!isDirty && !isNewRule)}
            onClick={() => void handleSave()}
          >
            {saving ? "Saving…" : isNewRule ? "Add application" : "Save changes"}
          </Button>
          {isDirty ? (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => setDraft(structuredClone(selectedRule))}
            >
              Discard
            </Button>
          ) : null}
        </div>

        <div style={{ display: "flex", gap: "8px", flexWrap: "wrap" }}>
          <Button
            variant="secondary"
            size="sm"
            icon="pin"
            ariaLabel={`${settings.pinnedProfileId === draft.id ? "Unpin" : "Pin"} ${draft.displayName}`}
            disabled={settings.pinnedProfileId !== draft.id &&
              (!selectedRule.enabled || (settings.approvedAppAutomation && !selectedRule.approvedPackageRule))}
            onClick={() =>
              onPin(settings.pinnedProfileId === draft.id ? null : draft.id)
            }
          >
            {settings.pinnedProfileId === draft.id ? "Unpin" : "Pin"}
          </Button>
          <Button variant="ghost" size="sm" onClick={() => onResetRule(draft.id)}>
            Reset defaults
          </Button>
          {draft.source !== "builtin" ? (
            <Button
              variant="danger"
              size="sm"
              icon="trash"
              onClick={() => {
                onDeleteRule(draft.id);
                setDrawerOpen(false);
              }}
            >
              Remove
            </Button>
          ) : null}
        </div>
      </div>
    </div>
  ) : (
    <EmptyState
      icon="apps"
      title="Select an application"
      body="Choose an application from the list to inspect its sharing status, customize its Discord preview, or review its technical details."
    />
  );

  return (
    <div className="apps-layout">
      {/* Toolbar */}
      <div className="toolbar">
        <div className="toolbar-group">
          <Segmented<AppsTab>
            label="Application list view"
            value={tab}
            options={[
              { value: "running", label: "Running", count: runningApps.length },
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
              className="select"
              style={{ width: "auto", minWidth: "130px" }}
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
              className="select"
              style={{ width: "auto", minWidth: "140px" }}
              aria-label="Filter by sharing status"
              value={eligibility}
              onChange={(e) => setEligibility(e.target.value as EligibilityFilter)}
            >
              <option value="all">All states</option>
              <option value="enabled">Sharing enabled</option>
              <option value="disabled">Sharing disabled</option>
              <option value="detected">Detected only</option>
            </select>
          </div>
        </div>

        <div style={{ display: "flex", gap: "8px", alignItems: "center" }}>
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

      {tab === "installed" && catalogPartial ? (
        <div className="inline-alert" role="status">
          <span>
            Installed catalog scan was partial; some shortcuts or registrations were unreadable.
          </span>
        </div>
      ) : null}

      {/* Master-Detail Split */}
      <div className="apps-split">
        <section aria-label="Applications list">
          {tab === "running" && settings.showRunningApps && hiddenRunningApps.length > 0 ? (
            <div className="hidden-filter-row">
              <Button
                variant="ghost"
                size="sm"
                icon={showHiddenApps ? "eyeOff" : "eye"}
                ariaPressed={showHiddenApps}
                ariaLabel={`${showHiddenApps ? "Hide hidden" : "Show hidden"} (${hiddenRunningApps.length})`}
                onClick={() => setShowHiddenApps((current) => !current)}
              >
                {showHiddenApps
                  ? `Hide hidden (${hiddenRunningApps.length})`
                  : `Show hidden (${hiddenRunningApps.length})`}
              </Button>
            </div>
          ) : null}
          {tab === "running" ? (
            !settings.showRunningApps ? (
              <EmptyState
                icon="shield"
                title="Running discovery is off"
                body="Turn on Running applications in Settings → Privacy to see observed desktop windows."
              />
            ) : filteredRunning.length === 0 ? (
              <EmptyState
                icon={hiddenRunningApps.length > 0 && !showHiddenApps ? "eyeOff" : "apps"}
                title={
                  hiddenRunningApps.length > 0 && !showHiddenApps
                    ? "No visible running applications"
                    : "No matching running applications"
                }
                body={
                  hiddenRunningApps.length > 0 && !showHiddenApps
                    ? "Hidden observed apps can be restored at any time with Show hidden."
                    : "Try clearing your search or filters, or switch to Installed to configure an app before opening it."
                }
              />
            ) : (
              <ul className="app-list">
                {filteredRunning.map((app) => {
                  const rule = rules.find((r) => r.key === app.key || r.id === app.profileId) ?? null;
                  const isMuted = !rule && mutedAppKeys.has(app.key);
                  const isSelectedForPreview = trace.selectedRunning?.key === app.key;
                  const isInspected = rule !== null && selectedRuleId === rule.id;

                  return (
                    <li
                      key={app.key}
                      className={`app-row ${isInspected ? "is-selected" : ""}`.trim()}
                    >
                      <button
                        type="button"
                        className="app-row-trigger"
                        onClick={() =>
                          rule
                            ? requestNav({
                                kind: "rule",
                                ruleId: rule.id,
                              })
                            : handleConfigureNew({
                                key: app.key,
                                displayName: app.displayName,
                                exeName: app.exeName,
                                company: app.company ?? "",
                                category: app.category,
                                packageFamily: app.packageFamily,
                                identity: app.identity,
                              })
                        }
                      >
                        <AppIcon
                          profileId={rule?.id}
                          appKey={rule?.key ?? app.key}
                          name={rule?.displayName ?? app.displayName}
                          category={rule?.category ?? app.category}
                          size={32}
                        />
                        <div className="app-row-copy">
                          <div className="app-row-title-line">
                            <span className="app-row-name">
                              {rule?.displayName ?? app.displayName}
                            </span>
                            {isSelectedForPreview ? (
                              <StatusPill tone="accent" dot>
                                {isLiveTransport ? "Active · Live" : "Selected"}
                              </StatusPill>
                            ) : rule?.enabled ? (
                              <StatusPill tone="accent">Sharing enabled</StatusPill>
                            ) : rule ? (
                              <StatusPill tone="muted">Sharing disabled</StatusPill>
                            ) : (
                              <StatusPill tone="neutral">Detected</StatusPill>
                            )}
                          </div>
                          <span className="app-row-intent">
                            {app.foreground ? "In focus" : "Running in background"}
                            {rule ? "" : " · Add local rule to configure"}
                          </span>
                        </div>
                      </button>

                      <div className="app-row-meta">
                        <span className="app-clock">
                          {app.elapsedMs !== null ? formatSessionClock(app.elapsedMs) : "—"}
                        </span>
                        {rule ? (
                          <Button
                            variant="ghost"
                            size="sm"
                            onClick={() => requestNav({ kind: "rule", ruleId: rule.id })}
                          >
                            Inspect
                          </Button>
                        ) : (
                          <>
                            <Button
                              variant="secondary"
                              size="sm"
                              icon="plus"
                              onClick={() =>
                                handleConfigureNew({
                                  key: app.key,
                                  displayName: app.displayName,
                                  exeName: app.exeName,
                                  company: app.company ?? "",
                                  category: app.category,
                                  packageFamily: app.packageFamily,
                                  identity: app.identity,
                                })
                              }
                            >
                              Configure
                            </Button>
                            {isMuted ? (
                              <Button
                                variant="ghost"
                                size="sm"
                                icon="eye"
                                ariaLabel={`Restore ${app.displayName}`}
                                onClick={() => onUnmuteObservedApp(app.key)}
                              >
                                Restore
                              </Button>
                            ) : (
                              <Button
                                variant="ghost"
                                size="sm"
                                icon="eyeOff"
                                ariaLabel={`Hide ${app.displayName}`}
                                onClick={() => onMuteObservedApp(app.key)}
                              >
                                Hide
                              </Button>
                            )}
                          </>
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )
          ) : null}

          {tab === "installed" ? (
            filteredInstalled.length === 0 ? (
              <EmptyState
                icon="apps"
                title="No matching installed entries"
                body="Installed discovery scans Start Menu shortcuts and Windows uninstall registrations on demand."
              />
            ) : (
              <ul className="app-list">
                {filteredInstalled.map((entry) => {
                  const rule = rules.find((r) => r.key === entry.key) ?? null;
                  const isInspected = rule !== null && selectedRuleId === rule.id;

                  return (
                    <li
                      key={entry.key}
                      className={`app-row ${isInspected ? "is-selected" : ""}`.trim()}
                    >
                      <button
                        type="button"
                        className="app-row-trigger"
                        onClick={() =>
                          rule
                            ? requestNav({
                                kind: "rule",
                                ruleId: rule.id,
                              })
                            : handleConfigureNew({
                                key: entry.key,
                                displayName: entry.displayName,
                                exeName: entry.exeName,
                                company: entry.company,
                                category: entry.category,
                                packageFamily: entry.packageFamily,
                                identity: entry.identity,
                              })
                        }
                      >
                        <AppIcon
                          profileId={rule?.id}
                          appKey={rule?.key ?? entry.key}
                          name={entry.displayName}
                          category={entry.category}
                          size={32}
                        />
                        <div className="app-row-copy">
                          <div className="app-row-title-line">
                            <span className="app-row-name">{entry.displayName}</span>
                            {rule?.enabled ? (
                              <StatusPill tone="accent">Sharing enabled</StatusPill>
                            ) : rule ? (
                              <StatusPill tone="muted">Sharing disabled</StatusPill>
                            ) : entry.identity === "basenameOnly" ? (
                              <StatusPill tone="warn">Review identity</StatusPill>
                            ) : (
                              <StatusPill tone="neutral">Detected</StatusPill>
                            )}
                          </div>
                          <span className="app-row-intent">
                            {entry.company || "Publisher unavailable"} ·{" "}
                            {entry.sourceLabel}
                          </span>
                        </div>
                      </button>

                      <div className="app-row-meta">
                        <Button
                          variant={rule ? "ghost" : "secondary"}
                          size="sm"
                          onClick={() =>
                            rule
                              ? requestNav({ kind: "rule", ruleId: rule.id })
                              : handleConfigureNew({
                                  key: entry.key,
                                  displayName: entry.displayName,
                                  exeName: entry.exeName,
                                  company: entry.company,
                                  category: entry.category,
                                  packageFamily: entry.packageFamily,
                                  identity: entry.identity,
                                })
                          }
                        >
                          {rule ? "Inspect" : "Configure"}
                        </Button>
                      </div>
                    </li>
                  );
                })}
              </ul>
            )
          ) : null}

          {tab === "configured" ? (
            sortedConfigured.length === 0 ? (
              <EmptyState
                icon="apps"
                title="No configured rules match"
                body="Adjust your search or filters, or create a custom application rule."
              />
            ) : (
              <ul className="app-list">
                {sortedConfigured.map((rule, index) => {
                  const isRunning =
                    rule.running ||
                    runningApps.some((r) => r.key === rule.key || r.profileId === rule.id);
                  const isSelectedForPreview = trace.selectedRule?.id === rule.id;
                  const isInspected = selectedRuleId === rule.id;

                  return (
                    <li
                      key={rule.id}
                      className={`app-row ${isInspected ? "is-selected" : ""}`.trim()}
                    >
                      <button
                        type="button"
                        className="app-row-trigger"
                        onClick={() =>
                          requestNav({
                            kind: "rule",
                            ruleId: rule.id,
                          })
                        }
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
                              <StatusPill tone="accent" dot>
                                {isLiveTransport ? "Active · Live" : "Selected"}
                              </StatusPill>
                            ) : rule.enabled ? (
                              <StatusPill tone="accent">Sharing enabled</StatusPill>
                            ) : (
                              <StatusPill tone="muted">Sharing disabled</StatusPill>
                            )}
                          </div>
                          <span className="app-row-intent">
                            {isRunning ? "Running" : "Idle"}
                          </span>
                        </div>
                      </button>

                      <div className="app-row-meta">
                        <IconButton
                          icon="chevronUp"
                          label={`Move ${rule.displayName} up`}
                          disabled={index === 0 || movingRuleId !== null}
                          onClick={() => void handleMovePriority(rule.id, "up")}
                        />
                        <IconButton
                          icon="chevronDown"
                          label={`Move ${rule.displayName} down`}
                          disabled={index === sortedConfigured.length - 1 || movingRuleId !== null}
                          onClick={() => void handleMovePriority(rule.id, "down")}
                        />
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => requestNav({ kind: "rule", ruleId: rule.id })}
                        >
                          Edit
                        </Button>
                      </div>
                    </li>
                  );
                })}
              </ul>
            )
          ) : null}
        </section>

        {/* Desktop Split-Pane Inspector */}
        {!drawerOpen ? <DesktopInspectorSlot>{inspectorBody}</DesktopInspectorSlot> : null}

        {/* Wide/Ultrawide third column: simulated Discord appearance preview. */}
        <aside className="apps-ultrawide-preview" aria-label="Discord appearance preview rail">
          {sanitized.status === "error" ? (
            <div className="inline-alert is-danger" role="alert">
              <span>Draft preview unavailable. Raw draft text is not shown.</span>
            </div>
          ) : null}
          {previewRule ? (
            <DiscordPreviewCard
              rule={previewRule}
              connection={connection}
              elapsedMs={draftElapsedMs}
              mode={settings.selectionMode}
              neutralKey={settings.neutralArtwork.largeImage ?? "signal_neutral"}
              live={settings.discordMode === "live"}
              isDraft={isDirty || isNewRule}
            />
          ) : null}
        </aside>
      </div>

      {/* Compact Slide-Over Drawer */}
      {drawerOpen ? (
        <div
          className="drawer-backdrop"
          onClick={(e) => {
            if (e.target === e.currentTarget) {
              requestNav({ kind: "closeDrawer" });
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

function DesktopInspectorSlot({ children }: { children: React.ReactNode }) {
  return (
    <aside className="desktop-inspector-pane">
      <style>{`
        @media (max-width: 1079px) {
          .desktop-inspector-pane { display: none; }
        }
      `}</style>
      {children}
    </aside>
  );
}
