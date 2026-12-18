import { cleanup, render, screen } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { DiscordPreviewCard } from "../v2/DiscordPreviewCard";
import { AppIcon } from "../v2/Icons";
import type { UiRule } from "../v2/types";
import { getMockState, resolveEffectiveArtwork } from "../dev/mock";
import {
  getAuthorizedAssetPreview,
  isValidButtonLabel,
  isValidHttpsButtonUrl,
  isValidHttpsIconUrl,
  MAX_BUTTON_URL_LENGTH,
  MAX_ICON_URL_LENGTH,
  resolveAutoIconUrl,
} from "./appArtwork";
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
    const rule: UiRule = {
      id: "opencode",
      key: "exe:opencode.exe",
      displayName: "OpenCode",
      exeNames: ["opencode.exe"],
      exeName: "opencode.exe",
      company: null,
      category: "agent",
      packageFamily: null,
      identity: "basenameOnly",
      source: "builtin",
      enabled: true,
      priority: 10,
      details: "AI coding agent",
      state: "",
      showSessionTimer: false,
      bridgeSupported: false,
      bridgeEnabled: false,
      artwork: {
        largeImage: "constructor",
        largeText: null,
        smallImage: null,
        smallText: null,
      },
      iconUrl: null,
      buttons: [],
      discordAppId: null,
      capability: "L1",
      activityLabel: "Coding",
      addedAtMs: 0,
      running: true,
      sessionStartMs: null,
      shownStatus: "explicit",
    };
    render(
      createElement(DiscordPreviewCard, {
        presence: null,
        rule,
        connection: state.connection,
        startMs: null,
        mode: "foreground",
        isDraft: true,
      }),
    );

    expect(screen.getByLabelText("Discord Rich Presence preview")).toBeInTheDocument();
    expect(screen.queryByText("constructor")).not.toBeInTheDocument();
    expect(document.querySelector('img[src*="constructor"]')).toBeNull();
    expect(document.querySelector('img[src="/assets/agents/opencode.png"]')).not.toBeNull();
  });

  it("renders an initials-only application glyph", () => {
    const { container } = render(
      createElement(AppIcon, {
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

describe("HTTPS icon URL validation and auto-icon CDN preview", () => {
  it("accepts 256-char HTTPS URLs and rejects 257-char or non-HTTPS URLs", () => {
    const prefix = "https://example.com/";
    const suffix = ".png";
    const fillLen = MAX_ICON_URL_LENGTH - prefix.length - suffix.length;
    const exact256 = `${prefix}${"a".repeat(fillLen)}${suffix}`;
    const over257 = `${prefix}${"a".repeat(fillLen + 1)}${suffix}`;

    expect(exact256.length).toBe(256);
    expect(over257.length).toBe(257);
    expect(isValidHttpsIconUrl(exact256)).toBe(true);
    expect(isValidHttpsIconUrl(over257)).toBe(false);
    expect(isValidHttpsIconUrl("http://example.com/icon.png")).toBe(false);
    expect(isValidHttpsIconUrl("file:///C:/icon.png")).toBe(false);
    expect(isValidHttpsIconUrl("javascript:alert(1)")).toBe(false);
  });

  it("auto-resolves curated app slugs to dashboard-icons CDN URLs", () => {
    expect(resolveAutoIconUrl("Blender", "blender.exe")).toBe(
      "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/blender.png",
    );
    expect(resolveAutoIconUrl("Cursor", "Cursor.exe")).toBe(
      "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/cursor.png",
    );
    expect(resolveAutoIconUrl("Zed", "zed.exe")).toBe(
      "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/zed.png",
    );
    expect(resolveAutoIconUrl("Obsidian", "Obsidian.exe")).toBe(
      "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/obsidian.png",
    );
    expect(resolveAutoIconUrl("DeepSeek Harness", "dsh.exe")).toBe(
      "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/deepseek.png",
    );
    expect(resolveAutoIconUrl("Gemini", "gemini.exe")).toBe(
      "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/google-gemini.png",
    );
    expect(resolveAutoIconUrl("Zen Browser", "zen.exe")).toBe(
      "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/zen-browser.png",
    );
    expect(resolveAutoIconUrl("OpenCode", "opencode-desktop.exe")).toBe(
      "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/opencode.png",
    );
    expect(resolveAutoIconUrl("AutoCAD Architecture 2027", "acad.exe")).toBe(
      "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/autocad.png",
    );
    expect(resolveAutoIconUrl("Unknown Custom Tool", "unknown.exe")).toBeNull();
  });

  it("validates presence button labels (1-32 chars) and HTTPS URLs (max 512 chars)", () => {
    expect(isValidButtonLabel("GitHub")).toBe(true);
    expect(isValidButtonLabel("a".repeat(32))).toBe(true);
    expect(isValidButtonLabel("a".repeat(33))).toBe(false);
    expect(isValidButtonLabel("   ")).toBe(false);
    expect(isValidButtonLabel("Line\nBreak")).toBe(false);

    const prefix = "https://example.com/";
    const exact512 = `${prefix}${"a".repeat(MAX_BUTTON_URL_LENGTH - prefix.length)}`;
    const over513 = `${exact512}a`;
    expect(exact512.length).toBe(512);
    expect(isValidHttpsButtonUrl(exact512)).toBe(true);
    expect(isValidHttpsButtonUrl(over513)).toBe(false);
    expect(isValidHttpsButtonUrl("http://example.com")).toBe(false);
    expect(isValidHttpsButtonUrl("javascript:alert(1)")).toBe(false);
  });
});
