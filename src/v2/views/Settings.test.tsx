// Fallback artwork draft sync: `signal:state` live ticks deliver a fresh
// `neutralArtwork` object every tick. The draft must key sync on the
// primitive fields (never object identity) so a tick cannot wipe typing
// mid-debounce, and pending edits must flush on blur/unmount instead of
// being dropped with the timer.

import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { UiSettings } from "../types";
import { SettingsView } from "./Settings";

function makeSettings(overrides: Partial<UiSettings> = {}): UiSettings {
  return {
    selectionMode: "foreground",
    pinnedProfileId: null,
    discordMode: "mock",
    livePublicationAvailable: false,
    showRunningApps: true,
    allowBridgeMetadata: false,
    showModelNames: false,
    showReasoning: false,
    showTaskState: false,
    switchDebounceMs: 1200,
    fallbackToPriority: true,
    smartAfkEnabled: false,
    smartAfkTimeoutMinutes: 15,
    mutedApps: [],
    autoShowMode: "smart",
    smartAutoIncludeBrowsers: false,
    autoShowOverrides: {},
    density: "compact",
    reducedMotion: false,
    neutralArtwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
    discordAppId: null,
    usingBuiltinDiscordAppId: true,
    effectiveDiscordAppId: "000000000000000000",
    clearOnExit: true,
    maxRunningApps: 60,
    maxCatalogEntries: 500,
    trayAvailable: true,
    liveConsentGranted: false,
    publisherLeaseHeld: false,
    competingPublisherDetected: false,
    ownsRuntime: true,
    closeToTray: true,
    startMinimized: false,
    startupEnabled: false,
    startupRegistered: false,
    startupChangeAllowed: true,
    automaticConnectionIntent: "off",
    logLevel: "info",
    retainEntries: 200,
    checkForUpdates: true,
    ...overrides,
  } as UiSettings;
}

const baseProps = {
  appVersion: "2.4.1",
  updateResult: null,
  checkingUpdates: false,
  onCheckForUpdates: vi.fn(),
  onOpenRelease: vi.fn(),
  onSelectGroup: vi.fn(),
  onSetStartup: vi.fn(async () => true),
  onPin: vi.fn(),
  onActivateLive: vi.fn(),
  onSetLiveConsent: vi.fn(),
  onOpenTarget: vi.fn(),
  onOpenDiagnostics: vi.fn(),
  onQuit: vi.fn(),
  onNotify: vi.fn(),
};

function renderSettings(
  settings: UiSettings,
  onUpdateSettings: SettingsViewProps["onUpdateSettings"],
) {
  const props: SettingsViewProps = {
    ...baseProps,
    group: "discord",
    settings,
    rules: [],
    onUpdateSettings,
  };
  const view = render(<SettingsView {...props} />);
  fireEvent.click(screen.getByRole("button", { name: /Advanced/ }));
  const largeImageInput = screen.getByLabelText("Fallback large image key");
  return { ...view, largeImageInput };
}

type SettingsViewProps = React.ComponentProps<typeof SettingsView>;

function appliedArtwork(
  onUpdateSettings: ReturnType<typeof vi.fn>,
): { largeImage: string | null } {
  expect(onUpdateSettings).toHaveBeenCalled();
  const mutate = onUpdateSettings.mock.calls.at(-1)?.[0] as (
    draft: UiSettings,
  ) => void;
  const draft = makeSettings({
    neutralArtwork: { largeImage: "old", largeText: null, smallImage: null, smallText: null },
  });
  mutate(draft);
  return draft.neutralArtwork;
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.clearAllMocks();
});

describe("Settings fallback artwork draft sync", () => {
  it("does not wipe typing when a live tick delivers a fresh artwork object with the same values", () => {
    const onUpdateSettings = vi.fn();
    const { largeImageInput, rerender } = renderSettings(makeSettings(), onUpdateSettings);

    fireEvent.change(largeImageInput, { target: { value: "typing-key" } });
    expect(largeImageInput).toHaveValue("typing-key");

    // Simulate a `signal:state` tick: new settings object, new neutralArtwork
    // object, identical primitive values (the save has not landed yet).
    const ticked = makeSettings({
      neutralArtwork: { largeImage: null, largeText: null, smallImage: null, smallText: null },
    });
    rerender(
      <SettingsView {...baseProps} group="discord" settings={ticked} rules={[]} onUpdateSettings={onUpdateSettings} />,
    );

    expect(screen.getByLabelText("Fallback large image key")).toHaveValue("typing-key");
  });

  it("flushes the pending edit on blur instead of waiting for the debounce", () => {
    const onUpdateSettings = vi.fn();
    const { largeImageInput } = renderSettings(makeSettings(), onUpdateSettings);

    fireEvent.change(largeImageInput, { target: { value: "blur-key" } });
    expect(onUpdateSettings).not.toHaveBeenCalled();

    fireEvent.focusOut(largeImageInput);
    expect(onUpdateSettings).toHaveBeenCalledTimes(1);
    expect(appliedArtwork(onUpdateSettings).largeImage).toBe("blur-key");

    // The cleared debounce must not save a second time.
    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    expect(onUpdateSettings).toHaveBeenCalledTimes(1);
  });

  it("flushes the pending edit on unmount instead of dropping it", () => {
    const onUpdateSettings = vi.fn();
    const { largeImageInput, unmount } = renderSettings(makeSettings(), onUpdateSettings);

    fireEvent.change(largeImageInput, { target: { value: "unmount-key" } });
    expect(onUpdateSettings).not.toHaveBeenCalled();

    unmount();
    expect(onUpdateSettings).toHaveBeenCalledTimes(1);
    expect(appliedArtwork(onUpdateSettings).largeImage).toBe("unmount-key");
  });

  it("saves through the debounce when neither blur nor unmount intervenes", () => {
    const onUpdateSettings = vi.fn();
    const { largeImageInput } = renderSettings(makeSettings(), onUpdateSettings);

    fireEvent.change(largeImageInput, { target: { value: "debounced-key" } });
    expect(onUpdateSettings).not.toHaveBeenCalled();

    act(() => {
      vi.advanceTimersByTime(320);
    });
    expect(onUpdateSettings).toHaveBeenCalledTimes(1);
    expect(appliedArtwork(onUpdateSettings).largeImage).toBe("debounced-key");
  });

  it("syncs an external primitive change when no edit is pending", () => {
    const onUpdateSettings = vi.fn();
    const { rerender } = renderSettings(makeSettings(), onUpdateSettings);

    const changed = makeSettings({
      neutralArtwork: {
        largeImage: "external-key",
        largeText: null,
        smallImage: null,
        smallText: null,
      },
    });
    rerender(
      <SettingsView {...baseProps} group="discord" settings={changed} rules={[]} onUpdateSettings={onUpdateSettings} />,
    );

    expect(screen.getByLabelText("Fallback large image key")).toHaveValue("external-key");
  });
});
