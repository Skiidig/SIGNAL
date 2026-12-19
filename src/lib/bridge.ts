import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ActivityRecapView, AutoShowVisibility, DashboardState, LogsPayload, SelectionMode, UpdateCheckResult } from "./types";
import type { UniversalApp, AppIcon, InstalledCatalogView, PreviewText } from "./types";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
export const isDevPreview = import.meta.env.DEV && !isTauri;

type MockModule = typeof import("../dev/mock");
let mockModule: MockModule | null = null;

async function mock(): Promise<MockModule | null> {
  if (!isDevPreview) return null;
  if (!mockModule) {
    mockModule = await import("../dev/mock");
    mockModule.startMock();
  }
  return mockModule;
}

export async function getDashboardState(): Promise<DashboardState> {
  const dev = await mock();
  if (dev) return dev.getMockState();
  return invoke<DashboardState>("get_dashboard_state");
}

export async function invokeCommand<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  const dev = await mock();
  if (dev) return dev.mockInvoke(command, args ?? {}) as Promise<T>;
  return invoke<T>(command, args);
}

export async function getLogs(limit = 200): Promise<LogsPayload> {
  const dev = await mock();
  if (dev) return dev.getMockLogs(limit);
  return invoke<LogsPayload>("get_logs", { limit });
}

export async function subscribeState(
  handler: (state: DashboardState) => void,
): Promise<() => void> {
  if (isDevPreview) {
    const dev = await mock();
    if (dev) return dev.subscribeMock(handler);
    return () => undefined;
  }
  const unlisten = await listen<DashboardState>("signal:state", (event) => {
    handler(event.payload);
  });
  return unlisten;
}

export const commands = {
  updateConfig: (config: DashboardState["config"]) =>
    invokeCommand<DashboardState>("update_config", { config }),
  setSelectionMode: (mode: SelectionMode) =>
    invokeCommand<DashboardState>("set_selection_mode", { mode }),
  pinProfile: (profileId: string | null) =>
    invokeCommand<DashboardState>("pin_profile", { profileId }),
  setProfileEnabled: (profileId: string, enabled: boolean) =>
    invokeCommand<DashboardState>("set_profile_enabled", { profileId, enabled }),
  moveProfilePriority: (profileId: string, direction: "up" | "down") =>
    invokeCommand<DashboardState>("move_profile_priority", { profileId, direction }),
  setObservedAppMuted: (key: string, muted: boolean) =>
    invokeCommand<DashboardState>("set_observed_app_muted", { key, muted }),
  setAutoShowOverride: (key: string, visibility: AutoShowVisibility | null) =>
    invokeCommand<DashboardState>("set_auto_show_override", { key, visibility }),
  upsertCustomProfile: (profile: Record<string, unknown>) =>
    invokeCommand<DashboardState>("upsert_custom_profile", { profile }),
  upsertUniversalApp: (app: UniversalAppDraft) =>
    invokeCommand<DashboardState>("upsert_universal_app", { app }),
  deleteProfile: (profileId: string) =>
    invokeCommand<DashboardState>("delete_profile", { profileId }),
  listInstalledApps: (force = false) =>
    invokeCommand<InstalledCatalogView>("list_installed_apps", { force }),
  getAppIcon: (key: string) => invokeCommand<AppIcon>("get_app_icon", { key }),
  sanitizeActivityPreview: (input: {
    displayName: string | null;
    activityLabel: string | null;
    details: string | null;
    state: string | null;
    largeText: string | null;
    smallText: string | null;
    buttons?: Array<{ label: string; url: string }> | null;
  }) => invokeCommand<PreviewText>("sanitize_activity_preview", input),
  activateLivePublication: () =>
    invokeCommand<DashboardState>("activate_live_publication"),
  setLiveConsent: (granted: boolean) =>
    invokeCommand<DashboardState>("set_live_consent", { granted }),
  pause: () => invokeCommand<DashboardState>("pause_broadcasting"),
  resume: () => invokeCommand<DashboardState>("resume_broadcasting"),
  clearActivity: () => invokeCommand<DashboardState>("clear_activity"),
  reconnect: () => invokeCommand<void>("reconnect_discord"),
  setStartupEnabled: (enabled: boolean) =>
    invokeCommand<DashboardState>("set_startup_enabled", { enabled }),
  getActivityRecap: () => invokeCommand<ActivityRecapView>("get_activity_recap"),
  clearActivityRecap: () => invokeCommand<ActivityRecapView>("clear_activity_recap"),
  checkForUpdates: (force = false) =>
    invokeCommand<UpdateCheckResult>("check_for_updates", { force }),
  openRelease: (url: string) => invokeCommand<void>("open_release", { url }),
  openTarget: (target: "portal" | "bridge" | "logs") =>
    invokeCommand<void>("open_target", { target }),
  quit: () => invokeCommand<void>("quit_app"),
};

export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return "Something went wrong. Try again.";
}

/** Fields the owner may edit for a universal application. Identity,
 * executable names and paths are resolved by the native runtime. */
export type UniversalAppDraft = Pick<
  UniversalApp,
  | "key"
  | "displayName"
  | "category"
  | "activityLabel"
  | "priority"
  | "details"
  | "state"
  | "showSessionTimer"
  | "artwork"
  | "iconUrl"
  | "buttons"
  | "enabled"
  | "discordAppId"
>;
