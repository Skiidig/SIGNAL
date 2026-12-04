// Mirrors the serde types in crates/signal-core and src-tauri/src/state.rs.
// Keep field names in sync; the backend is the source of truth.

export type CapabilityLevel = "L1" | "L2" | "L3";
export type Category = "agent" | "development" | "creative" | "browser" | "other";
export type SelectionMode = "foreground" | "activeAgent" | "priority" | "pinned" | "paused";
export type SelectionSource = "foreground" | "activeAgent" | "priority" | "pinned" | "paused";
export type ConnectionState =
  | "disconnected"
  | "connecting"
  | "handshaking"
  | "ready"
  | "backoff"
  | "mockReady"
  | "error";
export type TransportMode = "mock" | "live";
export type DynamicNameStatus = "unknown" | "acknowledged" | "unsupported";
export type LogLevel = "error" | "warn" | "info" | "debug";
export type Density = "comfortable" | "compact";
export type MotionPreference = "system" | "reduced";
export type IssueSeverity = "warning" | "error";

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

export interface IdleConfig {
  enabled: boolean;
  timeoutSecs: number;
}

export interface PrivacyConfig {
  showModelNames: boolean;
  showReasoning: boolean;
  showTaskState: boolean;
  allowBridgeMetadata: boolean;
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
  detectAmwin: boolean;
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
  idle: IdleConfig;
  privacy: PrivacyConfig;
  reconnect: ReconnectConfig;
  tray: TrayConfig;
  startup: StartupConfig;
  compatibility: CompatibilityConfig;
  appearance: AppearanceConfig;
  diagnostics: DiagnosticsConfig;
  profileOverrides: Record<string, ProfileOverride>;
  customProfiles: CustomProfile[];
}

export interface ConfigIssue {
  field: string;
  message: string;
  severity: IssueSeverity;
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
