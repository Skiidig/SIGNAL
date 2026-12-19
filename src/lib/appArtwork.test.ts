import { cleanup, render, screen } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { DiscordPreviewCard } from "../v2/DiscordPreviewCard";
import { AppIcon } from "../v2/Icons";
import type { UiRule } from "../v2/types";
import { getMockState, resolveEffectiveArtwork } from "../dev/mock";
import {
  DASHBOARD_ICONS_BASE_URL,
  getAuthorizedAssetPreview,
  getBundledProfileIconForExe,
  getProfileIcon,
  isValidButtonLabel,
  isValidHttpsButtonUrl,
  isValidHttpsIconUrl,
  isValidHttpsUrl,
  MAX_BUTTON_URL_LENGTH,
  MAX_ICON_URL_LENGTH,
  resolveAssetForAppId,
  resolveAutoIconUrl,
  resolveBundledProfileIcon,
  resolveLocalFirstPreviewUrl,
  TIER1_CDN_ICON_KEYS,
  TIER2_ICON_BASE_URL,
  tier1CdnIconUrl,
} from "./appArtwork";
import { DEFAULT_DISCORD_APPLICATION_ID } from "./types";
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

describe("Tier-1 CDN fallback for custom Discord Application IDs", () => {
  it("mirrors the Rust Tier-1 key list and maps every key to jsDelivr", () => {
    expect([...TIER1_CDN_ICON_KEYS]).toHaveLength(14);
    for (const key of TIER1_CDN_ICON_KEYS) {
      expect(tier1CdnIconUrl(key), key).toBe(`${TIER2_ICON_BASE_URL}/${key}.png`);
    }
    expect(tier1CdnIconUrl("owner_custom_key")).toBeNull();
    expect(tier1CdnIconUrl("../evil")).toBeNull();
  });

  it("keeps Portal keys for the built-in app ID and maps them for a custom ID", () => {
    expect(resolveAssetForAppId("app_opencode", DEFAULT_DISCORD_APPLICATION_ID)).toBe(
      "app_opencode",
    );
    expect(resolveAssetForAppId("signal_neutral", null)).toBe("signal_neutral");
    expect(resolveAssetForAppId("app_opencode", "123456789012345678")).toBe(
      `${TIER2_ICON_BASE_URL}/app_opencode.png`,
    );
    expect(resolveAssetForAppId("signal_neutral", "123456789012345678")).toBe(
      `${TIER2_ICON_BASE_URL}/signal_neutral.png`,
    );
    expect(resolveAssetForAppId("owner_custom_key", "123456789012345678")).toBe(
      "owner_custom_key",
    );
  });

  it("mock effective artwork resolves CDN URLs under a custom app ID", () => {
    const state = getMockState();
    const config = structuredClone(state.config);
    config.discord.appId = "123456789012345678";
    expect(resolveEffectiveArtwork(config, "opencode", "OpenCode").largeImage).toBe(
      `${TIER2_ICON_BASE_URL}/app_opencode.png`,
    );

    config.profileOverrides.opencode = {
      enabled: null,
      priority: null,
      discordAppId: null,
      details: null,
      state: null,
      showSessionTimer: null,
      bridgeEnabled: false,
      artwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
      artworkConfigured: true,
    };
    expect(resolveEffectiveArtwork(config, "opencode", "OpenCode").largeImage).toBeNull();
    expect(resolveEffectiveArtwork(config, "vscode", "Visual Studio Code").largeImage).toBe(
      `${TIER2_ICON_BASE_URL}/app_vscode.png`,
    );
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

  it("rejects non-public hosts, parser-trick IPv4 spellings, and port zero (Rust parity)", () => {
    const rejected = [
      // Reserved local names, including trailing-dot spellings.
      "https://localhost/icon.png",
      "https://localhost./icon.png",
      "https://sub.localhost/icon.png",
      "https://sub.localhost./icon.png",
      "https://printer.local/icon.png",
      "https://printer.local./icon.png",
      // Non-public dotted-quad IPv4 literals.
      "https://127.0.0.1/icon.png",
      "https://127.255.0.1/icon.png",
      "https://10.0.0.1/icon.png",
      "https://172.16.0.1/icon.png",
      "https://172.31.255.255/icon.png",
      "https://192.168.1.1/icon.png",
      "https://169.254.169.254/icon.png",
      "https://0.0.0.0/icon.png",
      "https://224.0.0.1/icon.png",
      "https://255.255.255.255/icon.png",
      // WHATWG parser tricks that normalize to 127.0.0.1.
      "https://127.1/icon.png",
      "https://0x7f000001/icon.png",
      "https://2130706433/icon.png",
      "https://0177.0.0.1/icon.png",
      // Bracketed IPv6 literals.
      "https://[::1]/icon.png",
      "https://[fe80::1]/icon.png",
      "https://[fd00::1]/icon.png",
      "https://[::ffff:127.0.0.1]/icon.png",
      // All-numeric host that is not a valid dotted-quad IPv4.
      "https://999.1.1.1/icon.png",
      // Explicit port zero.
      "https://example.com:0/icon.png",
      "https://cdn.example.com:0/icon.png",
    ];
    for (const url of rejected) {
      expect(isValidHttpsIconUrl(url), url).toBe(false);
      expect(isValidHttpsUrl(url, MAX_BUTTON_URL_LENGTH), url).toBe(false);
    }

    const accepted = [
      "https://cdn.example.com/icon.png",
      "https://172.15.0.1/icon.png",
      "https://172.32.0.1/icon.png",
      "https://cdn.example.com:8443/icon.png",
    ];
    for (const url of accepted) {
      expect(isValidHttpsIconUrl(url), url).toBe(true);
      expect(isValidHttpsUrl(url, MAX_BUTTON_URL_LENGTH), url).toBe(true);
    }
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

  it("auto-resolves T3 Code (Beta) to the repo Tier-2 icon, not homarr", () => {
    const expected = `${TIER2_ICON_BASE_URL}/t3-code.png`;
    expect(resolveAutoIconUrl("T3 Code", "T3 Code.exe")).toBe(expected);
    expect(resolveAutoIconUrl("T3 Code (Beta)", "T3 Code (Beta).exe")).toBe(expected);
    expect(resolveAutoIconUrl("T3 Code", "T3 Code (Beta).exe")).toBe(expected);
    expect(expected).not.toContain("homarr-labs");
  });

  it("resolves bundled list icons by exe name when no profile id is attached", () => {
    expect(getBundledProfileIconForExe("firefox.exe")).toBe("/assets/icons/firefox.png");
    expect(getBundledProfileIconForExe("WINWORD.EXE")).toBe("/assets/icons/microsoft-word.png");
    expect(getBundledProfileIconForExe("T3 Code (Beta).exe")).toBe("/assets/icons/t3-code.png");
    expect(getBundledProfileIconForExe("claude.exe", "Claude Desktop")).toBe(
      "/assets/icons/claude-desktop.png",
    );
    expect(getBundledProfileIconForExe("claude.exe", "Claude Code")).toBe(
      "/assets/agents/claude-code.png",
    );
    expect(getBundledProfileIconForExe("rustrover64.exe")).toBeNull();
    expect(getBundledProfileIconForExe("unknown-tool.exe")).toBeNull();
    // An explicit profile id always wins over the exe-derived guess.
    expect(resolveBundledProfileIcon("zed", "chrome.exe", "Zed")).toBe("/assets/icons/zed.png");
    expect(resolveBundledProfileIcon(null, "firefox.exe", "Firefox")).toBe(
      "/assets/icons/firefox.png",
    );
  });

  it("resolves every manifest built-in to a non-neutral auto icon (64/64)", () => {
    // (displayName, primaryExe) for every built-in with a manifest icon;
    // rustrover is the sole neutral fallback and is excluded by design.
    const pairs: ReadonlyArray<readonly [string, string]> = [
      ["OpenCode", "opencode.exe"],
      ["Codex", "ChatGPT.exe"],
      ["Codex CLI", "codex.exe"],
      ["Antigravity", "Antigravity.exe"],
      ["Command Code", "Command Code.exe"],
      ["Hermes Agent", "Hermes Agent.exe"],
      ["DeepSeek Harness", "DeepSeek Harness.exe"],
      ["Claude Code", "claude.exe"],
      ["Orca", "Orca.exe"],
      ["Visual Studio Code", "Code.exe"],
      ["Blender", "blender.exe"],
      ["Figma", "Figma.exe"],
      ["GitHub Desktop", "GitHubDesktop.exe"],
      ["Comet", "comet.exe"],
      ["T3 Code", "T3 Code.exe"],
      ["Claude Desktop", "claude.exe"],
      ["Cursor", "Cursor.exe"],
      ["Windsurf", "Windsurf.exe"],
      ["Visual Studio Code Insiders", "Code - Insiders.exe"],
      ["Zed", "zed.exe"],
      ["IntelliJ IDEA", "idea64.exe"],
      ["WebStorm", "webstorm64.exe"],
      ["PyCharm", "pycharm64.exe"],
      ["Android Studio", "studio64.exe"],
      ["Visual Studio", "devenv.exe"],
      ["Windows Terminal", "WindowsTerminal.exe"],
      ["Warp", "warp.exe"],
      ["Postman", "Postman.exe"],
      ["Docker Desktop", "Docker Desktop.exe"],
      ["DBeaver", "dbeaver.exe"],
      ["Bruno", "Bruno.exe"],
      ["Sublime Text", "sublime_text.exe"],
      ["Neovim", "nvim.exe"],
      ["Adobe Photoshop", "Photoshop.exe"],
      ["Adobe Illustrator", "Illustrator.exe"],
      ["Adobe Premiere Pro", "Adobe Premiere Pro.exe"],
      ["Adobe After Effects", "AfterFX.exe"],
      ["DaVinci Resolve", "Resolve.exe"],
      ["AutoCAD", "acad.exe"],
      ["SketchUp", "SketchUp.exe"],
      ["Revit", "Revit.exe"],
      ["Unreal Engine", "UnrealEditor.exe"],
      ["Unity", "Unity.exe"],
      ["Aseprite", "Aseprite.exe"],
      ["Krita", "krita.exe"],
      ["GIMP", "gimp.exe"],
      ["OBS Studio", "obs64.exe"],
      ["FL Studio", "FL64.exe"],
      ["Ableton Live", "Ableton Live 12 Suite.exe"],
      ["Audacity", "audacity.exe"],
      ["Obsidian", "Obsidian.exe"],
      ["Notion", "Notion.exe"],
      ["Microsoft Word", "WINWORD.EXE"],
      ["Microsoft Excel", "EXCEL.EXE"],
      ["Microsoft PowerPoint", "POWERPNT.EXE"],
      ["LibreOffice", "soffice.exe"],
      ["Zen Browser", "zen.exe"],
      ["Arc", "arc.exe"],
      ["Google Chrome", "chrome.exe"],
      ["Brave", "brave.exe"],
      ["Firefox", "firefox.exe"],
      ["Microsoft Edge", "msedge.exe"],
      ["Vivaldi", "vivaldi.exe"],
      ["Opera", "opera.exe"],
    ];
    expect(pairs).toHaveLength(64);
    for (const [display, exe] of pairs) {
      const url = resolveAutoIconUrl(display, exe);
      expect(url, `${display} (${exe})`).not.toBeNull();
      expect(url, `${display} (${exe})`).toMatch(/^https:\/\//);
    }
  });

  it("bundles Tier-2 list icons so built-ins never need text monograms", () => {
    expect(getProfileIcon("zed")).toBe("/assets/icons/zed.png");
    expect(getProfileIcon("webstorm")).toBe("/assets/icons/webstorm.png");
    expect(getProfileIcon("t3-code")).toBe("/assets/icons/t3-code.png");
    expect(getProfileIcon("visual-studio")).toBe("/assets/icons/visual-studio.png");
    expect(getProfileIcon("vivaldi")).toBe("/assets/icons/vivaldi.png");
    // Tier-1 bundled icons are unchanged.
    expect(getProfileIcon("opencode")).toBe("/assets/agents/opencode.png");
    expect(getProfileIcon("orca")).toBe("/assets/agents/orca.png");
    // rustrover has no verified icon anywhere: documented monogram fallback.
    expect(getProfileIcon("rustrover")).toBeNull();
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

describe("resolveLocalFirstPreviewUrl (local-first preview artwork)", () => {
  it("maps Tier-2 app_* CDN URLs to bundled agent art", () => {
    expect(resolveLocalFirstPreviewUrl(`${TIER2_ICON_BASE_URL}/app_opencode.png`)).toBe(
      "/assets/agents/opencode.png",
    );
    expect(resolveLocalFirstPreviewUrl(`${TIER2_ICON_BASE_URL}/app_codex.png`)).toBe(
      "/assets/agents/codex-desktop.png",
    );
    expect(resolveLocalFirstPreviewUrl(`${TIER2_ICON_BASE_URL}/app_vscode.png`)).toBe(
      "/assets/agents/vscode.png",
    );
    expect(resolveLocalFirstPreviewUrl(`${TIER2_ICON_BASE_URL}/signal_neutral.png`)).toBe(
      "/assets/artwork/signal_neutral.png",
    );
  });

  it("maps Tier-2 slug CDN URLs to bundled icon art", () => {
    expect(resolveLocalFirstPreviewUrl(`${TIER2_ICON_BASE_URL}/zen-browser.png`)).toBe(
      "/assets/icons/zen-browser.png",
    );
    expect(resolveLocalFirstPreviewUrl(`${TIER2_ICON_BASE_URL}/t3-code.png`)).toBe(
      "/assets/icons/t3-code.png",
    );
    expect(resolveLocalFirstPreviewUrl(`${TIER2_ICON_BASE_URL}/chrome.png`)).toBe(
      "/assets/icons/chrome.png",
    );
  });

  it("maps dashboard-icons CDN slugs to bundled local art (incl. renamed slugs)", () => {
    expect(resolveLocalFirstPreviewUrl(`${DASHBOARD_ICONS_BASE_URL}/blender.png`)).toBe(
      "/assets/agents/blender.png",
    );
    expect(resolveLocalFirstPreviewUrl(`${DASHBOARD_ICONS_BASE_URL}/vscode.png`)).toBe(
      "/assets/agents/vscode.png",
    );
    expect(resolveLocalFirstPreviewUrl(`${DASHBOARD_ICONS_BASE_URL}/adobe-photoshop.png`)).toBe(
      "/assets/icons/photoshop.png",
    );
    expect(resolveLocalFirstPreviewUrl(`${DASHBOARD_ICONS_BASE_URL}/google-chrome.png`)).toBe(
      "/assets/icons/chrome.png",
    );
    expect(resolveLocalFirstPreviewUrl(`${DASHBOARD_ICONS_BASE_URL}/obs-studio.png`)).toBe(
      "/assets/icons/obs-studio.png",
    );
  });

  it("maps authorized keys and passes through local paths and custom HTTPS URLs", () => {
    expect(resolveLocalFirstPreviewUrl("app_opencode")).toBe("/assets/agents/opencode.png");
    expect(resolveLocalFirstPreviewUrl("signal_neutral")).toBe("/assets/artwork/signal_neutral.png");
    expect(resolveLocalFirstPreviewUrl("/assets/icons/zed.png")).toBe("/assets/icons/zed.png");
    expect(resolveLocalFirstPreviewUrl("https://example.com/custom/icon.png")).toBe(
      "https://example.com/custom/icon.png",
    );
  });

  it("falls through to the original CDN URL when no local copy exists", () => {
    const tier2 = `${TIER2_ICON_BASE_URL}/some-future-app.png`;
    const dashboard = `${DASHBOARD_ICONS_BASE_URL}/slack.png`;
    expect(resolveLocalFirstPreviewUrl(tier2)).toBe(tier2);
    expect(resolveLocalFirstPreviewUrl(dashboard)).toBe(dashboard);
  });

  it("rejects traversal, nested CDN paths, and non-HTTPS values", () => {
    expect(resolveLocalFirstPreviewUrl(`${TIER2_ICON_BASE_URL}/../evil.png`)).toBeNull();
    expect(resolveLocalFirstPreviewUrl(`${TIER2_ICON_BASE_URL}/nested/dir/app_opencode.png`)).toBeNull();
    expect(resolveLocalFirstPreviewUrl(`${DASHBOARD_ICONS_BASE_URL}/../blender.png`)).toBeNull();
    expect(resolveLocalFirstPreviewUrl("http://example.com/icon.png")).toBeNull();
    expect(resolveLocalFirstPreviewUrl("javascript:alert(1)")).toBeNull();
    expect(resolveLocalFirstPreviewUrl("owner_unknown_key")).toBeNull();
    expect(resolveLocalFirstPreviewUrl("")).toBeNull();
    expect(resolveLocalFirstPreviewUrl(null)).toBeNull();
    expect(resolveLocalFirstPreviewUrl(42)).toBeNull();
  });
});
