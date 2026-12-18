import { describe, expect, it } from "vitest";
import type { Category } from "../../../lib/types";
import { matchesCategoryFilter, type CategoryFilter } from "./types";

// The catalog stays at exactly these five categories as it grows (14 -> 65
// built-ins); the Applications category filter must partition by them.
const ALL_CATEGORIES: Category[] = ["agent", "development", "creative", "browser", "other"];

describe("matchesCategoryFilter", () => {
  it("passes every category for the all filter", () => {
    for (const category of ALL_CATEGORIES) {
      expect(matchesCategoryFilter("all", category)).toBe(true);
    }
  });

  it.each(ALL_CATEGORIES)("matches only itself for the %s filter", (selected) => {
    for (const category of ALL_CATEGORIES) {
      expect(matchesCategoryFilter(selected as CategoryFilter, category)).toBe(category === selected);
    }
  });

  it("partitions a mixed catalog slice by category, including Browser", () => {
    const entries: Array<{ name: string; category: Category }> = [
      { name: "OpenCode", category: "agent" },
      { name: "Visual Studio Code", category: "development" },
      { name: "Blender", category: "creative" },
      { name: "Zen Browser", category: "browser" },
      { name: "Google Chrome", category: "browser" },
      { name: "Microsoft Edge", category: "browser" },
      { name: "Comet", category: "browser" },
      { name: "Notepad", category: "other" },
    ];

    const namesFor = (filter: CategoryFilter) =>
      entries.filter((entry) => matchesCategoryFilter(filter, entry.category)).map((e) => e.name);

    expect(namesFor("all")).toHaveLength(entries.length);
    expect(namesFor("agent")).toEqual(["OpenCode"]);
    expect(namesFor("development")).toEqual(["Visual Studio Code"]);
    expect(namesFor("creative")).toEqual(["Blender"]);
    expect(namesFor("browser")).toEqual([
      "Zen Browser",
      "Google Chrome",
      "Microsoft Edge",
      "Comet",
    ]);
    expect(namesFor("other")).toEqual(["Notepad"]);
  });
});
