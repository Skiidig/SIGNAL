import { renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { getMockState, resetMock } from "../dev/mock";
import type { SignalActions } from "../state/useSignal";
import { resolveSmartDefaults } from "./smartDefaults";
import { useUiModel } from "./useUiModel";

describe("Smart Presence Defaults", () => {
  it("suggests a browser profile for Zen without inventing activity", () => {
    const result = resolveSmartDefaults({
      key: "exe:zen.exe#mozilla-corporation",
      displayName: "Zen Browser",
      exeName: "zen.exe",
      category: "other",
      company: "Mozilla Corporation",
    });
    expect(result.displayName).toBe("Zen Browser");
    expect(result.category).toBe("browser");
    expect(result.activityLabel).toBe("Browsing the web");
    expect(result.details).toBe("");
    expect(result.priority).toBe(10);
    expect(result.artwork.largeImage).toBe("signal_neutral");
  });

  it("maps editors, creative tools and packaged messaging apps", () => {
    expect(
      resolveSmartDefaults({
        key: "exe:code.exe#microsoft",
        displayName: "Visual Studio Code",
        exeName: "Code.exe",
        category: "other",
      }),
    ).toMatchObject({ category: "development", activityLabel: "Writing code" });
    expect(
      resolveSmartDefaults({
        key: "exe:blender.exe#blender-foundation",
        displayName: "Blender",
        exeName: "blender.exe",
        category: "other",
      }),
    ).toMatchObject({ category: "creative", activityLabel: "Creating in Blender" });
    expect(
      resolveSmartDefaults({
        key: "pkg:5319275a.whatsappdesktop_abc",
        displayName: "WhatsApp",
        exeName: "WhatsApp.exe",
        category: "other",
        packageFamily: "5319275a.whatsappdesktop_abc",
      }),
    ).toMatchObject({ category: "other", activityLabel: "Messaging" });
  });

  it("keeps a native display name and an existing non-other category", () => {
    const result = resolveSmartDefaults({
      key: "exe:studio.exe#acme",
      displayName: "Acme Studio",
      exeName: "Studio.exe",
      category: "development",
      company: "Acme",
    });
    expect(result.displayName).toBe("Acme Studio");
    expect(result.category).toBe("development");
    expect(result.activityLabel).toBe("Writing code");
  });

  it("falls back honestly for an unknown app and sanitizes control characters", () => {
    const result = resolveSmartDefaults({
      key: "exe:mytool.exe",
      displayName: " My\u0000 Tool ",
      exeName: "MyTool.exe",
      category: "other",
    });
    expect(result.displayName).toBe("My Tool");
    expect(result.category).toBe("other");
    expect(result.activityLabel).toBe("Using application");
    expect(result.artwork).toEqual({
      largeImage: "signal_neutral",
      largeText: null,
      smallImage: null,
      smallText: null,
    });
    expect("enabled" in result).toBe(false);
  });

  it("keeps addUniversalRule draft-only, disabled, and unsaved until explicit user confirmation", () => {
    resetMock();
    const callbacks = {
      saveConfig: vi.fn(),
      saveCustom: vi.fn(),
      saveUniversal: vi.fn(),
      deleteUniversal: vi.fn(),
      deleteCustom: vi.fn(),
      setEnabled: vi.fn(),
      pin: vi.fn(),
      pause: vi.fn(),
      resume: vi.fn(),
      clearActivity: vi.fn(),
      setMode: vi.fn(),
      activateLive: vi.fn(),
    };
    const actions = callbacks as unknown as SignalActions;

    const state = getMockState();
    const { result, unmount } = renderHook(() => useUiModel(state, actions));
    const draft = result.current.addUniversalRule({
      key: "exe:zen.exe#mozilla-corporation",
      displayName: "Zen Browser",
      exeName: "zen.exe",
      category: "other",
      packageFamily: null,
      identity: "verifiedMetadata",
      company: "Mozilla Corporation",
    });

    expect(draft.id).toBe("new:exe:zen.exe#mozilla-corporation");
    expect(draft.source).toBe("universal");
    expect(draft.enabled).toBe(false);
    expect(draft.displayName).toBe("Zen Browser");
    expect(draft.category).toBe("browser");
    expect(draft.activityLabel).toBe("Browsing the web");
    expect(draft.details).toBe("");
    expect(draft.artwork.largeImage).toBe("signal_neutral");
    expect(getMockState().config.universalApps).toHaveLength(0);
    for (const spy of Object.values(callbacks)) {
      expect(spy).not.toHaveBeenCalled();
    }
    unmount();
  });
});
