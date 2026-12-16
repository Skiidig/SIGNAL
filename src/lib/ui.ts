/**
 * Frontend-only navigation contracts shared by the shell and views.
 * These are intentionally separate from the backend serde contracts in types.ts.
 */

export type View = "overview" | "applications" | "settings" | "diagnostics";

/**
 * User-intent settings groups. Internal ids stay stable so deep links from
 * Overview continue to work; labels are defined by the Settings view.
 */
export type SettingsTab =
  | "connection"
  | "sharing"
  | "privacy"
  | "behavior"
  | "advanced";
