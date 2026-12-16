// Deterministic, local-only suggestions for the Configure/Quick add flow.
// These are generic category descriptions, never observed user activity.
import type { ArtworkConfig, Category } from "../lib/types";

export interface SmartDefaultInput {
  key: string;
  displayName: string;
  exeName: string;
  category: Category;
  company?: string | null;
  packageFamily?: string | null;
}

export interface SmartDefaultSuggestion {
  displayName: string;
  category: Category;
  activityLabel: string;
  details: string;
  priority: number;
  artwork: ArtworkConfig;
}

type Suggestion = { category: Category; activityLabel: string };

const curatedByExe: Record<string, Suggestion> = {
  "code.exe": { category: "development", activityLabel: "Writing code" },
  "code - insiders.exe": { category: "development", activityLabel: "Writing code" },
  "devenv.exe": { category: "development", activityLabel: "Writing code" },
  "cursor.exe": { category: "development", activityLabel: "Writing code" },
  "zed.exe": { category: "development", activityLabel: "Writing code" },
  "idea64.exe": { category: "development", activityLabel: "Writing code" },
  "pycharm64.exe": { category: "development", activityLabel: "Writing code" },
  "sublime_text.exe": { category: "development", activityLabel: "Writing code" },
  "figma.exe": { category: "creative", activityLabel: "Designing" },
  "photoshop.exe": { category: "creative", activityLabel: "Editing images" },
  "illustrator.exe": { category: "creative", activityLabel: "Designing" },
  "blender.exe": { category: "creative", activityLabel: "Creating in Blender" },
  "acad.exe": { category: "creative", activityLabel: "Drafting & design" },
  "autocad.exe": { category: "creative", activityLabel: "Drafting & design" },
  "fusion360.exe": { category: "creative", activityLabel: "Drafting & design" },
  "winword.exe": { category: "other", activityLabel: "Working on documents" },
  "excel.exe": { category: "other", activityLabel: "Working on spreadsheets" },
  "powerpnt.exe": { category: "other", activityLabel: "Working on slides" },
  "obsidian.exe": { category: "other", activityLabel: "Writing" },
  "notion.exe": { category: "other", activityLabel: "Writing" },
  "chrome.exe": { category: "browser", activityLabel: "Browsing the web" },
  "msedge.exe": { category: "browser", activityLabel: "Browsing the web" },
  "firefox.exe": { category: "browser", activityLabel: "Browsing the web" },
  "brave.exe": { category: "browser", activityLabel: "Browsing the web" },
  "zen.exe": { category: "browser", activityLabel: "Browsing the web" },
  "arc.exe": { category: "browser", activityLabel: "Browsing the web" },
  "comet.exe": { category: "browser", activityLabel: "Browsing the web" },
  "spotify.exe": { category: "other", activityLabel: "Listening to media" },
  "applemusic.exe": { category: "other", activityLabel: "Listening to media" },
  "vlc.exe": { category: "other", activityLabel: "Listening to media" },
  "discord.exe": { category: "other", activityLabel: "Chatting" },
  "whatsapp.exe": { category: "other", activityLabel: "Messaging" },
  "whatsapp.root.exe": { category: "other", activityLabel: "Messaging" },
  "opencode.exe": { category: "agent", activityLabel: "AI coding agent" },
  "codex.exe": { category: "agent", activityLabel: "AI coding agent" },
  "chatgpt.exe": { category: "agent", activityLabel: "AI coding agent" },
  "antigravity.exe": { category: "agent", activityLabel: "AI coding agent" },
  "hermes agent.exe": { category: "agent", activityLabel: "AI coding agent" },
  "command code.exe": { category: "agent", activityLabel: "AI coding agent" },
  "claude.exe": { category: "agent", activityLabel: "AI coding agent" },
};

const categoryFallback: Record<Category, string> = {
  agent: "AI coding agent",
  browser: "Browsing the web",
  development: "Writing code",
  creative: "Creating",
  other: "Using application",
};

export function resolveSmartDefaults(input: SmartDefaultInput): SmartDefaultSuggestion {
  const exe = input.exeName.trim().toLowerCase();
  const curated = curatedByExe[exe];
  const category =
    curated?.category ?? (input.category !== "other" ? input.category : "other");
  const activityLabel = curated?.activityLabel ?? categoryFallback[category];
  return {
    displayName: cleanSuggestionName(input.displayName) || nameFromExe(input.exeName),
    category,
    activityLabel,
    details: "",
    priority: 10,
    artwork: {
      largeImage: "signal_neutral",
      largeText: null,
      smallImage: null,
      smallText: null,
    },
  };
}

function cleanSuggestionName(value: string): string {
  return value
    .replace(/[\u0000-\u001f\u007f]/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 64);
}

function nameFromExe(value: string): string {
  const stem = value
    .trim()
    .replace(/\.exe$/i, "")
    .replace(/[_-]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (!stem) return "Application";
  return stem
    .split(" ")
    .filter(Boolean)
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join(" ")
    .slice(0, 64);
}
