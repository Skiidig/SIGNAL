// Production view models for the approved Precision Utility UI.
// These are derived from DashboardState; they never invent data and never
// become an alternate source of truth.

import type {
  ArtworkConfig,
  AppSource,
  BackgroundPreviewPreferences,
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
  approvedPackageRule?: boolean;
  automaticPackageKey?: string;
  excludedFromAutomation?: boolean;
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
  /**
   * Elapsed milliseconds since the authoritative session start, derived on each
   * dashboard tick. Null when the native start is absent or invalid, so the UI
   * never claims a timer that does not exist.
   */
  elapsedMs: number | null;
}

export type SettingsGroup = "general" | "discord" | "sharing" | "privacy" | "advanced";

export interface UiSettings {
  selectionMode: SelectionMode;
  approvedAppAutomation: boolean;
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
  /** Unified idle/AFK pause: effective state of the legacy `idle` and
   * Smart AFK `idleDetection` sections (off when both are off). */
  smartAfkEnabled: boolean;
  smartAfkTimeoutMinutes: number;
  /** Canonical keys hidden from default Running views (display-only). */
  mutedApps: string[];
  density: "compact" | "comfortable";
  reducedMotion: boolean;
  neutralArtwork: ArtworkConfig;
  discordAppId: string | null;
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
  backgroundPreview: BackgroundPreviewPreferences;
  automaticConnectionIntent: DashboardState["environment"]["automaticConnectionIntent"];
  detectAmwin: boolean;
  autoPauseWithAmwin: boolean;
  logLevel: LogLevel;
  retainEntries: number;
  reconnectInitialMs: number;
  reconnectMaxMs: number;
  jitterPercent: number;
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
  selectedElapsedMs: number | null;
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
