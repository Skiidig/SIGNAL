import type {
  CapabilityLevel,
  Category,
  ConnectionInfo,
  SelectionMode,
  SelectionSource,
} from "./types";

export function formatDuration(ms: number): string {
  const safe = Math.max(0, ms);
  const totalMinutes = Math.floor(safe / 60_000);
  if (totalMinutes < 1) return "under a minute";
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  if (hours === 0) return `${minutes}m`;
  if (minutes === 0) return `${hours}h`;
  return `${hours}h ${String(minutes).padStart(2, "0")}m`;
}

export function formatClock(ms: number): string {
  // Defensive: malformed anchors must not render NaN or a negative duration.
  const safe = Number.isFinite(ms) ? Math.max(0, Math.floor(ms / 1000)) : 0;
  const hours = Math.floor(safe / 3600);
  const minutes = Math.floor((safe % 3600) / 60);
  const seconds = safe % 60;
  return `${String(hours).padStart(2, "0")}:${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
}

export function formatRelative(timestamp: number | null, reference = Date.now()): string {
  if (!timestamp) return "Never";
  const delta = Math.max(0, reference - timestamp);
  if (delta < 5_000) return "Just now";
  if (delta < 60_000) return `${Math.floor(delta / 1000)}s ago`;
  const minutes = Math.floor(delta / 60_000);
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  return `${Math.floor(hours / 24)}d ago`;
}

export function formatTime(timestamp: number | null): string {
  if (!timestamp) return "—";
  return new Date(timestamp).toLocaleTimeString(undefined, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export function maskId(id: string | null): string {
  if (!id) return "Not configured";
  if (id.length <= 6) return id;
  return `••••••••${id.slice(-4)}`;
}

export function categoryLabel(category: Category): string {
  switch (category) {
    case "agent":
      return "AI agent";
    case "development":
      return "Development";
    case "creative":
      return "Creative";
    case "browser":
      return "Browser";
    default:
      return "Other";
  }
}

export function modeLabel(mode: SelectionMode): string {
  switch (mode) {
    case "foreground":
      return "Foreground";
    case "activeAgent":
      return "Active agent";
    case "priority":
      return "Priority";
    case "pinned":
      return "Pinned";
    case "paused":
      return "Paused";
  }
}

export function agentStateLabel(app: {
  running: boolean;
  foreground: boolean;
}): string {
  if (!app.running) return "Standby";
  return app.foreground ? "In focus" : "Running";
}

export function transportUserLabel(mode: "mock" | "live"): string {
  return mode === "mock" ? "Preview mode" : "Live Discord";
}

/** Friendly connection wording that never implies preview data reached Discord. */
export function connectionUserLabel(connection: ConnectionInfo): string {
  if (connection.mode === "mock") {
    return connection.state === "error" ? "Preview needs attention" : "Preview mode";
  }
  switch (connection.state) {
    case "ready":
      return "Connected to Discord";
    case "connecting":
    case "handshaking":
      return "Connecting to Discord";
    case "backoff":
      return "Reconnecting to Discord";
    case "error":
      return "Connection needs attention";
    default:
      return connection.appIdConfigured ? "Discord offline" : "Application ID required";
  }
}

export function sourceLabel(source: SelectionSource | null): string {
  switch (source) {
    case "foreground":
      return "Foreground application";
    case "activeAgent":
      return "Active coding agent";
    case "priority":
      return "Priority order";
    case "pinned":
      return "Pinned by you";
    case "paused":
      return "Paused";
    default:
      return "No selection";
  }
}

export function capabilityDescription(level: CapabilityLevel): string {
  switch (level) {
    case "L1":
      return "Verified process detection. No app metadata is read.";
    case "L2":
      return "Verified activity metadata from a documented local surface.";
    case "L3":
      return "Verified model or session metadata from a user-installed bridge.";
  }
}

export function bridgeStatusLabel(status: string, enabled: boolean): string {
  if (!enabled) return "Off";
  switch (status) {
    case "fresh":
      return "Live metadata";
    case "stale":
      return "Stale report";
    case "invalid":
      return "Invalid report";
    case "missing":
      return "No report file";
    case "notConfigured":
      return "Waiting for bridge";
    default:
      return "Off";
  }
}

export function connectionLabel(connection: ConnectionInfo): string {
  if (connection.mode === "mock") {
    switch (connection.state) {
      case "mockReady":
        return "Preview mode";
      case "connecting":
        return "Starting preview";
      case "error":
        return "Preview needs attention";
      case "backoff":
        return "Preview restarting";
      default:
        return "Preview mode · idle";
    }
  }
  switch (connection.state) {
    case "ready":
      return "Connected to Discord";
    case "connecting":
    case "handshaking":
      return "Connecting to Discord";
    case "backoff":
      return `Reconnecting${connection.reconnectAttempt > 0 ? ` · attempt ${connection.reconnectAttempt}` : ""}`;
    case "error":
      return "Connection needs attention";
    default:
      return connection.appIdConfigured ? "Discord offline" : "Application ID required";
  }
}

export function slugify(value: string): string {
  return value
    .toLowerCase()
    .trim()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 40);
}

export function splitList(value: string): string[] {
  return value
    .split(",")
    .map((item) => item.trim())
    .filter(Boolean);
}

export function dynamicNameLabel(connection: ConnectionInfo): string {
  if (connection.mode === "mock") return "Not checked in preview mode";
  switch (connection.dynamicName) {
    case "acknowledged":
      return "Dynamic title acknowledged";
    case "unsupported":
      return "registered Discord application (dynamic title rejected)";
    default:
      return "Dynamic title requested; client support varies";
  }
}
