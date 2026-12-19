import { cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ConnectionInfo, PresenceSnapshot } from "../lib/types";
import type { UiRule } from "./types";

const { getAppIcon } = vi.hoisted(() => ({ getAppIcon: vi.fn() }));

vi.mock("../lib/bridge", () => ({
  commands: { getAppIcon },
}));

import { DiscordPreviewCard, isActivityDelivered } from "./DiscordPreviewCard";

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

  it("resolves Tier2 https large art to the bundled local icon (draft rule)", () => {
    const { container } = render(
      <DiscordPreviewCard rule={makeRule()} startMs={null} mode="foreground" isDraft showTimer={false} />,
    );
    const img = container.querySelector("img.discord-large-art");
    // Local-first: the bundled copy wins over the jsDelivr CDN original.
    expect(img?.getAttribute("src")).toBe("/assets/icons/zen-browser.png");
    expect(img?.getAttribute("src")).not.toBe(ZEN_TIER2_URL);
  });

  it("replaces a failed local-first draft image with the bundled list icon, no broken img", () => {
    const { container } = render(
      <DiscordPreviewCard rule={makeRule()} startMs={null} mode="foreground" isDraft showTimer={false} />,
    );
    const img = container.querySelector("img.discord-large-art");
    expect(img).not.toBeNull();
    fireEvent.error(img!);

    expect(container.querySelector(".discord-large-art")).toBeNull();
    // Offline-safe bundled Tier-2 icon (not a text monogram, not the CDN URL).
    const fallbackImg = container.querySelector(".app-icon-box img.app-icon-img");
    expect(fallbackImg?.getAttribute("src")).toBe("/assets/icons/zen-browser.png");
  });

  it("replaces a failed local-first presence image with the bundled list icon, no broken img", () => {
    const { container } = render(
      <DiscordPreviewCard
        presence={makePresence()}
        startMs={null}
        mode="foreground"
        showTimer={false}
      />,
    );
    const img = container.querySelector("img.discord-large-art");
    expect(img?.getAttribute("src")).toBe("/assets/icons/chrome.png");
    fireEvent.error(img!);

    expect(container.querySelector(".discord-large-art")).toBeNull();
    const fallbackImg = container.querySelector(".app-icon-box img.app-icon-img");
    expect(fallbackImg?.getAttribute("src")).toBe("/assets/icons/chrome.png");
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
      "/assets/icons/chrome.png",
    );
  });

  it("routes small art through the local-first resolver instead of dropping custom-ID URLs", () => {
    const { container } = render(
      <DiscordPreviewCard
        presence={makePresence({
          activity: {
            name: "Google Chrome",
            details: "Browsing",
            assets: {
              largeImage: CHROME_TIER2_URL,
              largeText: "Google Chrome",
              smallImage:
                "https://cdn.jsdelivr.net/gh/Skiidig/SIGNAL@main/assets/discord-icons/app_vscode.png",
              smallText: "Visual Studio Code",
            },
          },
        })}
        startMs={null}
        mode="foreground"
        showTimer={false}
      />,
    );
    // Previously smallSrc only accepted authorized keys, so this custom-ID
    // CDN URL was silently dropped.
    expect(container.querySelector("img.discord-small-art")?.getAttribute("src")).toBe(
      "/assets/agents/vscode.png",
    );
  });

  it("passes custom remote small art through with referrerPolicy=no-referrer", () => {
    const { container } = render(
      <DiscordPreviewCard
        presence={makePresence({
          activity: {
            name: "Google Chrome",
            details: "Browsing",
            assets: {
              largeImage: CHROME_TIER2_URL,
              smallImage: "https://example.com/small.png",
              smallText: "Custom small",
            },
          },
        })}
        startMs={null}
        mode="foreground"
        showTimer={false}
      />,
    );
    const small = container.querySelector<HTMLImageElement>("img.discord-small-art");
    expect(small?.getAttribute("src")).toBe("https://example.com/small.png");
    expect(small?.getAttribute("referrerpolicy")).toBe("no-referrer");
    // Resolved local art needs no referrer suppression.
    const large = container.querySelector<HTMLImageElement>("img.discord-large-art");
    expect(large?.getAttribute("referrerpolicy")).not.toBe("no-referrer");
  });

  it("loads a custom remote iconUrl with referrerPolicy=no-referrer", () => {
    const { container } = render(
      <DiscordPreviewCard
        rule={makeRule({
          artwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
          iconUrl: "https://example.com/custom-icon.png",
        })}
        startMs={null}
        mode="foreground"
        isDraft
        showTimer={false}
      />,
    );
    const img = container.querySelector<HTMLImageElement>("img.discord-large-art");
    expect(img?.getAttribute("src")).toBe("https://example.com/custom-icon.png");
    expect(img?.getAttribute("referrerpolicy")).toBe("no-referrer");
  });

  it("uses appKey/exeName props for the presence icon fallback", () => {
    const presence = makePresence({
      profileId: "unknown-profile",
      displayName: "Mystery App",
      activity: {
        name: "Mystery App",
        details: "Browsing",
        assets: { largeImage: "owner_custom_key", largeText: "Mystery App" },
      },
    });
    const { container, rerender } = render(
      <DiscordPreviewCard
        presence={presence}
        appKey="exe:zen.exe"
        exeName="zen.exe"
        startMs={null}
        mode="foreground"
        showTimer={false}
      />,
    );
    expect(
      container.querySelector(".app-icon-box img.app-icon-img")?.getAttribute("src"),
    ).toBe("/assets/icons/zen-browser.png");

    // Without those props the same presence degrades to a monogram.
    rerender(
      <DiscordPreviewCard
        presence={presence}
        startMs={null}
        mode="foreground"
        showTimer={false}
      />,
    );
    expect(container.querySelector(".app-icon-box img")).toBeNull();
    expect(container.querySelector(".app-icon-box")?.textContent).toContain("MY");
  });
});

describe("isActivityDelivered delivery honesty", () => {
  function makeConnection(overrides: Partial<ConnectionInfo> = {}): ConnectionInfo {
    return {
      state: "ready",
      mode: "live",
      appIdConfigured: true,
      connectedAppId: "123456789012345678",
      lastError: null,
      nextAttemptAt: null,
      queued: false,
      rateLimited: false,
      reconnectAttempt: 0,
      lastSentAt: 2_000,
      clearPending: false,
      clearUnconfirmed: false,
      clearRequestedAt: null,
      clearAckAt: null,
      clearNoopAt: null,
      publicationPending: false,
      dynamicName: "unknown",
      ...overrides,
    };
  }

  const presence = makePresence({
    discordAppId: "123456789012345678",
    updatedAtMs: 1_000,
  });

  it("is delivered only for a settled live connection", () => {
    expect(isActivityDelivered(makeConnection(), presence, "foreground", false)).toBe(true);
  });

  it("rateLimited alone makes the activity not delivered", () => {
    expect(
      isActivityDelivered(makeConnection({ rateLimited: true }), presence, "foreground", false),
    ).toBe(false);
  });

  it("queued alone makes the activity not delivered", () => {
    expect(
      isActivityDelivered(makeConnection({ queued: true }), presence, "foreground", false),
    ).toBe(false);
  });
});
