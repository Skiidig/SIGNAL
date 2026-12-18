// Production view models for the Precision Utility UI.
// These are derived from DashboardState; they never invent data and never
// become an alternate source of truth.

import type {
  ArtworkConfig,
  AppSource,
  AutoShowMode,
  AutoShowVisibility,
  CapabilityLevel,
  Category,
  ConnectionInfo,
  DashboardState,
  DetectedApp,
  IdentityConfidence,
  LogLevel,
  PresenceButton,
  RunningApp,
  SelectionMode,
  SelectionSource,
  UniversalApp,
} from "../lib/types";
import type { ShownStatus } from "./autoShow";

export interface UiRule {
  id: string;
  key: string;
  displayName: string;
  exeNames: string[];
  exeName: string;
  company: string | null;
  category: Category;
  packageFamily: string | null;
  identity: IdentityConfidence;
  source: AppSource;
  enabled: boolean;
  priority: number;
  details: string;
  state: string;
  showSessionTimer: boolean;
  bridgeSupported: boolean;
  bridgeEnabled: boolean;
  artwork: ArtworkConfig;
  iconUrl: string | null;
  buttons: PresenceButton[];
  discordAppId: string | null;
  capability: CapabilityLevel;
  activityLabel: string;
  addedAtMs: number;
  running: boolean;
  sessionStartMs: number | null;
  /** Why this rule shows or stays hidden (Smart Auto classification). */
  shownStatus: ShownStatus;
}

export interface UiRunningApp {
  key: string;
  displayName: string;
  exeName: string;
  company: string | null;
  category: Category;
  packageFamily: string | null;
  identity: IdentityConfidence;
  foreground: boolean;
  profileId: string | null;
  windowCount: number;
  processCount: number;
  configured: boolean;
  enabled: boolean;
  sessionStartMs: number | null;
  /** Why this running app shows or stays hidden (Smart Auto classification). */
  shownStatus: ShownStatus;
}

export type SettingsGroup = "general" | "discord" | "privacy";

export interface UiSettings {
  selectionMode: SelectionMode;
  pinnedProfileId: string | null;
  discordMode: "mock" | "live";
  livePublicationAvailable: boolean;
  showRunningApps: boolean;
  allowBridgeMetadata: boolean;
  showModelNames: boolean;
  showReasoning: boolean;
  showTaskState: boolean;
  switchDebounceMs: number;
  fallbackToPriority: boolean;
  /** Canonical idle/AFK pause gate (`config.idleDetection`). */
  smartAfkEnabled: boolean;
  smartAfkTimeoutMinutes: number;
  /** Canonical keys hidden from default Running views (display-only). */
  mutedApps: string[];
  autoShowMode: AutoShowMode;
  smartAutoIncludeBrowsers: boolean;
  autoShowOverrides: Record<string, AutoShowVisibility>;
  density: "compact" | "comfortable";
  reducedMotion: boolean;
  neutralArtwork: ArtworkConfig;
  /** Custom Discord Application ID override stored in config (null = built-in). */
  discordAppId: string | null;
  /** True when no custom override is stored and the built-in SIGNAL ID is in effect. */
  usingBuiltinDiscordAppId: boolean;
  /** Application ID actually used for publication (custom override or built-in). */
  effectiveDiscordAppId: string;
  clearOnExit: boolean;
  maxRunningApps: number;
  maxCatalogEntries: number;
  trayAvailable: boolean;
  liveConsentGranted: boolean;
  publisherLeaseHeld: boolean;
  competingPublisherDetected: boolean;
  ownsRuntime: boolean;
  closeToTray: boolean;
  startMinimized: boolean;
  startupEnabled: boolean;
  startupRegistered: boolean;
  startupChangeAllowed: boolean;
  automaticConnectionIntent: DashboardState["environment"]["automaticConnectionIntent"];
  logLevel: LogLevel;
  retainEntries: number;
  checkForUpdates: boolean;
}

export interface UiTrace {
  selectedRule: UiRule | null;
  selectedRunning: UiRunningApp | null;
  /**
   * Authoritative Unix-ms session start for the selected activity:
   * active PresenceSnapshot first, then synced RunningApp, then DetectedApp
   * (for CLI-only agents or when the running list is hidden).
   */
  selectedSessionStartMs: number | null;
  reason: string;
  source: SelectionSource | null;
  previewBlockedReason: string | null;
  fallbackName: string | null;
  idle: boolean;
  amwinAutoPaused: boolean;
}

export interface UiCatalogEntry {
  key: string;
  displayName: string;
  exeName: string;
  company: string;
  productName: string;
  packageFamily: string | null;
  category: Category;
  identity: IdentityConfidence;
  sourceLabel: string;
}

export interface UiToast {
  id: number;
  tone: "default" | "accent" | "warn" | "danger";
  message: string;
}

export interface UiModel {
  state: DashboardState;
  rules: UiRule[];
  runningApps: UiRunningApp[];
  settings: UiSettings;
  trace: UiTrace;
  connection: ConnectionInfo;
}

export type { AppSource, Category, DetectedApp, RunningApp, UniversalApp };
