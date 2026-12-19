// Derives the UI model from the authoritative dashboard snapshot.
// No parallel arbitration, no fixture timers, no invented bridge metadata.

import { useCallback, useMemo, useState } from "react";
import type { Config, DashboardState, PresenceButton, ProfileOverride } from "../lib/types";
import { DEFAULT_DISCORD_APPLICATION_ID } from "../lib/types";
import type { SignalActions } from "../state/useSignal";
import { commands, type UniversalAppDraft as BridgeUniversalDraft } from "../lib/bridge";
import { getBuiltinExeNamesByProfileId } from "../lib/appArtwork";
import type {
  UiCatalogEntry,
  UiModel,
  UiRule,
  UiRunningApp,
  UiSettings,
  UiTrace,
} from "./types";
import { shownStatus as classifyShownStatus } from "./autoShow";
import { resolveSmartDefaults } from "./smartDefaults";

const emptyArtwork = {
  largeImage: null,
  largeText: null,
  smallImage: null,
  smallText: null,
};

function isHttpsUrlValue(value: string | null | undefined): boolean {
  return typeof value === "string" && value.trim().toLowerCase().startsWith("https://");
}

/** An artwork asset key is never an https:// URL (those are CDN/icon URLs). */
function assetKeyOrNull(value: string | null | undefined): string | null {
  if (typeof value !== "string" || value.trim().length === 0) return null;
  return isHttpsUrlValue(value) ? null : value;
}

const defaultOverride: ProfileOverride = {
  enabled: null,
  priority: null,
  discordAppId: null,
  details: null,
  state: null,
  showSessionTimer: null,
  artwork: emptyArtwork,
  bridgeEnabled: false,
};

function overrideFor(config: Config, id: string): ProfileOverride {
  return config.profileOverrides[id] ?? defaultOverride;
}

function buildRules(state: DashboardState): UiRule[] {
  return state.detected.map((app) => {
    const universal = app.appKey
      ? state.config.universalApps.find((item) => item.key === app.appKey)
      : undefined;
    const custom = state.config.customProfiles.find((item) => item.id === app.profileId);
    const over = overrideFor(state.config, app.profileId);
    const running = state.running.find(
      (item) => item.profileId === app.profileId || item.key === app.appKey,
    );
    const source = app.source;
    // URL-backed recommendations (Tier-2 CDN artwork and custom-ID Tier-1
    // artwork) are not asset keys: keep those built-ins in Automatic mode
    // (largeImage/iconUrl null) instead of seeding the URL as artwork,
    // which would fail saving and degrade to the neutral fallback.
    const recommendedAssetKey = assetKeyOrNull(app.recommendedArtworkKey);
    const artwork =
      source === "universal"
        ? universal?.artwork ?? emptyArtwork
        : source === "custom"
          ? custom?.artwork ?? emptyArtwork
          : over.artwork.largeImage || over.artwork.smallImage || over.artworkConfigured
            ? over.artwork
            : {
                ...over.artwork,
                largeImage: over.artwork.largeImage ?? recommendedAssetKey,
                largeText: over.artwork.largeText ?? app.displayName,
              };
    const builtinExeNames =
      source === "builtin" ? getBuiltinExeNamesByProfileId(app.profileId) : [];
    const baseExeNames =
      universal?.exeNames ?? custom?.processNames ?? builtinExeNames;
    const exeNames =
      source === "builtin" &&
      running?.exeName &&
      !baseExeNames.some((name) => name.toLowerCase() === running.exeName.toLowerCase())
        ? [...baseExeNames, running.exeName]
        : baseExeNames;
    const storedEnabled =
      source === "builtin"
        ? over.enabled
        : source === "universal"
          ? (universal?.enabled ?? false)
          : (custom?.enabled ?? false);
    const ruleShownStatus = classifyShownStatus({
      mode: state.config.autoShowMode ?? "manual",
      includeBrowsers: state.config.smartAutoIncludeBrowsers ?? false,
      overrides: state.config.autoShowOverrides ?? {},
      overrideKeys: [app.profileId],
      storedEnabled,
      kind: source === "builtin" ? "builtin" : "configured",
      backendShown: app.enabled,
      exeNames,
      displayName: app.displayName,
      category: app.category,
      packageFamily: universal?.packageFamily ?? running?.packageFamily ?? null,
    });
    return {
      id: app.profileId,
      key: universal?.key ?? running?.key ?? app.appKey ?? app.profileId,
      displayName: app.displayName,
      exeNames,
      exeName: exeNames[0] ?? running?.exeName ?? "",
      company: universal?.company ?? null,
      category: app.category,
      packageFamily: universal?.packageFamily ?? running?.packageFamily ?? null,
      identity: running?.identity ?? (universal?.packageFamily ? "verifiedPackage" : universal?.company ? "verifiedMetadata" : "basenameOnly"),
      source,
      enabled: app.enabled,
      priority: app.priority,
      details:
        source === "universal"
          ? universal?.details ?? ""
          : source === "custom"
            ? custom?.details ?? ""
            : over.details ?? "",
      state:
        source === "universal"
          ? universal?.state ?? ""
          : source === "custom"
            ? custom?.state ?? ""
            : over.state ?? "",
      showSessionTimer:
        source === "universal"
          ? universal?.showSessionTimer ?? true
          : source === "custom"
            ? custom?.showSessionTimer ?? true
            : over.showSessionTimer ?? true,
      bridgeSupported: app.bridgeSupported,
      bridgeEnabled: app.bridgeEnabled,
      artwork,
      iconUrl:
        source === "universal"
          ? universal?.iconUrl ?? null
          : source === "custom"
            ? custom?.iconUrl ?? null
            : over.iconUrl ?? null,
      buttons:
        source === "universal"
          ? (universal?.buttons ?? []).map((b) => ({ ...b }))
          : source === "custom"
            ? (custom?.buttons ?? []).map((b) => ({ ...b }))
            : (over.buttons ?? []).map((b) => ({ ...b })),
      discordAppId:
        universal?.discordAppId ?? custom?.discordAppId ?? over.discordAppId ?? null,
      capability: app.capability,
      activityLabel: app.activityLabel,
      addedAtMs: universal?.addedAtMs ?? 0,
      running: app.running || Boolean(running),
      sessionStartMs: app.sessionStartMs ?? running?.sessionStartMs ?? null,
      shownStatus: ruleShownStatus,
    };
  });
}

function buildRunningApps(state: DashboardState): UiRunningApp[] {
  return state.running.map((app) => {
    const storedEnabled = !app.profileId
      ? false
      : app.source === "builtin"
        ? (state.config.profileOverrides[app.profileId]?.enabled ?? null)
        : app.source === "universal"
          ? (state.config.universalApps.find((item) => item.key === app.key)?.enabled ?? false)
          : (state.config.customProfiles.find((item) => item.id === app.profileId)?.enabled ??
            false);
    return {
      key: app.key,
      displayName: app.displayName,
      exeName: app.exeName,
      company: null,
      category: app.category,
      packageFamily: app.packageFamily,
      identity: app.identity,
      foreground: app.foreground,
      profileId: app.profileId,
      windowCount: app.windowCount,
      processCount: app.processCount,
      configured: app.configured,
      enabled: app.enabled,
      sessionStartMs: app.sessionStartMs,
      shownStatus: classifyShownStatus({
        mode: state.config.autoShowMode ?? "manual",
        includeBrowsers: state.config.smartAutoIncludeBrowsers ?? false,
        overrides: state.config.autoShowOverrides ?? {},
        overrideKeys: app.configured && app.profileId ? [app.profileId] : [app.key],
        storedEnabled,
        kind: !app.configured ? "running" : app.source === "builtin" ? "builtin" : "configured",
        backendShown: app.enabled,
        exeNames: [app.exeName],
        displayName: app.displayName,
        category: app.category,
        packageFamily: app.packageFamily,
      }),
    };
  });
}

function buildSettings(state: DashboardState): UiSettings {
  return {
    selectionMode: state.config.selection.mode,
    pinnedProfileId: state.config.selection.pinnedProfileId,
    discordMode: state.config.discord.mode,
    livePublicationAvailable: state.environment.livePublicationAvailable,
    showRunningApps: state.config.discovery.showRunningApps,
    allowBridgeMetadata: state.config.privacy.allowBridgeMetadata,
    showModelNames: state.config.privacy.showModelNames,
    showReasoning: state.config.privacy.showReasoning,
    showTaskState: state.config.privacy.showTaskState,
    richContextEnabled: state.config.privacy.richContextEnabled ?? false,
    showProjectName: state.config.privacy.showProjectName ?? false,
    showFileName: state.config.privacy.showFileName ?? false,
    showActivityDetail: state.config.privacy.showActivityDetail ?? false,
    switchDebounceMs: state.config.selection.switchDebounceMs,
    fallbackToPriority: state.config.selection.fallbackToPriority,
    // One canonical idle gate. Legacy files are migrated into
    // `idle_detection` by the backend on load.
    smartAfkEnabled: state.config.idleDetection.enabled,
    smartAfkTimeoutMinutes: Math.min(
      240,
      Math.max(1, state.config.idleDetection.timeoutMinutes),
    ),
    mutedApps: [...(state.config.mutedApps ?? [])],
    autoShowMode: state.config.autoShowMode ?? "manual",
    smartAutoIncludeBrowsers: state.config.smartAutoIncludeBrowsers ?? false,
    autoShowOverrides: { ...(state.config.autoShowOverrides ?? {}) },
    density: state.config.appearance.density,
    reducedMotion: state.config.appearance.motion === "reduced",
    neutralArtwork: state.config.discord.neutralArtwork,
    discordAppId: state.config.discord.appId,
    usingBuiltinDiscordAppId: !state.config.discord.appId,
    effectiveDiscordAppId:
      state.config.discord.appId?.trim() &&
      /^\d{17,20}$/.test(state.config.discord.appId.trim())
        ? state.config.discord.appId.trim()
        : DEFAULT_DISCORD_APPLICATION_ID,
    clearOnExit: state.config.discord.clearOnExit,
    maxRunningApps: state.config.discovery.maxRunningApps,
    maxCatalogEntries: state.config.discovery.maxCatalogEntries,
    trayAvailable: state.environment.trayAvailable,
    liveConsentGranted: state.environment.liveConsentGranted,
    publisherLeaseHeld: state.environment.publisherLeaseHeld,
    competingPublisherDetected: state.environment.competingPublisherDetected,
    ownsRuntime: state.environment.ownsRuntime,
    closeToTray: state.config.tray.closeToTray,
    startMinimized: state.config.tray.startMinimized,
    startupEnabled: state.config.startup.enabled,
    startupRegistered: state.environment.startupRegistered,
    startupChangeAllowed: state.environment.startupChangeAllowed,
    automaticConnectionIntent: state.environment.automaticConnectionIntent,
    logLevel: state.config.diagnostics.logLevel,
    retainEntries: state.config.diagnostics.retainEntries,
    checkForUpdates: state.config.checkForUpdates ?? true,
  };
}

function settingsToConfig(settings: UiSettings, base: Config): Config {
  const next = structuredClone(base);
  next.selection.mode = settings.selectionMode;
  next.selection.pinnedProfileId = settings.pinnedProfileId;
  next.selection.switchDebounceMs = settings.switchDebounceMs;
  next.selection.fallbackToPriority = settings.fallbackToPriority;
  next.discovery.showRunningApps = settings.showRunningApps;
  next.privacy.allowBridgeMetadata = settings.allowBridgeMetadata;
  next.privacy.showModelNames = settings.showModelNames;
  next.privacy.showReasoning = settings.showReasoning;
  next.privacy.showTaskState = settings.showTaskState;
  next.privacy.richContextEnabled = settings.richContextEnabled;
  next.privacy.showProjectName = settings.showProjectName;
  next.privacy.showFileName = settings.showFileName;
  next.privacy.showActivityDetail = settings.showActivityDetail;
  // The canonical idle section is the only idle gate; hidden safety bounds
  // (discovery caps, reconnect delays, compatibility) stay from `base`.
  next.idleDetection = {
    enabled: settings.smartAfkEnabled,
    timeoutMinutes: settings.smartAfkTimeoutMinutes,
  };
  // Muting is managed by its dedicated commands; bulk settings saves
  // must preserve the current list rather than dropping it.
  next.mutedApps = [...(settings.mutedApps ?? base.mutedApps ?? [])];
  next.autoShowMode = settings.autoShowMode ?? base.autoShowMode ?? "manual";
  next.smartAutoIncludeBrowsers =
    settings.smartAutoIncludeBrowsers ?? base.smartAutoIncludeBrowsers ?? false;
  next.autoShowOverrides = {
    ...(settings.autoShowOverrides ?? base.autoShowOverrides ?? {}),
  };
  next.appearance.density = settings.density;
  next.appearance.motion = settings.reducedMotion ? "reduced" : "system";
  next.discord.neutralArtwork = settings.neutralArtwork;
  next.discord.appId = settings.discordAppId;
  next.discord.clearOnExit = settings.clearOnExit;
  next.tray.closeToTray = settings.closeToTray;
  next.tray.startMinimized = settings.startMinimized;
  next.diagnostics.logLevel = settings.logLevel;
  next.diagnostics.retainEntries = settings.retainEntries;
  next.checkForUpdates = settings.checkForUpdates;
  return next;
}

function buildTrace(
  state: DashboardState,
  rules: UiRule[],
  running: UiRunningApp[],
): UiTrace {
  const selectedId = state.presence?.profileId ?? state.selection.currentProfileId;
  const selectedRule = selectedId ? rules.find((rule) => rule.id === selectedId) ?? null : null;
  const selectedRunning =
    running.find(
      (app) =>
        (selectedRule && app.key === selectedRule.key) ||
        (selectedId !== null && app.profileId === selectedId),
    ) ?? null;
  const selectedDetected = selectedId
    ? state.detected.find((app) => app.profileId === selectedId) ?? null
    : null;
  const presenceStartMs =
    state.presence && state.presence.sessionStartMs > 0
      ? state.presence.sessionStartMs
      : null;
  const selectedSessionStartMs =
    presenceStartMs ??
    selectedRunning?.sessionStartMs ??
    selectedDetected?.sessionStartMs ??
    null;
  const fallback = running
    .filter((app) => app.configured && app.enabled && app.key !== selectedRule?.key)
    .sort((a, b) => (b.configured ? 1 : 0) - (a.configured ? 1 : 0))[0];
  return {
    selectedRule,
    selectedRunning,
    selectedSessionStartMs,
    reason: state.presence
      ? state.selection.reason
      : state.selection.mode === "paused"
        ? "Publishing is paused"
        : state.selection.reason || "No eligible application",
    source: state.presence?.source ?? state.selection.source,
    previewBlockedReason:
      state.selection.mode === "paused"
        ? "Preview paused"
        : !state.config.discovery.showRunningApps
          ? "No eligible application is selected"
          : state.running.length === 0
            ? "No user-facing application is running"
            : "No eligible application is selected",
    fallbackName: fallback?.displayName ?? null,
    idle: state.selection.idle,
    amwinAutoPaused: state.selection.amwinAutoPaused,
  };
}

export function useUiModel(state: DashboardState, actions: SignalActions) {
  const rules = useMemo(() => buildRules(state), [state]);
  const runningApps = useMemo(() => buildRunningApps(state), [state]);
  const settings = useMemo(() => buildSettings(state), [state]);
  const trace = useMemo(
    () => buildTrace(state, rules, runningApps),
    [state, rules, runningApps],
  );

  const [catalog, setCatalog] = useState<UiCatalogEntry[] | null>(null);
  const [catalogRaw, setCatalogRaw] = useState<Awaited<ReturnType<typeof commands.listInstalledApps>> | null>(null);
  const [catalogScanning, setCatalogScanning] = useState(false);
  const [catalogError, setCatalogError] = useState<string | null>(null);

  const rescanCatalog = useCallback(async (force = true) => {
    setCatalogScanning(true);
    setCatalogError(null);
    try {
      const result = await commands.listInstalledApps(force);
      setCatalogRaw(result);
      setCatalog(
        result.entries.map((entry) => ({
          key: entry.key,
          displayName: entry.displayName,
          exeName: entry.exeName,
          company: entry.company,
          productName: entry.productName,
          packageFamily: entry.packageFamily,
          category: resolveSmartDefaults({ ...entry, category: "other" }).category,
          identity: entry.packageFamily
            ? "verifiedPackage"
            : entry.company
              ? "verifiedMetadata"
              : "basenameOnly",
          sourceLabel:
            entry.source === "startMenu" ? "Start Menu" : "Windows registration",
        })),
      );
      if (result.error) setCatalogError(result.error);
    } catch (error) {
      setCatalogError(error instanceof Error ? error.message : "Installed catalog scan failed.");
    } finally {
      setCatalogScanning(false);
    }
  }, []);

  const saveRule = useCallback(
    async (rule: UiRule): Promise<boolean> => {
      const cleanedButtons = (rule.buttons ?? [])
        .map((button) => ({ label: button.label.trim(), url: button.url.trim() }))
        .filter((button) => button.label.length > 0 || button.url.length > 0);
      // Never submit an https:// URL as an artwork asset key. URL-backed
      // built-ins saved from Automatic mode submit null artwork/icon and
      // artworkConfigured:false so the backend re-derives its CDN artwork.
      const cleanedArtwork = {
        ...rule.artwork,
        largeImage: assetKeyOrNull(rule.artwork.largeImage),
        smallImage: assetKeyOrNull(rule.artwork.smallImage),
      };
      const cleanedIconUrl = rule.iconUrl?.trim() || null;
      if (rule.source === "universal") {
        const draft: BridgeUniversalDraft = {
          key: rule.key,
          displayName: rule.displayName,
          category: rule.category,
          activityLabel: rule.activityLabel,
          priority: rule.priority,
          details: rule.details.trim() || null,
          state: rule.state.trim() || null,
          showSessionTimer: rule.showSessionTimer,
          artwork: cleanedArtwork,
          iconUrl: cleanedIconUrl,
          buttons: cleanedButtons,
          enabled: rule.enabled,
          discordAppId: rule.discordAppId,
        };
        return Boolean(await actions.saveUniversal(draft, !rule.id.startsWith("new:")));
      }
      if (rule.source === "custom") {
        const existing = state.config.customProfiles.find((item) => item.id === rule.id);
        if (!existing) return false;
        const next = {
          ...existing,
          displayName: rule.displayName,
          category: rule.category,
          activityLabel: rule.activityLabel,
          priority: rule.priority,
          enabled: rule.enabled,
          details: rule.details.trim() || null,
          state: rule.state.trim() || null,
          showSessionTimer: rule.showSessionTimer,
          artwork: cleanedArtwork,
          iconUrl: cleanedIconUrl,
          buttons: cleanedButtons,
          discordAppId: rule.discordAppId,
        };
        return Boolean(await actions.saveCustom(next as unknown as Record<string, unknown>, true));
      }
      const next = structuredClone(state.config);
      const over = overrideFor(next, rule.id);
      next.profileOverrides[rule.id] = {
        ...over,
        enabled: rule.enabled,
        priority: rule.priority,
        details: rule.details.trim() || null,
        state: rule.state.trim() || null,
        showSessionTimer: rule.showSessionTimer,
        artwork: cleanedArtwork,
        iconUrl: cleanedIconUrl,
        buttons: cleanedButtons,
        artworkConfigured: Boolean(
          cleanedArtwork.largeImage || cleanedArtwork.smallImage || cleanedIconUrl,
        ),
        discordAppId: rule.discordAppId,
        bridgeEnabled: rule.bridgeEnabled,
      };
      return Boolean(await actions.saveConfig(next, "Application updated"));
    },
    [actions, state.config],
  );

  const resetRule = useCallback(
    async (id: string): Promise<boolean> => {
      const rule = rules.find((item) => item.id === id);
      if (!rule) return false;
      if (rule.source === "builtin") {
        const next = structuredClone(state.config);
        delete next.profileOverrides[id];
        if (next.autoShowOverrides) delete next.autoShowOverrides[id];
        return Boolean(await actions.saveConfig(next, "Application reset to defaults"));
      }
      const reset: UiRule = {
        ...rule,
        displayName: rule.displayName,
        details: "",
        state: "",
        priority: 10,
        showSessionTimer: true,
        artwork: emptyArtwork,
        iconUrl: null,
        buttons: [],
        enabled: false,
        discordAppId: null,
        bridgeEnabled: false,
        activityLabel: "In use",
      };
      return saveRule(reset);
    },
    [rules, saveRule, actions, state.config],
  );

  const deleteRule = useCallback(
    async (id: string): Promise<boolean> => {
      const rule = rules.find((item) => item.id === id);
      if (!rule || rule.source === "builtin") return false;
      return Boolean(
        await actions.deleteProfile(
          rule.id,
          rule.source === "universal" ? "Application removed" : "Profile removed",
        ),
      );
    },
    [rules, actions],
  );

  const createCustomRule = useCallback(
    async (draft: {
      displayName: string;
      exeName: string;
      pathContains: string;
      excludePath: string;
      category: UiRule["category"];
      priority: number;
      iconUrl?: string;
      buttons?: PresenceButton[];
    }): Promise<UiRule | null> => {
      const id = slugify(draft.displayName) || "custom-rule";
      const iconUrl = draft.iconUrl?.trim() || null;
      const buttons = (draft.buttons ?? [])
        .map((button) => ({ label: button.label.trim(), url: button.url.trim() }))
        .filter((button) => button.label.length > 0 || button.url.length > 0);
      const profile = {
        id,
        displayName: draft.displayName,
        processNames: [draft.exeName.trim().toLowerCase()],
        pathContains: draft.pathContains.trim() ? [draft.pathContains.trim()] : [],
        excludePathContains: draft.excludePath.trim() ? [draft.excludePath.trim()] : [],
        category: draft.category,
        activityLabel: "In use",
        enabled: false,
        priority: draft.priority,
        discordAppId: null,
        details: null,
        state: null,
        showSessionTimer: true,
        artwork: emptyArtwork,
        iconUrl,
        buttons,
      };
      const result = await actions.saveCustom(profile as unknown as Record<string, unknown>, false);
      if (!result) return null;
      return {
        id,
        key: id,
        displayName: draft.displayName,
        exeNames: profile.processNames,
        exeName: profile.processNames[0],
        company: null,
        category: draft.category,
        packageFamily: null,
        identity: "basenameOnly",
        source: "custom",
        enabled: false,
        priority: draft.priority,
        details: "",
        state: "",
        showSessionTimer: true,
        bridgeSupported: false,
        bridgeEnabled: false,
        artwork: emptyArtwork,
        iconUrl,
        buttons,
        discordAppId: null,
        capability: "L1",
        activityLabel: "In use",
        addedAtMs: Date.now(),
        running: false,
        sessionStartMs: null,
        shownStatus: classifyShownStatus({
          mode: state.config.autoShowMode ?? "manual",
          includeBrowsers: state.config.smartAutoIncludeBrowsers ?? false,
          overrides: state.config.autoShowOverrides ?? {},
          overrideKeys: [id],
          storedEnabled: false,
          kind: "configured",
          backendShown: false,
          exeNames: profile.processNames,
          displayName: draft.displayName,
          category: draft.category,
          packageFamily: null,
        }),
      };
    },
    [actions, state.config],
  );

  const addUniversalRule = useCallback(
    (source: {
      key: string;
      displayName: string;
      exeName: string;
      category: UiRule["category"];
      packageFamily: string | null;
      identity: UiRule["identity"];
      company?: string | null;
    }): UiRule => {
      const suggestion = resolveSmartDefaults(source);
      return {
        id: `new:${source.key}`,
        key: source.key,
        displayName: suggestion.displayName,
        exeNames: [source.exeName],
        exeName: source.exeName,
        company: source.company ?? null,
        category: suggestion.category,
        packageFamily: source.packageFamily,
        identity: source.identity,
        source: "universal",
        enabled: false,
        priority: suggestion.priority,
        details: suggestion.details,
        state: "",
        showSessionTimer: true,
        bridgeSupported: false,
        bridgeEnabled: false,
        artwork: suggestion.artwork,
        iconUrl: null,
        buttons: [],
        discordAppId: null,
        capability: "L1",
        activityLabel: suggestion.activityLabel,
        addedAtMs: Date.now(),
        running: false,
        sessionStartMs: null,
        shownStatus: classifyShownStatus({
          mode: state.config.autoShowMode ?? "manual",
          includeBrowsers: state.config.smartAutoIncludeBrowsers ?? false,
          overrides: state.config.autoShowOverrides ?? {},
          overrideKeys: [source.key],
          storedEnabled: false,
          kind: "configured",
          backendShown: false,
          exeNames: [source.exeName],
          displayName: suggestion.displayName,
          category: suggestion.category,
          packageFamily: source.packageFamily,
        }),
      };
    },
    [state.config],
  );

  const updateSettings = useCallback(
    async (mutate: (draft: UiSettings) => void, success?: string): Promise<boolean> => {
      const draft = structuredClone(settings);
      mutate(draft);
      const next = settingsToConfig(draft, state.config);
      return Boolean(await actions.saveConfig(next, success));
    },
    [actions, settings, state.config],
  );

  const model: UiModel = {
    state,
    rules,
    runningApps,
    settings,
    trace,
    connection: state.connection,
  };

  return {
    ...model,
    catalog: catalog ?? [],
    catalogRaw,
    catalogScanning,
    catalogError,
    rescanCatalog,
    saveRule,
    resetRule,
    deleteRule,
    createCustomRule,
    addUniversalRule,
    updateSettings,
  };
}

function slugify(value: string): string {
  return value
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 40);
}
