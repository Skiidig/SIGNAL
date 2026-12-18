import { useCallback, useEffect, useRef, useState } from "react";
import {
  commands,
  errorMessage,
  getDashboardState,
  isDevPreview,
  subscribeState,
  type UniversalAppDraft,
} from "../lib/bridge";
import type { Config, DashboardState, SelectionMode } from "../lib/types";
import { useToast } from "../v2/ToastProvider";

export type SaveStatus = "idle" | "saving" | "saved" | "error";

interface ExecuteOptions {
  success?: string;
  quiet?: boolean;
}

export function useSignal() {
  const notify = useToast();
  const [state, setState] = useState<DashboardState | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveStatus, setSaveStatus] = useState<SaveStatus>("idle");
  const [saveError, setSaveError] = useState<string | null>(null);
  const statusTimer = useRef<number | null>(null);

  const refresh = useCallback(async () => {
    try {
      const next = await getDashboardState();
      setState(next);
      setLoadError(null);
      return next;
    } catch (error) {
      const message = errorMessage(error);
      setLoadError(message);
      return null;
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;

    void refresh();
    void subscribeState((next) => {
      if (!cancelled) setState(next);
    }).then((stop) => {
      if (cancelled) stop();
      else unlisten = stop;
    });

    const onVisible = () => {
      if (!document.hidden) void refresh();
    };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", onVisible);
    return () => {
      cancelled = true;
      unlisten?.();
      if (statusTimer.current !== null) window.clearTimeout(statusTimer.current);
      statusTimer.current = null;
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", onVisible);
    };
  }, [refresh]);

  const markSaved = useCallback(() => {
    setSaveStatus("saved");
    setSaveError(null);
    if (statusTimer.current) window.clearTimeout(statusTimer.current);
    statusTimer.current = window.setTimeout(() => {
      setSaveStatus((current) => (current === "saved" ? "idle" : current));
    }, 2600);
  }, []);

  const execute = useCallback(
    async (
      label: string,
      action: () => Promise<DashboardState | void>,
      options: ExecuteOptions = {},
    ) => {
      setSaveStatus("saving");
      setSaveError(null);
      try {
        const next = await action();
        if (next && typeof next === "object" && "config" in next) {
          setState(next);
        }
        markSaved();
        if (options.success) notify("accent", options.success);
        return next as DashboardState | void;
      } catch (error) {
        const message = errorMessage(error);
        setSaveStatus("error");
        setSaveError(message);
        if (!options.quiet) notify("danger", message);
        return null;
      } finally {
        void label;
      }
    },
    [markSaved, notify],
  );

  const saveConfig = useCallback(
    (config: Config, success?: string) =>
      execute("save", () => commands.updateConfig(config), { success }),
    [execute],
  );

  const setMode = useCallback(
    (mode: SelectionMode) =>
      execute("mode", () => commands.setSelectionMode(mode)),
    [execute],
  );

  const pin = useCallback(
    (profileId: string | null) =>
      execute("pin", () => commands.pinProfile(profileId), {
        success: profileId ? "Application pinned" : "Pin cleared",
      }),
    [execute],
  );

  const setEnabled = useCallback(
    (profileId: string, enabled: boolean) =>
      execute("enabled", () => commands.setProfileEnabled(profileId, enabled)),
    [execute],
  );

  const moveProfilePriority = useCallback(
    (profileId: string, direction: "up" | "down") =>
      execute("priority-move", () => commands.moveProfilePriority(profileId, direction)),
    [execute],
  );

  const setObservedAppMuted = useCallback(
    (key: string, muted: boolean) =>
      execute(muted ? "mute-app" : "unmute-app", () => commands.setObservedAppMuted(key, muted)),
    [execute],
  );

  const setAutoShowOverride = useCallback(
    (key: string, visibility: "allow" | "mute") =>
      execute("auto-show", () => commands.setAutoShowOverride(key, visibility)),
    [execute],
  );

  const saveCustom = useCallback(
    (profile: Record<string, unknown>, editing: boolean) =>
      execute("custom", () => commands.upsertCustomProfile(profile), {
        success: editing ? "Profile updated" : "Profile created",
      }),
    [execute],
  );

  const saveUniversal = useCallback(
    (app: UniversalAppDraft, editing: boolean) =>
      execute("universal", () => commands.upsertUniversalApp(app), {
        success: editing ? "Application updated" : "Application added",
      }),
    [execute],
  );

  const deleteProfile = useCallback(
    (profileId: string, success?: string) =>
      execute("delete", () => commands.deleteProfile(profileId), { success }),
    [execute],
  );

  // Onboarding completion is an ordinary persisted config update; no
  // dedicated backend command exists.
  const completeOnboarding = useCallback(() => {
    if (!state) return Promise.resolve(null);
    return execute(
      "onboarding",
      () =>
        commands.updateConfig({
          ...state.config,
          experience: { ...state.config.experience, onboardingCompleted: true },
        }),
      { quiet: true },
    );
  }, [execute, state]);

  const setStartup = useCallback(
    (enabled: boolean) =>
      execute("startup", () => commands.setStartupEnabled(enabled), {
        success: enabled ? "Startup enabled" : "Startup disabled",
      }),
    [execute],
  );

  const pause = useCallback(
    () => execute("pause", () => commands.pause(), { success: "Broadcasting paused" }),
    [execute],
  );

  const resume = useCallback(
    () => execute("resume", () => commands.resume(), { success: "Broadcasting resumed" }),
    [execute],
  );

  // No success toast: a returned command is not an acknowledgement. The
  // dashboard derives "Cleared" only from the backend's clear ack transition.
  const clearActivity = useCallback(
    () => execute("clear", () => commands.clearActivity()),
    [execute],
  );

  const reconnect = useCallback(
    () => execute("reconnect", () => commands.reconnect(), { success: "Reconnect requested" }),
    [execute],
  );

  const activateLive = useCallback(
    () =>
      execute("live", () => commands.activateLivePublication(), {
        success: "Live publication armed for this session",
      }),
    [execute],
  );

  const setLiveConsent = useCallback(
    (granted: boolean) =>
      execute("live-consent", () => commands.setLiveConsent(granted), {
        success: granted
          ? "Automatic-connection consent granted"
          : "Automatic-connection consent revoked",
      }),
    [execute],
  );

  const openTarget = useCallback(
    async (target: "portal" | "bridge" | "logs") => {
      try {
        await commands.openTarget(target);
      } catch (error) {
        notify("danger", errorMessage(error));
      }
    },
    [notify],
  );

  return {
    state,
    loading,
    loadError,
    saveStatus,
    saveError,
    devPreview: isDevPreview,
    refresh,
    actions: {
      execute,
      saveConfig,
      setMode,
      pin,
      setEnabled,
      moveProfilePriority,
      setObservedAppMuted,
      setAutoShowOverride,
      saveCustom,
      saveUniversal,
      deleteProfile,
      completeOnboarding,
      setStartup,
      pause,
      resume,
      clearActivity,
      reconnect,
      activateLive,
      setLiveConsent,
      openTarget,
    },
  };
}

export type SignalActions = ReturnType<typeof useSignal>["actions"];
