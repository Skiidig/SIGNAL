import type { Category, PresenceButton } from "../../../lib/types";
import type { UiRule } from "../../types";

export type AppsTab = "running" | "installed" | "configured";
export type EligibilityFilter = "all" | "enabled" | "disabled" | "detected";
export type CategoryFilter = "all" | Category;

/** "All categories" passes everything; otherwise an exact category match. */
export function matchesCategoryFilter(filter: CategoryFilter, category: Category): boolean {
  return filter === "all" || filter === category;
}

export type PendingNavigation =
  | { kind: "rule"; ruleId: string }
  | { kind: "custom" }
  | { kind: "closeDrawer" };

export type SanitizedDraft = {
  displayName: string;
  details: string;
  state: string;
  largeText: string;
  smallText: string;
  status: "pending" | "ready" | "error";
};

export const emptySanitizedDraft: SanitizedDraft = {
  displayName: "",
  details: "",
  state: "",
  largeText: "",
  smallText: "",
  status: "ready",
};

/** Raw identity of an app that has no saved SIGNAL rule yet. */
export interface NewRuleSource {
  key: string;
  displayName: string;
  exeName: string;
  company: string;
  category: Category;
  packageFamily: string | null;
  identity: UiRule["identity"];
}

/** Fields accepted by the custom-rule creation flow. */
export interface CustomRuleDraftInput {
  displayName: string;
  exeName: string;
  pathContains: string;
  excludePath: string;
  category: Category;
  priority: number;
  iconUrl?: string;
  buttons?: PresenceButton[];
}
