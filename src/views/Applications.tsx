// Applications: observed running apps, installed catalog, and configured
// applications. Discovery is never consent: adding or enabling an application is
// an explicit owner action and the editor never auto-enables an entry.
import { useCallback, useEffect, useMemo, useState } from "react";
import { commands, errorMessage, type UniversalAppDraft } from "../lib/bridge";
import type {
  AppIcon,
  ArtworkConfig,
  CatalogEntry,
  Category,
  DashboardState,
  DetectedApp,
  InstalledCatalogView,
  RunningApp,
  UniversalApp,
} from "../lib/types";
import type { SignalActions } from "../state/useSignal";
import { PresenceCard } from "../components/PresenceCard";
import {
  AppGlyph,
  Badge,
  Button,
  EmptyState,
  IconButton,
  Modal,
  NumberField,
  SearchInput,
  Segmented,
  Switch,
  TextField,
} from "../components/ui";
import { CustomProfileDialog } from "./Agents";
import { categoryLabel, formatClock, formatRelative } from "../lib/format";

type Tab = "running" | "installed" | "configured";
type CategoryFilter = "all" | Category;
type EditTarget =
  | { kind: "universal"; key: string; suggestedName: string }
  | { kind: "profile"; profile: DetectedApp }
  | { kind: "custom"; profileId: string };

const emptyArtwork: ArtworkConfig = {
  largeImage: null,
  largeText: null,
  smallImage: null,
  smallText: null,
};

const tabs: Array<{ value: Tab; label: string }> = [
  { value: "running", label: "Running" },
  { value: "installed", label: "Installed" },
  { value: "configured", label: "Configured" },
];

const categories: Array<{ value: CategoryFilter; label: string }> = [
  { value: "all", label: "All" },
  { value: "agent", label: "Agents" },
  { value: "development", label: "Development" },
  { value: "creative", label: "Creative" },
  { value: "browser", label: "Browsers" },
  { value: "other", label: "Other" },
];

export function Applications({
  state,
  actions,
  initialSelectedId,
}: {
  state: DashboardState;
  actions: SignalActions;
  initialSelectedId?: string;
}) {
  const [tab, setTab] = useState<Tab>(initialSelectedId ? "configured" : "running");
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<CategoryFilter>("all");
  const [catalog, setCatalog] = useState<InstalledCatalogView | null>(null);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [editing, setEditing] = useState<EditTarget | null>(null);
  const [customOpen, setCustomOpen] = useState(false);
  const [customEditing, setCustomEditing] = useState<string | null>(null);

  useEffect(() => {
    if (!initialSelectedId) return;
    const profile = state.detected.find((item) => item.profileId === initialSelectedId);
    if (profile) setEditing({ kind: "profile", profile });
  }, [initialSelectedId, state.detected]);

  const loadCatalog = useCallback(
    async (force: boolean) => {
      setCatalogLoading(true);
      setCatalogError(null);
      try {
        const next = await commands.listInstalledApps(force);
        setCatalog(next);
        if (next.error) setCatalogError(next.error);
      } catch (error) {
        setCatalogError(errorMessage(error));
      } finally {
        setCatalogLoading(false);
      }
    },
    [],
  );

  useEffect(() => {
    if (tab === "installed" && !catalog && !catalogLoading) void loadCatalog(false);
  }, [tab, catalog, catalogLoading, loadCatalog]);

  const search = query.trim().toLowerCase();
  const matches = useCallback(
    (name: string, extra: string[] = []) => {
      if (!search) return true;
      return [name, ...extra].some((value) => value.toLowerCase().includes(search));
    },
    [search],
  );

  const running = useMemo(
    () =>
      state.running.filter(
        (app) =>
          (category === "all" || app.category === category) &&
          matches(app.displayName, [app.exeName]),
      ),
    [state.running, category, matches],
  );

  const installed = useMemo(
    () =>
      (catalog?.entries ?? []).filter((entry) =>
        matches(entry.displayName, [entry.exeName, entry.company]),
      ),
    [catalog, matches],
  );

  const configured = useMemo(
    () =>
      state.detected.filter(
        (app) =>
          (category === "all" || app.category === category) &&
          matches(app.displayName, [app.integration]),
      ),
    [state.detected, category, matches],
  );

  const configuredKeys = new Set(state.config.universalApps.map((app) => app.key));
  const customProfile = customEditing
    ? state.config.customProfiles.find((profile) => profile.id === customEditing) ?? null
    : null;

  const openUniversal = (key: string, suggestedName: string) =>
    setEditing({ kind: "universal", key, suggestedName });

  const editRow = (app: DetectedApp) => {
    const universal = app.appKey
      ? state.config.universalApps.find((item) => item.key === app.appKey)
      : undefined;
    if (app.source === "universal" && universal) {
      setEditing({ kind: "universal", key: universal.key, suggestedName: app.displayName });
    } else if (app.source === "custom") {
      setCustomEditing(app.profileId);
      setCustomOpen(true);
    } else {
      setEditing({ kind: "profile", profile: app });
    }
  };

  return (
    <div className="applications view-enter">
      <div className="apps-toolbar">
        <div className="apps-toolbar-left">
          <Segmented
            label="Application view"
            value={tab}
            options={tabs}
            onChange={(next) => setTab(next)}
          />
          <SearchInput
            label="Search applications"
            value={query}
            onChange={setQuery}
            placeholder="Search applications"
          />
          {tab !== "installed" ? (
            <label className="apps-filter">
              <span className="sr-only">Filter by category</span>
              <select
                value={category}
                onChange={(event) => setCategory(event.target.value as CategoryFilter)}
              >
                {categories.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </label>
          ) : null}
        </div>
        <div className="apps-toolbar-right">
          {tab === "installed" ? (
            <Button
              variant="secondary"
              size="sm"
              icon="refresh"
              onClick={() => void loadCatalog(true)}
              disabled={catalogLoading}
              ariaBusy={catalogLoading}
            >
              {catalogLoading ? "Scanning…" : "Rescan"}
            </Button>
          ) : null}
          <Button variant="secondary" size="sm" icon="plus" onClick={() => {
            setCustomEditing(null);
            setCustomOpen(true);
          }}>
            Custom rule
          </Button>
        </div>
      </div>

      {tab === "running" ? (
        <RunningList
          apps={running}
          state={state}
          onAdd={(app) => openUniversal(app.key, app.displayName)}
          onEdit={(app) => {
            if (app.profileId) {
              const profile = state.detected.find((item) => item.profileId === app.profileId);
              if (profile) editRow(profile);
            }
          }}
          onPin={(app) => void actions.pin(app.profileId)}
          disabled={!state.config.discovery.showRunningApps}
        />
      ) : null}

      {tab === "installed" ? (
        <InstalledList
          entries={installed}
          catalog={catalog}
          loading={catalogLoading}
          error={catalogError}
          configuredKeys={configuredKeys}
          onConfigure={(entry) => openUniversal(entry.key, entry.displayName)}
          onEdit={(entry) => openUniversal(entry.key, entry.displayName)}
          onRetry={() => void loadCatalog(true)}
        />
      ) : null}

      {tab === "configured" ? (
        <ConfiguredList
          apps={configured}
          state={state}
          actions={actions}
          onEdit={editRow}
          onCustom={(profileId) => {
            setCustomEditing(profileId);
            setCustomOpen(true);
          }}
          onAddCustom={() => {
            setCustomEditing(null);
            setCustomOpen(true);
          }}
        />
      ) : null}

      <UniversalEditor
        open={editing?.kind === "universal"}
        state={state}
        actions={actions}
        target={editing?.kind === "universal" ? editing : null}
        onClose={() => setEditing(null)}
      />

      <ProfileEditor
        open={editing?.kind === "profile"}
        state={state}
        actions={actions}
        profile={editing?.kind === "profile" ? editing.profile : null}
        onClose={() => setEditing(null)}
      />

      <CustomProfileDialog
        open={customOpen}
        initial={customProfile}
        onClose={() => {
          setCustomOpen(false);
          setCustomEditing(null);
        }}
        onSave={async (profile, editingExisting) => {
          const result = await actions.saveCustom(profile as unknown as Record<string, unknown>, editingExisting);
          return Boolean(result);
        }}
        onDelete={async (id) => {
          const result = await actions.deleteCustom(id);
          return Boolean(result);
        }}
      />

      <p className="apps-foot">
        Local icons are shown in this window only. Discord artwork comes from
        authorized asset keys and is never uploaded by SIGNAL.
      </p>
      <span className="sr-only" role="status">
        {catalogLoading ? "Scanning installed applications" : ""}
      </span>
    </div>
  );
}

function RunningList({
  apps,
  state,
  disabled,
  onAdd,
  onEdit,
  onPin,
}: {
  apps: RunningApp[];
  state: DashboardState;
  disabled: boolean;
  onAdd: (app: RunningApp) => void;
  onEdit: (app: RunningApp) => void;
  onPin: (app: RunningApp) => void;
}) {
  if (disabled) {
    return (
      <EmptyState
        icon="shield"
        title="Running application list is off"
        body="Turn on Running applications in Settings → Detection to see user-facing windows here. Detection stays local."
      />
    );
  }
  if (apps.length === 0) {
    return (
      <EmptyState
        icon="apps"
        title="No visible applications"
        body="Open an application with a window. SIGNAL lists user-facing applications only and never reads window titles."
      />
    );
  }
  return (
    <ul className="app-list" aria-label="Running applications">
      {apps.map((app) => {
        const configured = app.configured;
        return (
          <li key={app.key} className={`app-row ${app.foreground ? "is-foreground" : ""}`.trim()}>
            <AppIconView
              appKey={app.key}
              name={app.displayName}
              category={app.category}
              profileId={app.profileId ?? undefined}
              size={32}
            />
            <div className="app-row-main">
              <div className="app-row-name">
                <span>{app.displayName}</span>
                {app.foreground ? <Badge tone="accent">Foreground</Badge> : null}
                {configured ? (
                  <Badge tone={app.enabled ? "accent" : "outline"}>
                    {app.enabled ? "Shared" : "Configured · off"}
                  </Badge>
                ) : (
                  <Badge tone="outline">Not shared</Badge>
                )}
              </div>
              <div className="app-row-meta">
                <span className="mono">{app.exeName}</span>
                <span>·</span>
                <span>
                  {app.windowCount} {app.windowCount === 1 ? "window" : "windows"}
                </span>
                <span>·</span>
                <span>
                  {app.processCount} {app.processCount === 1 ? "process" : "processes"}
                </span>
                {app.sessionStartMs ? (
                  <>
                    <span>·</span>
                    <span>{formatClock(Date.now() - app.sessionStartMs)}</span>
                  </>
                ) : null}
                {!app.configured && app.identity === "basenameOnly" ? (
                  <Badge tone="warn" title="Identity is based on the executable name only">
                    Review identity
                  </Badge>
                ) : null}
              </div>
            </div>
            <div className="app-row-actions">
              {configured ? (
                <>
                  <IconButton
                    icon="pin"
                    label={`Pin ${app.displayName}`}
                    active={state.selection.pinnedProfileId === app.profileId}
                    disabled={!app.profileId || !app.enabled}
                    onClick={() => onPin(app)}
                  />
                  <Button variant="ghost" size="sm" icon="edit" onClick={() => onEdit(app)}>
                    Edit
                  </Button>
                </>
              ) : (
                <Button variant="secondary" size="sm" icon="plus" onClick={() => onAdd(app)}>
                  Add
                </Button>
              )}
            </div>
          </li>
        );
      })}
    </ul>
  );
}

function InstalledList({
  entries,
  catalog,
  loading,
  error,
  configuredKeys,
  onConfigure,
  onEdit,
  onRetry,
}: {
  entries: CatalogEntry[];
  catalog: InstalledCatalogView | null;
  loading: boolean;
  error: string | null;
  configuredKeys: Set<string>;
  onConfigure: (entry: CatalogEntry) => void;
  onEdit: (entry: CatalogEntry) => void;
  onRetry: () => void;
}) {
  if (loading && !catalog) {
    return (
      <div className="apps-loading" role="status">
        <span className="skeleton skeleton-line" />
        {[0, 1, 2].map((index) => (
          <div key={index} className="skeleton skeleton-row" />
        ))}
        <p>Reading Start Menu shortcuts and per-user registrations locally…</p>
      </div>
    );
  }
  if (error && !catalog) {
    return (
      <EmptyState
        icon="alert"
        title="Installed applications could not be read"
        body={error}
        action={<Button variant="secondary" size="sm" icon="refresh" onClick={onRetry}>Try again</Button>}
      />
    );
  }
  if (entries.length === 0) {
    return (
      <EmptyState
        icon="search"
        title="No installed applications match"
        body="Try a different search. The catalog is best-effort and shows only entries with a resolvable executable."
      />
    );
  }
  return (
    <div className="app-list-wrap">
      {catalog?.partial ? (
        <div className="notice-banner apps-partial" role="status">
          <span className="notice-dot" aria-hidden="true" />
          <span className="notice-copy">
            The scan was bounded or some sources were unreadable. Results are
            incomplete, not wrong.
          </span>
          <Button variant="ghost" size="sm" onClick={onRetry}>Rescan</Button>
        </div>
      ) : null}
      <ul className="app-list" aria-label="Installed applications">
        {entries.map((entry) => {
          const configured = configuredKeys.has(entry.key);
          return (
            <li key={entry.key} className="app-row">
              <AppIconView
                appKey={entry.key}
                name={entry.displayName}
                category="other"
                size={32}
              />
              <div className="app-row-main">
                <div className="app-row-name">
                  <span>{entry.displayName}</span>
                  {configured ? <Badge tone="accent">Configured</Badge> : null}
                  {entry.packageFamily ? <Badge tone="outline">Packaged</Badge> : null}
                </div>
                <div className="app-row-meta">
                  <span className="mono">{entry.exeName}</span>
                  {entry.company ? (
                    <>
                      <span>·</span>
                      <span>{entry.company}</span>
                    </>
                  ) : null}
                  <span>·</span>
                  <span>{entry.source === "startMenu" ? "Start Menu" : "Registration"}</span>
                </div>
              </div>
              <div className="app-row-actions">
                <Button
                  variant={configured ? "ghost" : "secondary"}
                  size="sm"
                  icon={configured ? "edit" : "plus"}
                  onClick={() => (configured ? onEdit(entry) : onConfigure(entry))}
                >
                  {configured ? "Edit" : "Configure"}
                </Button>
              </div>
            </li>
          );
        })}
      </ul>
      <p className="apps-scan-meta">
        {catalog
          ? `${catalog.entries.length} entries · scanned ${formatRelative(catalog.scannedAtMs)} · ${catalog.skipped} skipped`
          : ""}
      </p>
    </div>
  );
}

function ConfiguredList({
  apps,
  state,
  actions,
  onEdit,
  onCustom,
  onAddCustom,
}: {
  apps: DetectedApp[];
  state: DashboardState;
  actions: SignalActions;
  onEdit: (app: DetectedApp) => void;
  onCustom: (profileId: string) => void;
  onAddCustom: () => void;
}) {
  if (apps.length === 0) {
    return (
      <EmptyState
        icon="apps"
        title="Nothing configured matches"
        body="Add an application from Running or Installed, or create a process rule for a tool SIGNAL does not recognize."
        action={<Button variant="secondary" size="sm" icon="plus" onClick={onAddCustom}>New custom rule</Button>}
      />
    );
  }
  return (
    <ul className="app-list" aria-label="Configured applications">
      {apps.map((app) => {
        const isUniversal = app.source === "universal";
        const isCustom = app.source === "custom";
        const pinned = state.selection.pinnedProfileId === app.profileId;
        return (
          <li key={app.profileId} className={`app-row ${app.running ? "" : "is-idle"}`.trim()}>
            <AppIconView
              appKey={app.appKey ?? undefined}
              name={app.displayName}
              category={app.category}
              profileId={app.profileId}
              size={32}
            />
            <div className="app-row-main">
              <div className="app-row-name">
                <span>{app.displayName}</span>
                <Badge tone={app.running ? "accent" : "outline"}>
                  {app.running ? (app.foreground ? "Running · foreground" : "Running") : "Not running"}
                </Badge>
                {isUniversal ? <Badge tone="neutral">Added</Badge> : null}
                {isCustom ? <Badge tone="neutral">Custom</Badge> : null}
                {pinned ? <Badge tone="accent">Pinned</Badge> : null}
              </div>
              <div className="app-row-meta">
                <span>{app.activityLabel}</span>
                <span>·</span>
                <span>Priority {app.priority}</span>
                {app.sessionStartMs ? (
                  <>
                    <span>·</span>
                    <span>{formatClock(Date.now() - app.sessionStartMs)}</span>
                  </>
                ) : null}
              </div>
            </div>
            <div className="app-row-actions">
              <Switch
                checked={app.enabled}
                label={`Share ${app.displayName}`}
                onChange={(enabled) => void actions.setEnabled(app.profileId, enabled)}
              />
              <IconButton
                icon="pin"
                label={`${pinned ? "Unpin" : "Pin"} ${app.displayName}`}
                active={pinned}
                disabled={!app.enabled || !app.running}
                onClick={() => void actions.pin(pinned ? null : app.profileId)}
              />
              <Button
                variant="ghost"
                size="sm"
                icon="edit"
                onClick={() => (isCustom ? onCustom(app.profileId) : onEdit(app))}
              >
                Edit
              </Button>
            </div>
          </li>
        );
      })}
    </ul>
  );
}

function UniversalEditor({
  open,
  state,
  actions,
  target,
  onClose,
}: {
  open: boolean;
  state: DashboardState;
  actions: SignalActions;
  target: { key: string; suggestedName: string } | null;
  onClose: () => void;
}) {
  const existing = target
    ? state.config.universalApps.find((app) => app.key === target.key)
    : undefined;
  const observation = target
    ? state.running.find((app) => app.key === target.key)
    : undefined;
  const [draft, setDraft] = useState<UniversalEditorDraft>(() =>
    draftFrom(existing, target?.suggestedName ?? observation?.displayName ?? "Application"),
  );
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);

  useEffect(() => {
    if (!open) return;
    setDraft(draftFrom(existing, target?.suggestedName ?? observation?.displayName ?? "Application"));
    setError(null);
    setBusy(false);
    setConfirmRemove(false);
  }, [open, existing, observation, target]);

  if (!open || !target) return null;

  const validate = (): string | null => {
    if (!draft.displayName.trim()) return "Enter a display name.";
    if (draft.displayName.trim().length > 64) return "Use 64 characters or fewer.";
    if (!draft.activityLabel.trim()) return "Enter an activity label.";
    if (draft.details.length > 128 || draft.state.length > 128) {
      return "Details and state must be at most 128 characters.";
    }
    if (draft.priority < 0 || draft.priority > 1000) return "Priority must be 0-1000.";
    if (draft.discordAppId && !/^\d{17,20}$/.test(draft.discordAppId)) {
      return "A Discord application ID must be 17-20 digits.";
    }
    return null;
  };

  const save = async () => {
    const problem = validate();
    if (problem) {
      setError(problem);
      return;
    }
    setBusy(true);
    const payload: UniversalAppDraft = {
      key: target.key,
      displayName: draft.displayName.trim(),
      category: draft.category,
      activityLabel: draft.activityLabel.trim(),
      priority: draft.priority,
      details: draft.details.trim() || null,
      state: draft.state.trim() || null,
      showSessionTimer: draft.showSessionTimer,
      artwork: draft.artwork,
      enabled: draft.enabled,
      discordAppId: draft.discordAppId.trim() || null,
    };
    const result = await actions.saveUniversal(payload, Boolean(existing));
    setBusy(false);
    if (result) onClose();
  };

  const remove = async () => {
    if (!existing) return;
    setBusy(true);
    const result = await actions.deleteUniversal(existing.key);
    setBusy(false);
    if (result) onClose();
  };

  const previewDetails = expand(draft.details, draft.displayName, draft.activityLabel);
  const previewState = expand(draft.state, draft.displayName, draft.activityLabel);

  return (
    <Modal
      open={open}
      title={existing ? "Edit application" : "Add application"}
      description="Approval is local and explicit. SIGNAL publishes only while this application is enabled and running."
      onClose={onClose}
      width={720}
      footer={
        <div className="editor-actions">
          {existing ? (
            confirmRemove ? (
              <div className="editor-confirm">
                <span>Remove this application and its settings?</span>
                <Button variant="ghost" size="sm" onClick={() => setConfirmRemove(false)}>Cancel</Button>
                <Button variant="danger" size="sm" icon="trash" onClick={() => void remove()} disabled={busy}>
                  Remove
                </Button>
              </div>
            ) : (
              <Button variant="ghost" size="sm" icon="trash" onClick={() => setConfirmRemove(true)}>
                Remove
              </Button>
            )
          ) : (
            <span />
          )}
          <div className="editor-actions-right">
            <Button variant="ghost" size="sm" onClick={onClose}>Cancel</Button>
            <Button variant="primary" size="sm" icon="check" onClick={() => void save()} disabled={busy} ariaBusy={busy}>
              {busy ? "Saving…" : existing ? "Save changes" : "Add application"}
            </Button>
          </div>
        </div>
      }
    >
      <div className="editor-grid">
        <div className="editor-form">
          {error ? (
            <div className="notice-banner is-bad" role="alert">
              <span className="notice-copy">{error}</span>
            </div>
          ) : null}
          <div className="field-row">
            <TextField
              id="universal-name"
              label="Display name"
              value={draft.displayName}
              maxLength={64}
              onChange={(value) => setDraft((current) => ({ ...current, displayName: value }))}
              hint="Shown in SIGNAL and as the activity title."
            />
            <TextField
              id="universal-label"
              label="Activity label"
              value={draft.activityLabel}
              maxLength={64}
              onChange={(value) => setDraft((current) => ({ ...current, activityLabel: value }))}
              hint="Examples: AI coding agent, Product design."
            />
          </div>
          <div className="field-row">
            <label className="field">
              <span className="field-label">Category</span>
              <select
                value={draft.category}
                onChange={(event) =>
                  setDraft((current) => ({ ...current, category: event.target.value as Category }))
                }
              >
                {(["agent", "development", "creative", "browser", "other"] as Category[]).map(
                  (value) => (
                    <option key={value} value={value}>{categoryLabel(value)}</option>
                  ),
                )}
              </select>
            </label>
            <NumberField
              id="universal-priority"
              label="Priority"
              value={draft.priority}
              min={0}
              max={1000}
              onCommit={(value) => setDraft((current) => ({ ...current, priority: value }))}
              hint="Higher wins when several applications are running."
            />
          </div>
          <TextField
            id="universal-details"
            label="Details line (optional)"
            value={draft.details}
            maxLength={128}
            onChange={(value) => setDraft((current) => ({ ...current, details: value }))}
            hint="Tokens: {app}, {activity}. Paths and prompts are not available."
          />
          <TextField
            id="universal-state"
            label="State line (optional)"
            value={draft.state}
            maxLength={128}
            onChange={(value) => setDraft((current) => ({ ...current, state: value }))}
            hint="Single line. Unsupported tokens are rejected before saving."
          />
          <div className="editor-switches">
            <Switch
              checked={draft.enabled}
              label="Share this application"
              onChange={(enabled) => setDraft((current) => ({ ...current, enabled }))}
            />
            <span className="editor-switch-note">
              {draft.enabled
                ? "Enabled. SIGNAL may select it while it is running."
                : "Off. The application stays configured but is never published."}
            </span>
          </div>
          <Switch
            checked={draft.showSessionTimer}
            label="Include session timer"
            onChange={(showTimer) => setDraft((current) => ({ ...current, showSessionTimer: showTimer }))}
          />
          <details className="editor-advanced">
            <summary>Artwork and identity</summary>
            <p className="editor-hint">
              These are Discord asset keys uploaded to your own Discord application.
              The locally extracted Windows icon is only shown in this window.
            </p>
            <div className="field-row">
              <TextField
                id="universal-large"
                label="Large image key"
                value={draft.artwork.largeImage ?? ""}
                maxLength={64}
                onChange={(value) =>
                  setDraft((current) => ({
                    ...current,
                    artwork: { ...current.artwork, largeImage: value.trim() || null },
                  }))
                }
              />
              <TextField
                id="universal-large-text"
                label="Large image text"
                value={draft.artwork.largeText ?? ""}
                maxLength={128}
                onChange={(value) =>
                  setDraft((current) => ({
                    ...current,
                    artwork: { ...current.artwork, largeText: value.trim() || null },
                  }))
                }
              />
            </div>
            <div className="field-row">
              <TextField
                id="universal-small"
                label="Small image key"
                value={draft.artwork.smallImage ?? ""}
                maxLength={64}
                onChange={(value) =>
                  setDraft((current) => ({
                    ...current,
                    artwork: { ...current.artwork, smallImage: value.trim() || null },
                  }))
                }
              />
              <TextField
                id="universal-small-text"
                label="Small image text"
                value={draft.artwork.smallText ?? ""}
                maxLength={128}
                onChange={(value) =>
                  setDraft((current) => ({
                    ...current,
                    artwork: { ...current.artwork, smallText: value.trim() || null },
                  }))
                }
              />
            </div>
            <TextField
              id="universal-app-id"
              label="Discord application ID (optional)"
              value={draft.discordAppId}
              maxLength={20}
              mono
              onChange={(value) =>
                setDraft((current) => ({ ...current, discordAppId: value.replace(/\D/g, "") }))
              }
              hint="Overrides the shared SIGNAL application. Public ID only, never a token."
            />
            <dl className="identity-facts">
              <div>
                <dt>Local identity</dt>
                <dd className="mono">{target.key}</dd>
              </div>
              <div>
                <dt>Detection</dt>
                <dd>
                  {existing?.packageFamily
                    ? "Verified package family"
                    : existing?.company
                      ? "Executable + publisher metadata"
                      : "Executable name"}
                </dd>
              </div>
            </dl>
          </details>
        </div>
        <div className="editor-preview">
          <span className="editor-preview-label">Preview · not sent to Discord</span>
          <PresenceCard
            presence={null}
            connection={{ ...state.connection, mode: "mock", state: "mockReady" }}
            compact
            override={{
              details: previewDetails || draft.activityLabel,
              state: previewState,
              showTimer: draft.showSessionTimer,
              artwork: draft.artwork,
              displayName: draft.displayName,
              title: draft.displayName,
              category: draft.category,
            }}
          />
          <p className="editor-preview-note">
            The timer starts when the application session starts. SIGNAL does not
            read files, prompts, or window titles for this tier.
          </p>
        </div>
      </div>
    </Modal>
  );
}

interface UniversalEditorDraft {
  displayName: string;
  category: Category;
  activityLabel: string;
  priority: number;
  details: string;
  state: string;
  showSessionTimer: boolean;
  artwork: ArtworkConfig;
  enabled: boolean;
  discordAppId: string;
}

function draftFrom(app: UniversalApp | undefined, fallbackName: string): UniversalEditorDraft {
  return {
    displayName: app?.displayName ?? fallbackName,
    category: app?.category ?? "other",
    activityLabel: app?.activityLabel ?? "In use",
    priority: app?.priority ?? 10,
    details: app?.details ?? "",
    state: app?.state ?? "",
    showSessionTimer: app?.showSessionTimer ?? true,
    artwork: app?.artwork ?? emptyArtwork,
    enabled: app?.enabled ?? false,
    discordAppId: app?.discordAppId ?? "",
  };
}

function ProfileEditor({
  open,
  state,
  actions,
  profile,
  onClose,
}: {
  open: boolean;
  state: DashboardState;
  actions: SignalActions;
  profile: DetectedApp | null;
  onClose: () => void;
}) {
  const override = profile
    ? state.config.profileOverrides[profile.profileId] ?? {
        enabled: null,
        priority: null,
        discordAppId: null,
        details: null,
        state: null,
        showSessionTimer: null,
        artwork: emptyArtwork,
        bridgeEnabled: false,
      }
    : null;
  const [enabled, setEnabled] = useState(profile?.enabled ?? true);
  const [priority, setPriority] = useState(profile?.priority ?? 50);
  const [details, setDetails] = useState(override?.details ?? "");
  const [activityState, setActivityState] = useState(override?.state ?? "");
  const [showTimer, setShowTimer] = useState(override?.showSessionTimer ?? true);
  const [artwork, setArtwork] = useState<ArtworkConfig>(override?.artwork ?? emptyArtwork);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);
  const overrideKey = JSON.stringify(override);

  useEffect(() => {
    if (!open || !profile) return;
    setEnabled(profile.enabled);
    setPriority(profile.priority);
    setDetails(override?.details ?? "");
    setActivityState(override?.state ?? "");
    setShowTimer(override?.showSessionTimer ?? true);
    setArtwork(override?.artwork ?? emptyArtwork);
    setError(null);
    setBusy(false);
    setConfirmReset(false);
    // The draft must reset only when the editor opens or the persisted override
    // changes, not on every keystroke. `override` is re-created each render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, profile?.profileId, overrideKey]);

  if (!open || !profile) return null;

  const save = async () => {
    if (details.length > 128 || activityState.length > 128) {
      setError("Details and state must be at most 128 characters.");
      return;
    }
    setBusy(true);
    const next = structuredClone(state.config);
    next.profileOverrides[profile.profileId] = {
      ...(next.profileOverrides[profile.profileId] ?? {
        enabled: null,
        priority: null,
        discordAppId: null,
        details: null,
        state: null,
        showSessionTimer: null,
        artwork: emptyArtwork,
        bridgeEnabled: false,
      }),
      enabled,
      priority,
      details: details.trim() || null,
      state: activityState.trim() || null,
      showSessionTimer: showTimer,
      artwork,
      artworkConfigured: true,
    };
    const result = await actions.saveConfig(next, "Application updated");
    setBusy(false);
    if (result) onClose();
  };

  const previewDetails = expand(details, profile.displayName, profile.activityLabel);
  const previewState = expand(activityState, profile.displayName, profile.activityLabel);

  const resetToDefaults = async () => {
    setBusy(true);
    const next = structuredClone(state.config);
    delete next.profileOverrides[profile.profileId];
    const result = await actions.saveConfig(next, "Application reset to defaults");
    setBusy(false);
    if (result) onClose();
  };

  return (
    <Modal
      open={open}
      title={profile.displayName}
      description="Built-in profile. Detection and identity are fixed; presence text and behavior are yours."
      onClose={onClose}
      width={680}
      footer={
        <div className="editor-actions">
          {confirmReset ? (
            <div className="editor-confirm">
              <span>Reset text, artwork, priority and enabled state?</span>
              <Button variant="ghost" size="sm" onClick={() => setConfirmReset(false)}>Cancel</Button>
              <Button variant="secondary" size="sm" icon="refresh" onClick={() => void resetToDefaults()} disabled={busy}>
                Reset
              </Button>
            </div>
          ) : (
            <Button variant="ghost" size="sm" icon="refresh" onClick={() => setConfirmReset(true)}>
              Reset to defaults
            </Button>
          )}
          <div className="editor-actions-right">
            <Button variant="ghost" size="sm" onClick={onClose}>Cancel</Button>
            <Button variant="primary" size="sm" icon="check" onClick={() => void save()} disabled={busy} ariaBusy={busy}>
              {busy ? "Saving…" : "Save changes"}
            </Button>
          </div>
        </div>
      }
    >
      <div className="editor-grid">
        <div className="editor-form">
          {error ? (
            <div className="notice-banner is-bad" role="alert">
              <span className="notice-copy">{error}</span>
            </div>
          ) : null}
          <div className="editor-switches">
            <Switch checked={enabled} label="Enable application" onChange={setEnabled} />
            <span className="editor-switch-note">
              {profile.running ? "Running now." : "Not running right now."}
            </span>
          </div>
          <NumberField
            id="profile-priority"
            label="Priority"
            value={priority}
            min={0}
            max={1000}
            onCommit={setPriority}
          />
          <TextField
            id="profile-details"
            label="Details line"
            value={details}
            maxLength={128}
            onChange={setDetails}
            hint="Tokens: {app}, {activity}, {model}, {reasoning}. Leave empty for the default."
          />
          <TextField
            id="profile-state"
            label="State line"
            value={activityState}
            maxLength={128}
            onChange={setActivityState}
            hint="Single line; privacy filtering runs after expansion."
          />
          <Switch checked={showTimer} label="Include session timer" onChange={setShowTimer} />
          <details className="editor-advanced">
            <summary>Artwork</summary>
            <p className="editor-hint">
              Discord asset keys only. The local Windows icon is not uploaded.
            </p>
            <div className="field-row">
              <TextField
                id="profile-large"
                label="Large image key"
                value={artwork.largeImage ?? ""}
                maxLength={64}
                onChange={(value) => setArtwork((current) => ({ ...current, largeImage: value.trim() || null }))}
              />
              <TextField
                id="profile-large-text"
                label="Large image text"
                value={artwork.largeText ?? ""}
                maxLength={128}
                onChange={(value) => setArtwork((current) => ({ ...current, largeText: value.trim() || null }))}
              />
            </div>
            <div className="field-row">
              <TextField
                id="profile-small"
                label="Small image key"
                value={artwork.smallImage ?? ""}
                maxLength={64}
                onChange={(value) => setArtwork((current) => ({ ...current, smallImage: value.trim() || null }))}
              />
              <TextField
                id="profile-small-text"
                label="Small image text"
                value={artwork.smallText ?? ""}
                maxLength={128}
                onChange={(value) => setArtwork((current) => ({ ...current, smallText: value.trim() || null }))}
              />
            </div>
          </details>
          <dl className="identity-facts">
            <div>
              <dt>Identity</dt>
              <dd>{profile.profileId}</dd>
            </div>
            <div>
              <dt>Capability</dt>
              <dd>{profile.capability}</dd>
            </div>
          </dl>
        </div>
        <div className="editor-preview">
          <span className="editor-preview-label">Preview · not sent to Discord</span>
          <PresenceCard
            presence={null}
            connection={{ ...state.connection, mode: "mock", state: "mockReady" }}
            compact
            override={{
              details: previewDetails || profile.activityLabel,
              state: previewState,
              showTimer,
              artwork,
              displayName: profile.displayName,
              title: profile.displayName,
              category: profile.category,
            }}
          />
        </div>
      </div>
    </Modal>
  );
}

function expand(template: string, app: string, activity: string): string {
  const expanded = template
    .replaceAll("{app}", app)
    .replaceAll("{activity}", activity)
    .replace(/\{[a-zA-Z]+\}/g, "");
  return redactPreview(expanded);
}

/** Defensive preview redaction. The backend redacts again before publication;
 * the editor must not display a path merely because it is still a draft. */
function redactPreview(text: string): string {
  return text
    .replace(/"[A-Za-z]:\\[^"]*"/g, "[path]")
    .replace(/\b[A-Za-z]:\\[^\s"']+/g, "[path]")
    .replace(/\\\\[^\s"']+/g, "[path]")
    .replace(/\b(?:mfa|ot|discord)[._-][A-Za-z0-9_-]{8,}\b/gi, "[redacted]");
}

const iconCache = new Map<string, string | null>();

export function AppIconView({
  appKey,
  name,
  category,
  profileId,
  size = 32,
}: {
  appKey?: string;
  name: string;
  category: Category;
  profileId?: string;
  size?: number;
}) {
  const [icon, setIcon] = useState<string | null>(
    appKey ? iconCache.get(appKey) ?? null : null,
  );

  useEffect(() => {
    if (!appKey) return;
    if (iconCache.has(appKey)) {
      setIcon(iconCache.get(appKey) ?? null);
      return;
    }
    let cancelled = false;
    void commands
      .getAppIcon(appKey)
      .then((payload: AppIcon) => {
        const url = payload.dataUrl;
        iconCache.set(appKey, url);
        if (!cancelled) setIcon(url);
      })
      .catch(() => {
        iconCache.set(appKey, null);
        if (!cancelled) setIcon(null);
      });
    return () => {
      cancelled = true;
    };
  }, [appKey]);

  if (icon) {
    return (
      <img
        className="app-icon"
        src={icon}
        width={size}
        height={size}
        alt=""
        aria-hidden="true"
        draggable={false}
      />
    );
  }
  return (
    <span className="app-icon app-icon-fallback" aria-hidden="true">
      <AppGlyph name={name} category={category} profileId={profileId} size={size} />
    </span>
  );
}
