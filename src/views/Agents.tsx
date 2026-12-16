import { useEffect, useMemo, useRef, useState } from "react";
import type {
  ArtworkConfig,
  Category,
  CustomProfile,
  DashboardState,
  DetectedApp,
  PresenceSnapshot,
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
  Switch,
  SwitchField,
  TextField,
  useToast,
} from "../components/ui";
import { Icon } from "../components/Icon";
import {
  agentStateLabel,
  bridgeStatusLabel,
  categoryLabel,
  slugify,
  splitList,
} from "../lib/format";

type AgentFilter = "all" | "running";

const filters: Array<{ value: AgentFilter; label: string }> = [
  { value: "all", label: "All" },
  { value: "running", label: "Running" },
];

const emptyArtwork: ArtworkConfig = {
  largeImage: null,
  largeText: null,
  smallImage: null,
  smallText: null,
};

function artworkOr(artwork: ArtworkConfig | undefined): ArtworkConfig {
  return artwork ?? emptyArtwork;
}

function artworkHasImage(artwork: ArtworkConfig | undefined): boolean {
  return Boolean(artwork?.largeImage || artwork?.smallImage);
}

function effectiveArtwork(
  config: DashboardState["config"],
  draftArtwork: ArtworkConfig,
): ArtworkConfig {
  if (artworkHasImage(draftArtwork)) return draftArtwork;
  return artworkHasImage(config.discord.neutralArtwork)
    ? config.discord.neutralArtwork
    : emptyArtwork;
}

interface Draft {
  details: string;
  state: string;
  priority: string;
  showTimer: boolean;
  appId: string;
  artwork: ArtworkConfig;
}

function loadDraft(state: DashboardState, profileId: string): Draft {
  const over = state.config.profileOverrides[profileId];
  const custom = state.config.customProfiles.find((item) => item.id === profileId);
  const detected = state.detected.find((item) => item.profileId === profileId);
  return {
    details: over?.details ?? custom?.details ?? "",
    state: over?.state ?? custom?.state ?? "",
    priority: String(over?.priority ?? custom?.priority ?? detected?.priority ?? 50),
    showTimer: over?.showSessionTimer ?? custom?.showSessionTimer ?? true,
    appId: over?.discordAppId ?? custom?.discordAppId ?? "",
    artwork: artworkOr(over?.artwork ?? custom?.artwork),
  };
}

interface PreviewTokens {
  app: string;
  activity: string;
  model: string | null;
  reasoning: string | null;
  task: string | null;
}

function expand(template: string, tokens: PreviewTokens): string {
  return template
    .replaceAll("{app}", tokens.app)
    .replaceAll("{activity}", tokens.activity)
    .replaceAll("{model}", tokens.model ?? "")
    .replaceAll("{reasoning}", tokens.reasoning ?? "")
    .replaceAll("{task}", tokens.task ?? "")
    .replace(/\s+/g, " ")
    .trim();
}

export function Agents({
  state,
  actions,
  initialSelectedId = null,
}: {
  state: DashboardState;
  actions: SignalActions;
  initialSelectedId?: string | null;
}) {
  const notify = useToast();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<AgentFilter>("all");
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<CustomProfile | null>(null);
  const [bridgeHelpOpen, setBridgeHelpOpen] = useState(false);

  const customIds = useMemo(
    () => new Set(state.config.customProfiles.map((profile) => profile.id)),
    [state.config.customProfiles],
  );

  const profiles = useMemo(
    () =>
      [...state.detected].sort(
        (a, b) =>
          Number(b.running) - Number(a.running) ||
          b.priority - a.priority ||
          a.displayName.localeCompare(b.displayName),
      ),
    [state.detected],
  );

  const runningCount = useMemo(
    () => profiles.filter((profile) => profile.running).length,
    [profiles],
  );

  const defaultSelectedId =
    initialSelectedId ||
    state.presence?.profileId ||
    profiles.find((profile) => profile.running)?.profileId ||
    profiles[0]?.profileId ||
    "";

  const [selectedId, setSelectedId] = useState(defaultSelectedId);
  const appliedInitialId = useRef<string | null>(null);
  const selectedIdRef = useRef(selectedId);

  useEffect(() => {
    selectedIdRef.current = selectedId;
  }, [selectedId]);

  useEffect(() => {
    if (!initialSelectedId) return;
    if (appliedInitialId.current === initialSelectedId) return;
    if (state.detected.some((p) => p.profileId === initialSelectedId)) {
      appliedInitialId.current = initialSelectedId;
      setSelectedId(initialSelectedId);
      setFilter("all");
    }
  }, [initialSelectedId, state.detected]);

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return profiles.filter((app) => {
      if (filter === "running" && !app.running) return false;
      if (!needle) return true;
      return (
        app.displayName.toLowerCase().includes(needle) ||
        app.profileId.toLowerCase().includes(needle) ||
        app.integration.toLowerCase().includes(needle)
      );
    });
  }, [filter, profiles, query]);

  const app =
    profiles.find((profile) => profile.profileId === selectedId) ??
    filtered[0] ??
    profiles[0] ??
    null;

  const activeId = app?.profileId ?? "";

  const [draft, setDraft] = useState<Draft>(() => loadDraft(state, activeId));
  const [baseline, setBaseline] = useState<Draft>(() => loadDraft(state, activeId));
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);
  const detailScrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!activeId) return;
    const next = loadDraft(state, activeId);
    setDraft(next);
    setBaseline(next);
    setErrors({});
    setBridgeHelpOpen(false);
    detailScrollRef.current?.scrollTo({ top: 0 });
    // Only reload when switching profiles so live state updates do not wipe edits.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeId]);

  const openNew = () => {
    setEditing(null);
    setModalOpen(true);
  };

  const openEdit = (target: DetectedApp) => {
    const profile = state.config.customProfiles.find((item) => item.id === target.profileId);
    if (profile) {
      setEditing(profile);
      setModalOpen(true);
    }
  };

  const copy = async (text: string, label: string) => {
    try {
      await navigator.clipboard.writeText(text);
      notify("success", `${label} copied`);
    } catch {
      notify("error", "Clipboard access was denied.");
    }
  };

  const actualPresence =
    app && state.presence?.profileId === app.profileId ? state.presence : null;

  const renderEmpty = () => (
    <section className="ag-detail" aria-label="Profile settings">
      <EmptyState
        icon="apps"
        title="No application profiles"
        body="Create a custom profile to monitor any Windows executable."
        action={
          <Button variant="primary" size="sm" icon="plus" onClick={openNew}>
            Add agent
          </Button>
        }
      />
    </section>
  );

  const renderDetail = () => {
    if (!app) return renderEmpty();

    const isCustom = customIds.has(app.profileId);
    const isPinned = state.selection.pinnedProfileId === app.profileId;
    const validDisplayName = [...app.displayName.trim()].length >= 2 ? app.displayName : null;
    const appName = validDisplayName ?? app.activityLabel;
    const dynamicTitle = validDisplayName ?? undefined;
    const tokens: PreviewTokens = {
      app: appName,
      activity: app.activityLabel,
      model:
        actualPresence && state.config.privacy.showModelNames
          ? actualPresence.model
          : null,
      reasoning:
        actualPresence && state.config.privacy.showReasoning
          ? actualPresence.reasoning
          : null,
      task: null,
    };
    const configuredDetails = draft.details.trim()
      ? expand(draft.details, tokens)
      : app.activityLabel;
    const configuredState = draft.state.trim()
      ? expand(draft.state, tokens)
      : (actualPresence?.activity.state ?? "");
    const artwork = effectiveArtwork(state.config, draft.artwork);
    const effectiveAppId = draft.appId.trim() || state.config.discord.appId?.trim() || null;
    const dirty = JSON.stringify(draft) !== JSON.stringify(baseline);
    const bridgeEnabled = app.bridgeEnabled;
    const bridgeFresh = app.bridgeStatus === "fresh";
    const showDraft = dirty || !actualPresence;

    const statusDescription = !app.enabled
      ? "Turned off for Discord. Detection stays local until you switch it back on."
      : app.foreground
        ? "In focus and eligible for your Discord activity."
        : app.running
          ? "Running now and eligible when SIGNAL selects it."
          : "Standby. SIGNAL will share it when the application is running.";

    const draftPreview: PresenceSnapshot = {
      profileId: app.profileId,
      displayName: appName,
      category: app.category,
      capability: app.capability,
      activity: {
        name: dynamicTitle,
        details: configuredDetails,
        state: configuredState || undefined,
        timestamps:
          draft.showTimer && app.sessionStartMs
            ? { start: Math.floor(app.sessionStartMs / 1000) }
            : undefined,
        assets:
          artwork.largeImage || artwork.smallImage
            ? {
                largeImage: artwork.largeImage || undefined,
                largeText: artwork.largeText || undefined,
                smallImage: artwork.smallImage || undefined,
                smallText: artwork.smallText || undefined,
              }
            : undefined,
      },
      discordAppId: effectiveAppId,
      source: actualPresence?.source ?? "foreground",
      // A standby app has no process start time. Do not invent a running timer.
      sessionStartMs: app.sessionStartMs ?? 0,
      updatedAtMs: Date.now(),
      model: tokens.model,
      reasoning: tokens.reasoning,
    };

    const validate = () => {
      const next: Record<string, string> = {};
      if (configuredDetails.length > 128) {
        next.details = "Details must be 128 characters or fewer.";
      }
      if (configuredState.length > 128) {
        next.state = "State must be 128 characters or fewer.";
      }
      const parsedPriority = Number(draft.priority);
      if (!Number.isFinite(parsedPriority) || parsedPriority < 0 || parsedPriority > 1000) {
        next.priority = "Priority must be between 0 and 1000.";
      }
      if (draft.appId.trim() && !/^\d{17,20}$/.test(draft.appId.trim())) {
        next.appId = "Application ID must be 17-20 digits.";
      }
      const keys: Array<[string, string | null]> = [
        ["largeImage", draft.artwork.largeImage],
        ["smallImage", draft.artwork.smallImage],
      ];
      for (const [key, value] of keys) {
        if (value && !/^[A-Za-z0-9_.:-]{1,128}$/.test(value)) {
          next[key] = "Use letters, digits, underscore, dash, colon, or dot.";
        }
      }
      for (const key of ["largeText", "smallText"] as const) {
        if ((draft.artwork[key] ?? "").length > 128) {
          next[key] = "Artwork text must be 128 characters or fewer.";
        }
      }
      setErrors(next);
      return Object.keys(next).length === 0;
    };

    const saveProfile = async () => {
      if (!validate()) return;
      const config = structuredClone(state.config);
      const roundedPriority = Math.round(Number(draft.priority));
      const override = config.profileOverrides[app.profileId] ?? {
        enabled: null,
        priority: null,
        discordAppId: null,
        details: null,
        state: null,
        showSessionTimer: null,
        artwork: emptyArtwork,
        bridgeEnabled: app.bridgeEnabled,
      };
      const payload = {
        priority: roundedPriority,
        discordAppId: draft.appId.trim() || null,
        details: draft.details.trim() || null,
        state: draft.state.trim() || null,
        showSessionTimer: draft.showTimer,
        artwork: {
          largeImage: draft.artwork.largeImage?.trim() || null,
          largeText: draft.artwork.largeText?.trim() || null,
          smallImage: draft.artwork.smallImage?.trim() || null,
          smallText: draft.artwork.smallText?.trim() || null,
        },
      };
      const custom = config.customProfiles.find((item) => item.id === app.profileId);
      const baseline = artworkOr(override?.artwork ?? custom?.artwork);
      const artworkChanged = (["largeImage", "largeText", "smallImage", "smallText"] as const).some(
        (field) => (draft.artwork[field] ?? null) !== (baseline[field] ?? null),
      );
      const artworkConfigured =
        Boolean(override?.artworkConfigured) || artworkHasImage(draft.artwork) || artworkChanged;
      if (custom) {
        Object.assign(custom, payload);
      } else {
        config.profileOverrides[app.profileId] = { ...override, ...payload, artworkConfigured };
      }
      setSaving(true);
      try {
        const result = await actions.saveConfig(config, "Presence settings saved");
        if (result && selectedIdRef.current === app.profileId) {
          const nextBaseline: Draft = {
            ...draft,
            priority: String(roundedPriority),
            artwork: payload.artwork,
          };
          setDraft(nextBaseline);
          setBaseline(nextBaseline);
        }
      } finally {
        setSaving(false);
      }
    };

    const bridgeExample = JSON.stringify(
      {
        v: 1,
        adapter: app.profileId,
        updatedAt: Date.now(),
        model: "<verified model id>",
        reasoning: "high",
        state: "working",
        sessionId: "<opaque local session id>",
      },
      null,
      2,
    );

    return (
      <section className="ag-detail" aria-label="Profile settings">
        <div className="ag-detail-scroll" ref={detailScrollRef}>
          <header className="ag-detail-head">
            <div className="ag-detail-identity">
              <AppGlyph
                profileId={app.profileId}
                name={app.displayName}
                category={app.category}
                size={44}
              />
              <div className="ag-detail-copy">
                <div className="ag-detail-title-row">
                  <h2>{app.displayName}</h2>
                  {app.running ? (
                    <Badge tone="green">Running</Badge>
                  ) : (
                    <Badge>Standby</Badge>
                  )}
                </div>
                <p className="ag-detail-status">{statusDescription}</p>
              </div>
            </div>
            <div className="ag-detail-actions">
              <IconButton
                icon="pin"
                label={`${isPinned ? "Unpin" : "Pin"} ${app.displayName}`}
                active={isPinned}
                onClick={() => void actions.pin(isPinned ? null : app.profileId)}
              />
              {isCustom ? (
                <IconButton
                  icon="edit"
                  label={`Edit ${app.displayName}`}
                  onClick={() => openEdit(app)}
                />
              ) : null}
            </div>
          </header>

          <div className="ag-show-row">
            <div className="ag-show-copy">
              <span className="ag-row-label">Show on Discord</span>
              <p>Allows SIGNAL to use this application&apos;s activity when it is selected.</p>
            </div>
            <div className="ag-show-control">
              <span className="ag-toggle-state">{app.enabled ? "On" : "Off"}</span>
              <Switch
                checked={app.enabled}
                label={`${app.enabled ? "Disable" : "Enable"} ${app.displayName}`}
                onChange={(enabled) => void actions.setEnabled(app.profileId, enabled)}
              />
            </div>
          </div>

          <section className="ag-preview" aria-label="Presence editing preview">
            <div className="ag-preview-meta">
              <span>Presence preview</span>
              <span className="ag-preview-note">
                {state.connection.mode === "mock"
                  ? "Not sent to Discord"
                  : "Updates as you edit"}
              </span>
            </div>
            <PresenceCard
              compact
              presence={showDraft ? draftPreview : actualPresence}
              connection={state.connection}
              override={
                showDraft
                  ? {
                      details: configuredDetails,
                      state: configuredState,
                      showTimer: draft.showTimer,
                      artwork,
                      displayName: appName,
                      title: dynamicTitle,
                      profileId: app.profileId,
                      category: app.category,
                    }
                  : undefined
              }
            />
          </section>

          <section className="ag-fields" aria-labelledby="ag-activity-heading">
            <div className="ag-section-heading">
              <h3 id="ag-activity-heading">Activity</h3>
              <p>What people see on your Discord profile while this application is active.</p>
            </div>
            <div className="ag-form-grid">
              <TextField
                id="presence-details"
                label="Status headline"
                value={draft.details}
                onChange={(value) => setDraft((current) => ({ ...current, details: value }))}
                placeholder={`${app.activityLabel} (default)`}
                hint="Main line under the app name. Tokens: {app}, {activity}."
                error={errors.details}
                maxLength={160}
              />
              <TextField
                id="presence-state"
                label="Activity detail"
                value={draft.state}
                onChange={(value) => setDraft((current) => ({ ...current, state: value }))}
                placeholder="Verified metadata only"
                hint="Second line. Tokens: {app}, {activity}, {model}, {reasoning}."
                error={errors.state}
                maxLength={160}
              />
            </div>
            <SwitchField
              label="Show session timer"
              description="Uses the application process start time, so switching focus does not restart it."
              checked={draft.showTimer}
              onChange={(showTimer) => setDraft((current) => ({ ...current, showTimer }))}
            />
          </section>

          <details className="ag-disclosure">
            <summary>
              <span>Advanced Discord &amp; bridge settings</span>
              <Icon name="chevronDown" size={15} className="ag-chevron" />
            </summary>
            <div className="ag-disclosure-body">
              <section className="ag-subsection">
                <div className="ag-subsection-head">
                  <h3>Selection</h3>
                  <p>
                    Priority orders automatic selection. An application ID override replaces the
                    global public ID for this profile only.
                  </p>
                </div>
                <div className="ag-form-grid">
                  <div className="field">
                    <label htmlFor="presence-priority">Priority (0–1000)</label>
                    <input
                      id="presence-priority"
                      className="input mono"
                      type="number"
                      min={0}
                      max={1000}
                      value={draft.priority}
                      onChange={(event) =>
                        setDraft((current) => ({ ...current, priority: event.target.value }))
                      }
                      aria-invalid={errors.priority ? true : undefined}
                      aria-describedby={errors.priority ? "presence-priority-error" : undefined}
                    />
                    {errors.priority ? (
                      <p className="field-error" id="presence-priority-error" role="alert">
                        {errors.priority}
                      </p>
                    ) : null}
                  </div>
                  <TextField
                    id="presence-app-id"
                    label="Application ID override"
                    value={draft.appId}
                    onChange={(value) => setDraft((current) => ({ ...current, appId: value }))}
                    placeholder="Use global App ID"
                    hint="Optional 17–20 digit public ID."
                    error={errors.appId}
                    mono
                    maxLength={20}
                  />
                </div>
              </section>

              <section className="ag-subsection">
                <div className="ag-subsection-head">
                  <h3>Artwork</h3>
                  <p>
                    {app.recommendedArtworkKey ? (
                      <>
                        Recommended key:{" "}
                        <span className="mono">{app.recommendedArtworkKey}</span>. Upload assets in
                        the Discord Developer Portal and prefer transparent PNGs.
                      </>
                    ) : (
                      "Upload assets in the Discord Developer Portal. Prefer transparent PNGs with safe padding."
                    )}
                  </p>
                </div>
                {app.recommendedArtworkKey ? (
                  <div className="ag-subsection-actions">
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() =>
                        setDraft((current) => ({
                          ...current,
                          artwork: {
                            ...current.artwork,
                            largeImage: app.recommendedArtworkKey,
                            largeText: current.artwork.largeText || app.displayName,
                          },
                        }))
                      }
                    >
                      Use recommended key
                    </Button>
                  </div>
                ) : null}
                <div className="ag-form-grid">
                  <TextField
                    id="art-large"
                    label="Large image key"
                    value={draft.artwork.largeImage ?? ""}
                    onChange={(value) =>
                      setDraft((current) => ({
                        ...current,
                        artwork: { ...current.artwork, largeImage: value || null },
                      }))
                    }
                    placeholder={app.recommendedArtworkKey ?? "asset_key"}
                    error={errors.largeImage}
                    mono
                    maxLength={128}
                  />
                  <TextField
                    id="art-large-text"
                    label="Large image text"
                    value={draft.artwork.largeText ?? ""}
                    onChange={(value) =>
                      setDraft((current) => ({
                        ...current,
                        artwork: { ...current.artwork, largeText: value || null },
                      }))
                    }
                    placeholder={app.displayName}
                    error={errors.largeText}
                    maxLength={128}
                  />
                  <TextField
                    id="art-small"
                    label="Small image key"
                    value={draft.artwork.smallImage ?? ""}
                    onChange={(value) =>
                      setDraft((current) => ({
                        ...current,
                        artwork: { ...current.artwork, smallImage: value || null },
                      }))
                    }
                    placeholder="optional"
                    error={errors.smallImage}
                    mono
                    maxLength={128}
                  />
                  <TextField
                    id="art-small-text"
                    label="Small image text"
                    value={draft.artwork.smallText ?? ""}
                    onChange={(value) =>
                      setDraft((current) => ({
                        ...current,
                        artwork: { ...current.artwork, smallText: value || null },
                      }))
                    }
                    placeholder="optional"
                    error={errors.smallText}
                    maxLength={128}
                  />
                </div>
              </section>

              <section className="ag-subsection">
                <div className="ag-subsection-head">
                  <h3>Metadata bridge</h3>
                  <p>
                    Verified capability <span className="mono">{app.capability}</span> ·{" "}
                    {categoryLabel(app.category)} · <span className="mono">{app.integration}</span>
                  </p>
                </div>
                {app.bridgeSupported ? (
                  <>
                    <SwitchField
                      label="Local metadata bridge"
                      description="Reads a local JSON report containing only model, reasoning, and coarse state. Prompts, transcripts, paths, and project names are rejected."
                      checked={bridgeEnabled}
                      onChange={(enabled) => void actions.setBridge(app.profileId, enabled)}
                      badge={
                        <Badge
                          tone={bridgeFresh ? "accent" : bridgeEnabled ? "amber" : "outline"}
                        >
                          {bridgeStatusLabel(app.bridgeStatus, bridgeEnabled)}
                        </Badge>
                      }
                    />
                    <code className="ag-path">
                      {state.environment.bridgeDirectoryDisplay}\{app.profileId}.json
                    </code>
                    <div className="ag-inline-actions">
                      <Button
                        variant="secondary"
                        size="sm"
                        icon="link"
                        onClick={() => void actions.openBridgeFolder()}
                      >
                        Open bridge folder
                      </Button>
                      <Button
                        variant="ghost"
                        size="sm"
                        icon="chevronDown"
                        onClick={() => setBridgeHelpOpen((open) => !open)}
                      >
                        {bridgeHelpOpen ? "Hide setup details" : "Setup details"}
                      </Button>
                    </div>
                    <details
                      className="ag-subdisclosure"
                      open={bridgeHelpOpen}
                      onToggle={(event) => setBridgeHelpOpen(event.currentTarget.open)}
                    >
                      <summary>Bridge JSON schema</summary>
                      <pre className="code-well ag-code">{bridgeExample}</pre>
                      <div className="ag-inline-actions">
                        <Button
                          variant="ghost"
                          size="sm"
                          icon="copy"
                          onClick={() => void copy(bridgeExample, "Bridge schema")}
                        >
                          Copy schema
                        </Button>
                      </div>
                    </details>
                  </>
                ) : (
                  <div className="ag-note">
                    <Icon name="shield" size={15} />
                    <p>
                      Only process detection is available for this application. SIGNAL detects
                      whether it is running and does not collect model, task, or project metadata.
                    </p>
                  </div>
                )}
              </section>

              <section className="ag-subsection">
                <div className="ag-subsection-head">
                  <h3>Template tokens</h3>
                  <p>
                    Use these tokens in the status headline or activity detail. Model and
                    reasoning values appear only when Privacy settings and a verified local bridge
                    allow them; SIGNAL never guesses them.
                  </p>
                </div>
                <dl className="ag-token-list">
                  <div>
                    <dt className="mono">{"{app}"}</dt>
                    <dd>Application display name</dd>
                  </div>
                  <div>
                    <dt className="mono">{"{activity}"}</dt>
                    <dd>Activity label for this profile</dd>
                  </div>
                  <div>
                    <dt className="mono">{"{model}"}</dt>
                    <dd>Verified model name, when allowed</dd>
                  </div>
                  <div>
                    <dt className="mono">{"{reasoning}"}</dt>
                    <dd>Verified reasoning level, when allowed</dd>
                  </div>
                </dl>
              </section>

              <div className="sub-block">
                <div className="sub-block-head">
                  <div>
                    <h3>Payload preview</h3>
                    <p>
                      Saved activity prepared by the publisher. Unvalidated draft text is
                      excluded.
                    </p>
                  </div>
                </div>
                {actualPresence ? (
                  <pre className="code-well ag-code">
                    {JSON.stringify(actualPresence.activity, null, 2)}
                  </pre>
                ) : (
                  <p className="field-hint">No saved activity for this application yet.</p>
                )}
              </div>
            </div>
          </details>
        </div>

        <footer className="ag-save-footer">
          <span className={`ag-dirty ${dirty ? "is-dirty" : ""}`.trim()}>
            {dirty ? "Unsaved changes" : "All changes saved"}
          </span>
          <div className="ag-save-actions">
            <Button
              variant="ghost"
              size="sm"
              disabled={!dirty || saving}
              onClick={() => {
                setDraft(baseline);
                setErrors({});
              }}
            >
              Reset
            </Button>
            <Button
              variant="primary"
              size="sm"
              disabled={!dirty || saving}
              onClick={() => void saveProfile()}
            >
              Save changes
            </Button>
          </div>
        </footer>
      </section>
    );
  };

  return (
    <div className="agents-layout view-enter">
      <section className="ag-master" aria-label="Agent profiles">
        <div className="ag-master-tools">
          <div className="search-box ag-search">
            <Icon name="search" size={14} />
            <input
              type="search"
              placeholder="Search agents…"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              aria-label="Search profiles"
            />
            {query ? (
              <IconButton
                icon="close"
                label="Clear search"
                onClick={() => setQuery("")}
                size={13}
              />
            ) : null}
          </div>
          <Button
            variant="secondary"
            size="sm"
            icon="plus"
            className="ag-add-btn"
            onClick={openNew}
          >
            Add agent
          </Button>
          <div className="ag-filter" role="group" aria-label="Filter profiles">
            {filters.map((item) => {
              const count = item.value === "all" ? profiles.length : runningCount;
              return (
                <button
                  key={item.value}
                  type="button"
                  className={`ag-filter-btn ${filter === item.value ? "is-active" : ""}`.trim()}
                  aria-pressed={filter === item.value}
                  onClick={() => setFilter(item.value)}
                >
                  <span>{item.label}</span>
                  <span className="ag-filter-count" aria-hidden="true">
                    {count}
                  </span>
                </button>
              );
            })}
          </div>
        </div>

        <div className="ag-list">
          {filtered.length === 0 ? (
            <EmptyState
              icon="search"
              title="No matching profiles"
              body="Try another search or filter."
              action={
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    setQuery("");
                    setFilter("all");
                  }}
                >
                  Reset filters
                </Button>
              }
            />
          ) : (
            filtered.map((item) => {
              const isSelected = app?.profileId === item.profileId;
              const dotClass = !item.enabled
                ? "is-off"
                : item.running
                  ? "is-running"
                  : "is-standby";
              return (
                <button
                  key={item.profileId}
                  type="button"
                  className={`ag-item ${isSelected ? "is-selected" : ""} ${!item.enabled ? "is-disabled" : ""}`.trim()}
                  aria-current={isSelected ? "true" : undefined}
                  onClick={() => setSelectedId(item.profileId)}
                >
                  <AppGlyph
                    profileId={item.profileId}
                    name={item.displayName}
                    category={item.category}
                    size={28}
                  />
                  <span className="ag-item-copy">
                    <span className="ag-item-name">{item.displayName}</span>
                    <span className="ag-item-sub">
                      <span className={`ag-dot ${dotClass}`} aria-hidden="true" />
                      <span>{agentStateLabel(item)}</span>
                      {!item.enabled ? <span className="ag-off">Off</span> : null}
                    </span>
                  </span>
                </button>
              );
            })
          )}
        </div>
      </section>

      {renderDetail()}

      <CustomProfileDialog
        open={modalOpen}
        initial={editing}
        onClose={() => setModalOpen(false)}
        onSave={async (profile, isEditing) => {
          const result = await actions.saveCustom(
            profile as unknown as Record<string, unknown>,
            isEditing,
          );
          if (result) {
            const next = loadDraft(result, profile.id);
            setDraft(next);
            setBaseline(next);
            setErrors({});
            setSelectedId(profile.id);
            setFilter("all");
            setModalOpen(false);
          }
          return Boolean(result);
        }}
        onDelete={async (id) => {
          const result = await actions.deleteCustom(id);
          if (result) {
            setModalOpen(false);
          }
          return Boolean(result);
        }}
      />
    </div>
  );
}

export function CustomProfileDialog({
  open,
  initial,
  onClose,
  onSave,
  onDelete,
}: {
  open: boolean;
  initial: CustomProfile | null;
  onClose: () => void;
  onSave: (profile: CustomProfile, editing: boolean) => Promise<boolean>;
  onDelete: (id: string) => Promise<boolean>;
}) {
  const [displayName, setDisplayName] = useState("");
  const [id, setId] = useState("");
  const [idTouched, setIdTouched] = useState(false);
  const [processNames, setProcessNames] = useState("");
  const [pathContains, setPathContains] = useState("");
  const [excludePathContains, setExcludePathContains] = useState("");
  const [category, setCategory] = useState<Category>("other");
  const [activityLabel, setActivityLabel] = useState("In use");
  const [priority, setPriority] = useState(10);
  const [enabled, setEnabled] = useState(true);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) return;
    setDisplayName(initial?.displayName ?? "");
    setId(initial?.id ?? "");
    setIdTouched(Boolean(initial));
    setProcessNames(initial?.processNames.join(", ") ?? "");
    setPathContains(initial?.pathContains.join(", ") ?? "");
    setExcludePathContains(initial?.excludePathContains.join(", ") ?? "");
    setCategory(initial?.category ?? "other");
    setActivityLabel(initial?.activityLabel ?? "In use");
    setPriority(initial?.priority ?? 10);
    setEnabled(initial?.enabled ?? true);
    setErrors({});
    setConfirmDelete(false);
    setBusy(false);
  }, [initial, open]);

  const effectiveId = idTouched ? id : slugify(displayName);

  const submit = async () => {
    const nextErrors: Record<string, string> = {};
    if (!displayName.trim()) nextErrors.displayName = "Enter a display name.";
    if (!/^[a-z0-9][a-z0-9-]{1,39}$/.test(effectiveId)) {
      nextErrors.id = "Use 2-40 lowercase letters, digits, or hyphens.";
    }
    const names = splitList(processNames);
    if (names.length === 0) nextErrors.processNames = "Enter at least one executable name.";
    if (names.some((name) => name.includes("\\") || name.includes("/"))) {
      nextErrors.processNames = "Use file names only, for example Figma.exe.";
    }
    if (priority < 0 || priority > 1000) nextErrors.priority = "Use 0-1000.";
    setErrors(nextErrors);
    if (Object.keys(nextErrors).length > 0) return;

    const profile: CustomProfile = {
      id: effectiveId,
      displayName: displayName.trim(),
      processNames: names,
      pathContains: splitList(pathContains),
      excludePathContains: splitList(excludePathContains),
      category,
      activityLabel: activityLabel.trim() || "In use",
      enabled,
      priority,
      discordAppId: initial?.discordAppId ?? null,
      details: initial?.details ?? null,
      state: initial?.state ?? null,
      showSessionTimer: initial?.showSessionTimer ?? true,
      artwork: initial?.artwork ?? emptyArtwork,
    };
    setBusy(true);
    const ok = await onSave(profile, Boolean(initial));
    setBusy(false);
    if (ok) onClose();
  };

  return (
    <Modal
      open={open}
      title={initial ? "Edit custom profile" : "New custom profile"}
      description="Match any Windows application by executable name. Custom profiles provide verified process detection."
      onClose={onClose}
      width={620}
      footer={
        <div className="modal-footer-row">
          {initial ? (
            <Button
              variant="danger"
              size="sm"
              icon="trash"
              disabled={busy}
              onClick={async () => {
                if (!confirmDelete) {
                  setConfirmDelete(true);
                  return;
                }
                setBusy(true);
                const ok = await onDelete(initial.id);
                setBusy(false);
                if (ok) onClose();
              }}
            >
              {confirmDelete ? "Confirm delete" : "Delete"}
            </Button>
          ) : (
            <span />
          )}
          <div className="modal-footer-actions">
            <Button variant="ghost" onClick={onClose} disabled={busy}>
              Cancel
            </Button>
            <Button variant="primary" onClick={() => void submit()} disabled={busy}>
              {busy ? "Saving…" : initial ? "Save profile" : "Create profile"}
            </Button>
          </div>
        </div>
      }
    >
      <div className="form-grid custom-profile-form">
        <TextField
          id="custom-name"
          label="Display name"
          value={displayName}
          onChange={(value) => {
            setDisplayName(value);
            if (!idTouched) setId(slugify(value));
          }}
          placeholder="Obsidian"
          error={errors.displayName}
          maxLength={64}
        />
        <TextField
          id="custom-id"
          label="Profile ID"
          value={effectiveId}
          onChange={(value) => {
            setIdTouched(true);
            setId(value.toLowerCase());
          }}
          hint="Stable identifier, used for bridge files."
          error={errors.id}
          mono
          maxLength={40}
          disabled={Boolean(initial)}
        />
        <div className="form-span">
          <TextField
            id="custom-processes"
            label="Executable names"
            value={processNames}
            onChange={setProcessNames}
            hint="Comma-separated, case-insensitive. Example: Obsidian.exe"
            error={errors.processNames}
            mono
          />
        </div>
        <div className="field">
          <label htmlFor="custom-category">Category</label>
          <select
            id="custom-category"
            className="input"
            value={category}
            onChange={(event) => setCategory(event.target.value as Category)}
          >
            <option value="agent">AI agent</option>
            <option value="development">Development</option>
            <option value="creative">Creative</option>
            <option value="browser">Browser</option>
            <option value="other">Other</option>
          </select>
        </div>
        <TextField
          id="custom-label"
          label="Activity label"
          value={activityLabel}
          onChange={setActivityLabel}
          hint="Shown as the activity state."
          maxLength={64}
        />
        <div className="field">
          <label htmlFor="custom-priority">Priority</label>
          <input
            id="custom-priority"
            className="input mono"
            type="number"
            min={0}
            max={1000}
            value={priority}
            onChange={(event) => setPriority(Number(event.target.value))}
            aria-invalid={errors.priority ? true : undefined}
            aria-describedby={errors.priority ? "custom-priority-error" : undefined}
          />
          {errors.priority ? (
            <p className="field-error" id="custom-priority-error">
              {errors.priority}
            </p>
          ) : null}
        </div>
        <div className="switch-field form-span compact">
          <div className="switch-copy">
            <div className="switch-title">Enabled</div>
            <p>Include this profile in detection and arbitration.</p>
          </div>
          <Switch checked={enabled} onChange={setEnabled} label="Enable custom profile" />
        </div>
        <details className="ag-subdisclosure form-span">
          <summary>Path matching (advanced)</summary>
          <div className="ag-form-grid">
            <TextField
              id="custom-paths"
              label="Path must contain"
              value={pathContains}
              onChange={setPathContains}
              hint="Optional fragments separated by commas. Leave empty to match by name."
              mono
            />
            <TextField
              id="custom-excludes"
              label="Path must not contain"
              value={excludePathContains}
              onChange={setExcludePathContains}
              hint="Useful for excluding a desktop app with the same executable name."
              mono
            />
          </div>
        </details>
      </div>
    </Modal>
  );
}
