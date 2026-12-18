import { cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { PresenceSnapshot } from "../lib/types";
import type { UiRule } from "./types";

const { getAppIcon } = vi.hoisted(() => ({ getAppIcon: vi.fn() }));

vi.mock("../lib/bridge", () => ({
  commands: { getAppIcon },
}));

import { DiscordPreviewCard } from "./DiscordPreviewCard";

const ZEN_TIER2_URL =
  "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/zen-browser.png";
const CHROME_TIER2_URL =
  "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/chrome.png";

function makeRule(overrides: Partial<UiRule> = {}): UiRule {
  return {
    id: "zen-browser",
    key: "exe:zen.exe",
    displayName: "Zen Browser",
    exeNames: ["zen.exe"],
    exeName: "zen.exe",
    company: "Zen Browser",
    category: "browser",
    packageFamily: null,
    identity: "verifiedMetadata",
    source: "builtin",
    enabled: true,
    priority: 10,
    details: "Browsing",
    state: "",
    showSessionTimer: false,
    bridgeSupported: false,
    bridgeEnabled: false,
    artwork: {
      largeImage: ZEN_TIER2_URL,
      largeText: "Zen Browser",
      smallImage: null,
      smallText: null,
    },
    iconUrl: null,
    buttons: [],
    discordAppId: null,
    capability: "L1",
    activityLabel: "Browsing",
    addedAtMs: 0,
    running: true,
    sessionStartMs: null,
    shownStatus: "explicit",
    ...overrides,
  };
}

function makePresence(overrides: Partial<PresenceSnapshot> = {}): PresenceSnapshot {
  return {
    profileId: "chrome",
    displayName: "Google Chrome",
    category: "browser",
    capability: "L1",
    activity: {
      name: "Google Chrome",
      details: "Browsing",
      assets: { largeImage: CHROME_TIER2_URL, largeText: "Google Chrome" },
    },
    discordAppId: null,
    source: "foreground",
    sessionStartMs: 0,
    updatedAtMs: 0,
    model: null,
    reasoning: null,
    ...overrides,
  };
}

describe("DiscordPreviewCard Tier2 https artwork fallback", () => {
  afterEach(() => {
    cleanup();
    // No extracted exe icon available: AppIcon must degrade to a monogram.
    getAppIcon.mockResolvedValue({ key: "exe:zen.exe", dataUrl: null, width: 0, height: 0 });
  });

  it("shows the Tier2 https large image before any load failure (draft rule)", () => {
    const { container } = render(
      <DiscordPreviewCard rule={makeRule()} startMs={null} mode="foreground" isDraft showTimer={false} />,
    );
    const img = container.querySelector("img.discord-large-art");
    expect(img?.getAttribute("src")).toBe(ZEN_TIER2_URL);
  });

  it("replaces a failed Tier2 https draft image with the AppIcon monogram, no broken img", () => {
    const { container } = render(
      <DiscordPreviewCard rule={makeRule()} startMs={null} mode="foreground" isDraft showTimer={false} />,
    );
    const img = container.querySelector("img.discord-large-art");
    expect(img).not.toBeNull();
    fireEvent.error(img!);

    expect(container.querySelector(".discord-large-art")).toBeNull();
    expect(container.querySelector(".discord-art-frame img")).toBeNull();
    const fallback = container.querySelector(".app-icon-box");
    expect(fallback).not.toBeNull();
    expect(fallback?.textContent).toContain("ZE");
  });

  it("replaces a failed Tier2 https presence image with an AppIcon monogram, no broken img", () => {
    const { container } = render(
      <DiscordPreviewCard
        presence={makePresence()}
        startMs={null}
        mode="foreground"
        showTimer={false}
      />,
    );
    const img = container.querySelector("img.discord-large-art");
    expect(img?.getAttribute("src")).toBe(CHROME_TIER2_URL);
    fireEvent.error(img!);

    expect(container.querySelector(".discord-large-art")).toBeNull();
    expect(container.querySelector(".discord-art-frame img")).toBeNull();
    const fallback = container.querySelector(".app-icon-box");
    expect(fallback).not.toBeNull();
    expect(fallback?.textContent).toContain("GO");
  });

  it("retries the preview when the artwork URL changes after a failure", () => {
    const { container, rerender } = render(
      <DiscordPreviewCard rule={makeRule()} startMs={null} mode="foreground" isDraft showTimer={false} />,
    );
    fireEvent.error(container.querySelector("img.discord-large-art")!);
    expect(container.querySelector(".discord-large-art")).toBeNull();

    rerender(
      <DiscordPreviewCard
        rule={makeRule({
          id: "chrome",
          key: "exe:chrome.exe",
          displayName: "Google Chrome",
          exeNames: ["chrome.exe"],
          exeName: "chrome.exe",
          artwork: {
            largeImage: CHROME_TIER2_URL,
            largeText: "Google Chrome",
            smallImage: null,
            smallText: null,
          },
        })}
        startMs={null}
        mode="foreground"
        isDraft
        showTimer={false}
      />,
    );

    expect(container.querySelector("img.discord-large-art")?.getAttribute("src")).toBe(
      CHROME_TIER2_URL,
    );
  });
});
