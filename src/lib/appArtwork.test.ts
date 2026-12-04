import { cleanup, render, screen } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { PresenceCard } from "../components/PresenceCard";
import { AppGlyph } from "../components/ui";
import { getMockState, resolveEffectiveArtwork } from "../dev/mock";
import { getAuthorizedAssetPreview } from "./appArtwork";
import { commands } from "./bridge";

const UNKNOWN_KEYS = ["constructor", "__proto__", "toString", "hasOwnProperty", "valueOf"];

describe("appArtwork caller-controlled key handling", () => {
  afterEach(() => {
    cleanup();
  });

  it("returns null for syntactically valid unknown asset keys without throwing", () => {
    for (const key of UNKNOWN_KEYS) {
      expect(() => getAuthorizedAssetPreview(key)).not.toThrow();
      expect(getAuthorizedAssetPreview(key)).toBeNull();
    }
  });

  it("exposes no local artwork bridge and resolves only known bundled marks", () => {
    expect(Object.keys(commands).filter((name) => /artwork|image/i.test(name))).toEqual([]);
    for (const value of [
      { toString: () => "signal_neutral" },
      42,
      "app_unknown",
      "file:///C:/example/opencode.png",
      "https://example.invalid/icon.png",
      "data:image/png;base64,AAAA",
    ]) {
      expect(getAuthorizedAssetPreview(value)).toBeNull();
    }
    expect(getAuthorizedAssetPreview("signal_neutral")).toBe("/assets/artwork/signal_neutral.png");
    expect(getAuthorizedAssetPreview("app_opencode")).toBe("/assets/agents/opencode.png");
    expect(getAuthorizedAssetPreview("app_orca")).toBe("/assets/agents/orca.png");
  });

  it("does not turn a persisted constructor artwork key into a URL or visible key", () => {
    const state = getMockState();
    render(
      createElement(PresenceCard, {
        presence: state.presence,
        connection: state.connection,
        override: {
          details: "AI coding agent",
          state: "",
          showTimer: false,
          artwork: {
            largeImage: "constructor",
            largeText: null,
            smallImage: null,
            smallText: null,
          },
          displayName: "OpenCode",
          title: "OpenCode",
          profileId: "opencode",
        },
      }),
    );

    expect(screen.getByLabelText("Rich Presence preview")).toBeInTheDocument();
    expect(screen.queryByText("constructor")).not.toBeInTheDocument();
    expect(document.querySelector('img[src*="constructor"]')).toBeNull();
    expect(document.querySelector('img[src="/assets/agents/opencode.png"]')).not.toBeNull();
  });

  it("renders an initials-only application glyph", () => {
    const { container } = render(
      createElement(AppGlyph, {
        name: "Constructor",
        category: "other",
      }),
    );
    expect(container.querySelector("img")).toBeNull();
    expect(container.textContent).toBe("CO");
  });

});

const EXPECTED_KEYS: Record<string, string> = {
  opencode: "app_opencode",
  "codex-desktop": "app_codex",
  "codex-cli": "app_codex",
  antigravity: "app_antigravity",
  commandcode: "app_command_code",
  hermes: "app_hermes",
  "deepseek-harness": "app_deepseek",
  "claude-code": "app_claude",
  orca: "app_orca",
  vscode: "app_vscode",
  blender: "app_blender",
  figma: "app_figma",
  "github-desktop": "app_github_desktop",
  comet: "app_comet",
};

describe("built-in artwork defaults and previews", () => {
  it("uses the SIG-04 key and a bundled local preview for every built-in", () => {
    const state = getMockState();
    expect(Object.keys(EXPECTED_KEYS)).toHaveLength(state.detected.length);
    for (const app of state.detected) {
      const artwork = resolveEffectiveArtwork(state.config, app.profileId, app.displayName);
      expect(artwork.largeImage, app.profileId).toBe(EXPECTED_KEYS[app.profileId]);
      expect(artwork.largeText, app.profileId).toBe(app.displayName);
      expect(getAuthorizedAssetPreview(artwork.largeImage), app.profileId).toMatch(
        /^\/assets\/agents\/[a-z-]+\.png$/,
      );
    }
  });

  it("preserves an explicit key and an intentionally cleared key", () => {
    const state = getMockState();
    const config = structuredClone(state.config);
    const base = {
      enabled: null,
      priority: null,
      discordAppId: null,
      details: null,
      state: null,
      showSessionTimer: null,
      bridgeEnabled: false,
      artwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
    };
    config.profileOverrides.comet = {
      ...base,
      artwork: { ...base.artwork, largeImage: "owner_comet" },
    };
    expect(resolveEffectiveArtwork(config, "comet", "Comet").largeImage).toBe("owner_comet");

    config.profileOverrides.comet = {
      ...base,
      artworkConfigured: true,
    };
    expect(resolveEffectiveArtwork(config, "comet", "Comet").largeImage).toBeNull();
  });
});
