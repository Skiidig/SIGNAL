// Mirrors the serde types in crates/signal-core and src-tauri/src/state.rs.
// Keep field names in sync; the backend is the source of truth.

export type CapabilityLevel = "L1" | "L2" | "L3";
export type Category = "agent" | "development" | "creative" | "browser" | "other";
export type SelectionMode = "foreground" | "activeAgent" | "priority" | "pinned" | "paused";
export type SelectionSource = "foreground" | "activeAgent" | "priority" | "pinned" | "paused";
export type ConnectionState =
  | "disconnected"
  | "connecting"
  | "ready"
  | "backoff"
  | "mockReady"
  | "error";
export type TransportMode = "mock" | "live";
export type AutoShowMode = "manual" | "smart";
export type AutoShowVisibility = "allow" | "mute";
/** Official SIGNAL public Discord Application ID (built-in default). Mirrors
 * `DEFAULT_DISCORD_APPLICATION_ID` in crates/signal-core/src/config.rs. */
export const DEFAULT_DISCORD_APPLICATION_ID = "1577898853691293777";
export type DynamicNameStatus = "unknown" | "acknowledged" | "unsupported";
export type LogLevel = "error" | "warn" | "info" | "debug";
export type Density = "comfortable" | "compact";
export type MotionPreference = "system" | "reduced";
export type IssueSeverity = "warning" | "error";
export type AppSource = "builtin" | "universal" | "custom";
export type IdentityConfidence =
  | "verifiedPackage"
  | "verifiedMetadata"
  | "basenameOnly"
  | "unresolved";

export interface ActivityTimestamps {
  start?: number;
  end?: number;
}

export interface ActivityAssets {
  largeImage?: string;
  largeText?: string;
  smallImage?: string;
  smallText?: string;
}

export interface ActivityButton {
  label: string;
  url: string;
}

export interface PresenceButton {
  label: string;
  url: string;
}

export interface Activity {
  /** Undocumented local-RPC title; omitted for the registered Discord application. */
  name?: string;
  details?: string;
  state?: string;
  timestamps?: ActivityTimestamps;
  assets?: ActivityAssets;
  buttons?: ActivityButton[];
  instance?: boolean;
  type?: number;
}

export interface PresenceSnapshot {
  profileId: string;
  displayName: string;
  category: Category;
  capability: CapabilityLevel;
  activity: Activity;
  discordAppId: string | null;
  source: SelectionSource;
  sessionStartMs: number;
  updatedAtMs: number;
  model: string | null;
  reasoning: string | null;
}

export interface DetectedApp {
  profileId: string;
  displayName: string;
  category: Category;
  activityLabel: string;
  capability: CapabilityLevel;
  bridgeSupported: boolean;
  bridgeEnabled: boolean;
  enabled: boolean;
  priority: number;
  running: boolean;
  processCount: number;
  sessionStartMs: number | null;
  foreground: boolean;
  bridged: boolean;
  bridgeStatus: string;
  integration: string;
  integrationConfigured: boolean;
  recommendedArtworkKey: string | null;
  appKey: string | null;
  source: AppSource;
}

/** An observed, user-facing application. Never publication consent. */
export interface RunningApp {
  key: string;
  displayName: string;
  exeName: string;
  category: Category;
  configured: boolean;
  enabled: boolean;
  profileId: string | null;
  source: AppSource;
  windowCount: number;
  processCount: number;
  foreground: boolean;
  sessionStartMs: number | null;
  packageFamily: string | null;
  identity: IdentityConfidence;
}

export interface UniversalApp {
  key: string;
  displayName: string;
  exeNames: string[];
  packageFamily: string | null;
  company: string | null;
  installDirHint: string | null;
  category: Category;
  activityLabel: string;
  enabled: boolean;
  priority: number;
  discordAppId: string | null;
  details: string | null;
  state: string | null;
  showSessionTimer: boolean;
  artwork: ArtworkConfig;
  iconUrl?: string | null;
  buttons?: PresenceButton[];
  addedAtMs: number;
}

export interface DiscoveryConfig {
  showRunningApps: boolean;
  maxRunningApps: number;
  maxCatalogEntries: number;
}

export interface ExperienceConfig {
  onboardingCompleted: boolean;
}

export type CatalogSource = "startMenu" | "registry";

export interface CatalogEntry {
  key: string;
  displayName: string;
  exeName: string;
  company: string;
  productName: string;
  packageFamily: string | null;
  source: CatalogSource;
}

export interface InstalledCatalogView {
  entries: CatalogEntry[];
  scannedAtMs: number;
  partial: boolean;
  skipped: number;
  errors: number;
  error: string | null;
}

export interface AppIcon {
  key: string;
  dataUrl: string | null;
  width: number;
  height: number;
}

export interface PreviewText {
  displayName: string | null;
  details: string | null;
  state: string | null;
  largeText: string | null;
  smallText: string | null;
  /** Sanitized presence buttons, when the backend returns them. Absent on
   * older backends; callers must not fall back to raw draft buttons. */
  buttons?: PresenceButton[] | null;
}

export interface ArtworkConfig {
  largeImage: string | null;
  largeText: string | null;
  smallImage: string | null;
  smallText: string | null;
}

export interface ProfileOverride {
  enabled: boolean | null;
  priority: number | null;
  discordAppId: string | null;
  details: string | null;
  state: string | null;
  showSessionTimer: boolean | null;
  artwork: ArtworkConfig;
  iconUrl?: string | null;
  buttons?: PresenceButton[];
  bridgeEnabled: boolean;
  /** True when artwork fields were saved, including an intentional clear. */
  artworkConfigured?: boolean;
}

export interface CustomProfile {
  id: string;
  displayName: string;
  processNames: string[];
  pathContains: string[];
  excludePathContains: string[];
  category: Category;
  activityLabel: string;
  enabled: boolean;
  priority: number;
  discordAppId: string | null;
  details: string | null;
  state: string | null;
  showSessionTimer: boolean;
  artwork: ArtworkConfig;
  iconUrl?: string | null;
  buttons?: PresenceButton[];
}

export interface DiscordConfig {
  mode: TransportMode;
  appId: string | null;
  clearOnExit: boolean;
  neutralArtwork: ArtworkConfig;
}

export interface SelectionConfig {
  mode: SelectionMode;
  pinnedProfileId: string | null;
  switchDebounceMs: number;
  fallbackToPriority: boolean;
}

/** Canonical idle/AFK pause gate. Backend default: disabled, 15 minutes. */
export interface IdleDetectionConfig {
  enabled: boolean;
  timeoutMinutes: number;
}

export interface RecapAppTotal {
  appId: string;
  label: string;
  seconds: number;
}

export interface RecapDayTotal {
  date: string;
  seconds: number;
  apps: RecapAppTotal[];
}

/** Offline local recap view. Only app IDs, display labels, dates and seconds. */
export interface ActivityRecapView {
  todaySeconds: number;
  last7Seconds: number;
  days: RecapDayTotal[];
  appsToday: RecapAppTotal[];
  appsLast7: RecapAppTotal[];
}

export interface PrivacyConfig {
  showModelNames: boolean;
  showReasoning: boolean;
  showTaskState: boolean;
  allowBridgeMetadata: boolean;
  richContextEnabled: boolean;
  showProjectName: boolean;
  showFileName: boolean;
  showActivityDetail: boolean;
}

export interface ReconnectConfig {
  initialDelayMs: number;
  maxDelayMs: number;
  jitterPercent: number;
}

export interface TrayConfig {
  closeToTray: boolean;
  startMinimized: boolean;
}

export interface StartupConfig {
  enabled: boolean;
}

export interface CompatibilityConfig {
  autoPauseWithAmwin: boolean;
}

export interface AppearanceConfig {
  density: Density;
  motion: MotionPreference;
}

export interface DiagnosticsConfig {
  logLevel: LogLevel;
  retainEntries: number;
}

export interface Config {
  version: number;
  discord: DiscordConfig;
  selection: SelectionConfig;
  idleDetection: IdleDetectionConfig;
  privacy: PrivacyConfig;
  reconnect: ReconnectConfig;
  tray: TrayConfig;
  startup: StartupConfig;
  compatibility: CompatibilityConfig;
  appearance: AppearanceConfig;
  diagnostics: DiagnosticsConfig;
  profileOverrides: Record<string, ProfileOverride>;
  customProfiles: CustomProfile[];
  universalApps: UniversalApp[];
  /** Canonical keys hidden from default Running views (display-only). */
  mutedApps: string[];
  /** Smart Auto policy. Missing in legacy configs; defaults to "manual". */
  autoShowMode: AutoShowMode;
  /** Whether Smart Auto may auto-show browsers. Defaults to false. */
  smartAutoIncludeBrowsers: boolean;
  /** Explicit per-app Smart Auto decisions by profile id or canonical key. */
  autoShowOverrides: Record<string, AutoShowVisibility>;
  discovery: DiscoveryConfig;
  experience: ExperienceConfig;
  checkForUpdates: boolean;
}

export interface ConfigIssue {
  field: string;
  message: string;
  severity: IssueSeverity;
}

export type UpdateStatus = "upToDate" | "updateAvailable" | "unavailable";

export interface UpdateCheckResult {
  available: boolean;
  status: UpdateStatus;
  currentVersion: string;
  latestVersion: string | null;
  releaseUrl: string | null;
  checkedAt: number | null;
}

export interface ConnectionInfo {
  state: ConnectionState;
  mode: TransportMode;
  appIdConfigured: boolean;
  connectedAppId: string | null;
  lastError: string | null;
  nextAttemptAt: number | null;
  queued: boolean;
  rateLimited: boolean;
  reconnectAttempt: number;
  lastSentAt: number | null;
  /** True while a requested activity clear is outstanding and not yet acknowledged. */
  clearPending: boolean;
  /**
   * True when the clear could not be confirmed (disconnected or failed); it needs
   * a retry. When true, clearPending is also true.
   */
  clearUnconfirmed: boolean;
  /** Unix milliseconds when the outstanding user clear was requested, or null. */
  clearRequestedAt: number | null;
  /** Unix milliseconds of the last transport-acknowledged clear, or null if none. */
  clearAckAt: number | null;
  /** Unix milliseconds of the last user clear that was a no-op because nothing was published. */
  clearNoopAt: number | null;
  /**
   * True while the current configuration revision has not yet been fully
   * reconciled with Discord (queued, in flight, or unacknowledged publication).
   * Normal during updates; not an error by itself.
   */
  publicationPending: boolean;
  /** Discord's acknowledgement state for the undocumented dynamic title. */
  dynamicName: DynamicNameStatus;
  /** Display identity of the last acknowledged activity, while Discord may
   * still hold it; absent/null before the first acknowledgement or after a
   * clear is acknowledged. */
  lastAckedName?: string | null;
}

export interface SelectionInfo {
  mode: SelectionMode;
  pinnedProfileId: string | null;
  currentProfileId: string | null;
  source: SelectionSource | null;
  reason: string;
  idle: boolean;
  amwinAutoPaused: boolean;
}

export interface EnvironmentInfo {
  discordDetected: boolean;
  amwinDetected: boolean;
  startupRegistered: boolean;
  bridgeDirectoryDisplay: string;
  version: string;
  publicationScope: string;
  livePublicationAvailable: boolean;
  liveConsentGranted: boolean;
  liveConsentAppId: string | null;
  publisherLeaseHeld: boolean;
  competingPublisherDetected: boolean;
  ownsRuntime: boolean;
  trayAvailable: boolean;
  startupChangeAllowed: boolean;
  automaticConnectionIntent: "off" | "unavailable" | "withheld" | "waitingForObservation" | "eligible";
  dataDirectoryDisplay: string;
}

export interface Timestamps {
  lastDetectionAt: number | null;
  lastUpdateAt: number | null;
}

export interface DashboardState {
  config: Config;
  configIssues: ConfigIssue[];
  connection: ConnectionInfo;
  presence: PresenceSnapshot | null;
  selection: SelectionInfo;
  detected: DetectedApp[];
  running: RunningApp[];
  environment: EnvironmentInfo;
  timestamps: Timestamps;
}

export interface LogEntry {
  atMs: number;
  level: LogLevel;
  scope: string;
  message: string;
}

export interface LogsPayload {
  entries: LogEntry[];
  fileDisplay: string;
  logLevel: LogLevel;
}
