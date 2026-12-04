import { useCallback, useEffect, useRef, useState } from "react";
import {
  commands,
  errorMessage,
  getDashboardState,
  isDevPreview,
  subscribeState,
} from "../lib/bridge";
import type { Config, DashboardState, SelectionMode } from "../lib/types";
import { useToast } from "../components/ui";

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
        if (options.success) notify("success", options.success);
        return next as DashboardState | void;
      } catch (error) {
        const message = errorMessage(error);
        setSaveStatus("error");
        setSaveError(message);
        if (!options.quiet) notify("error", message);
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

  const setPriority = useCallback(
    (profileId: string, priority: number) =>
      execute("priority", () => commands.setProfilePriority(profileId, priority)),
    [execute],
  );

  const saveCustom = useCallback(
    (profile: Record<string, unknown>, editing: boolean) =>
      execute("custom", () => commands.upsertCustomProfile(profile), {
        success: editing ? "Profile updated" : "Profile created",
      }),
    [execute],
  );

  const deleteCustom = useCallback(
    (profileId: string) =>
      execute("delete", () => commands.deleteCustomProfile(profileId), {
        success: "Profile removed",
      }),
    [execute],
  );

  const setBridge = useCallback(
    (profileId: string, enabled: boolean) =>
      execute("bridge", () => commands.setBridgeEnabled(profileId, enabled)),
    [execute],
  );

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

  const openPortal = useCallback(async () => {
    try {
      await commands.openDiscordPortal();
    } catch (error) {
      notify("error", errorMessage(error));
    }
  }, [notify]);

  const openBridgeFolder = useCallback(async () => {
    try {
      await commands.openBridgeFolder();
    } catch (error) {
      notify("error", errorMessage(error));
    }
  }, [notify]);

  const openLogFolder = useCallback(async () => {
    try {
      await commands.openLogFolder();
    } catch (error) {
      notify("error", errorMessage(error));
    }
  }, [notify]);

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
      setPriority,
      saveCustom,
      deleteCustom,
      setBridge,
      setStartup,
      pause,
      resume,
      clearActivity,
      reconnect,
      openPortal,
      openBridgeFolder,
      openLogFolder,
    },
  };
}

export type SignalActions = ReturnType<typeof useSignal>["actions"];
