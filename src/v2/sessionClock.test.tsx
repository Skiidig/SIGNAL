// Session-clock regression coverage for the production Overview timer.
//
// UI-LIVE-02 (LIVE-002): the local dashboard clock appeared frozen at 00:00:01
// (Live) and 00:00:02 (fresh Preview) while the Discord payload timer advanced.
// The authoritative native anchor is a Unix-millisecond session start; the
// display must derive elapsed time from that anchor on every tick. These tests
// render the real Overview view through useUiModel and assert the visible text.

import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  DashboardState,
  PresenceSnapshot,
  RunningApp,
  SelectionInfo,
} from "../lib/types";
import { getMockState, resetMock } from "../dev/mock";
import type { SignalActions } from "../state/useSignal";
import { useUiModel } from "./useUiModel";
import { Overview } from "./views/Overview";

const T0 = new Date("2026-12-09T02:00:00.000Z").getTime();
const MINUTE = 60_000;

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

function runningApp(startMs: number | null, profileId = "opencode"): RunningApp {
  return {
    key: `exe:${profileId}#opencode`,
    displayName: "OpenCode",
    exeName: "opencode.exe",
    category: "agent",
    configured: true,
    enabled: true,
    profileId,
    source: "builtin",
    windowCount: 1,
    processCount: 1,
    foreground: true,
    sessionStartMs: startMs,
    packageFamily: null,
    identity: "verifiedMetadata",
  };
}

function presenceFor(startMs: number | null, withTimer = true): PresenceSnapshot {
  return {
    profileId: "opencode",
    displayName: "OpenCode",
    category: "agent",
    capability: "L1",
    activity: {
      name: "OpenCode",
      details: "AI coding agent",
      timestamps: withTimer && startMs !== null ? { start: Math.floor(startMs / 1000) } : undefined,
    },
    discordAppId: null,
    source: "foreground",
    sessionStartMs: startMs ?? 0,
    updatedAtMs: T0,
    model: null,
    reasoning: null,
  };
}

function selection(overrides: Partial<SelectionInfo> = {}): SelectionInfo {
  return {
    mode: "foreground",
    pinnedProfileId: null,
    currentProfileId: "opencode",
    source: "foreground",
    reason: "Foreground application",
    idle: false,
    amwinAutoPaused: false,
    ...overrides,
  };
}

function fixture(
  options: {
    startMs?: number | null;
    withTimer?: boolean;
    presence?: boolean;
    showRunningApps?: boolean;
    selectionOverrides?: Partial<SelectionInfo>;
  } = {},
): DashboardState {
  const {
    startMs = T0 - 24 * MINUTE,
    withTimer = true,
    presence = true,
    showRunningApps = true,
  } = options;
  const base = getMockState();
  const nextSelection = selection(options.selectionOverrides);
  return {
    ...base,
    config: {
      ...base.config,
      selection: {
        ...base.config.selection,
        mode: nextSelection.mode,
        pinnedProfileId: nextSelection.pinnedProfileId,
      },
      discovery: {
        ...base.config.discovery,
        showRunningApps,
      },
    },
    selection: nextSelection,
    presence: presence ? presenceFor(startMs, withTimer) : null,
    detected: base.detected.map((d) =>
      d.profileId === "opencode" ? { ...d, running: startMs !== null, sessionStartMs: startMs } : d,
    ),
    running: showRunningApps ? [runningApp(startMs)] : [],
  };
}

function Harness({ state }: { state: DashboardState }) {
  const ui = useUiModel(state, actions);
  return (
    <Overview
      presence={state.presence}
      connection={state.connection}
      settings={ui.settings}
      rules={ui.rules}
      runningApps={ui.runningApps}
      trace={ui.trace}
      onSetMode={() => undefined}
      onPin={() => undefined}
      onResume={() => undefined}
      onEditApp={() => undefined}
      onConfigureRunning={() => undefined}
      onOpenApplications={() => undefined}
      onOpenSettings={() => undefined}
      onMuteObservedApp={() => undefined}
      onUnmuteObservedApp={() => undefined}
    />
  );
}

function heroClock(container: HTMLElement): string {
  const node = container.querySelector(".activity-hero-clock");
  return node?.textContent?.trim() ?? "";
}

function heroLabel(container: HTMLElement): string {
  const node = container.querySelector(".activity-hero-clock-label");
  return node?.textContent?.trim() ?? "";
}

function runningClock(container: HTMLElement): string {
  const node = container.querySelector(".app-clock");
  return node?.textContent?.trim() ?? "";
}

function cardClock(container: HTMLElement): string {
  const node = container.querySelector(".discord-timer");
  return node?.textContent?.trim() ?? "";
}

beforeEach(() => {
  resetMock();
  vi.clearAllMocks();
  vi.useFakeTimers();
  vi.setSystemTime(T0);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("UI-LIVE-02 session clock", () => {
  it("renders the anchored elapsed time and advances once per second", () => {
    // A 24-minute session is exactly the LIVE-002 shape: the old display showed
    // 00:00:01 (24 min / 1000) and looked frozen for 16 minutes.
    const { container } = render(<Harness state={fixture()} />);
    expect(heroClock(container)).toBe("00:24:00");
    expect(cardClock(container)).toBe("00:24:00 elapsed");

    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    expect(heroClock(container)).toBe("00:24:01");
    expect(cardClock(container)).toBe("00:24:01 elapsed");

    act(() => {
      vi.advanceTimersByTime(2_000);
    });
    expect(heroClock(container)).toBe("00:24:03");
  });

  it("catches up after a delayed tick instead of adding one second per callback", () => {
    const { container } = render(<Harness state={fixture()} />);
    act(() => {
      vi.advanceTimersByTime(90_000);
    });
    expect(heroClock(container)).toBe("00:25:30");
  });

  it("re-anchors immediately when the selected application changes", () => {
    const { container, rerender } = render(<Harness state={fixture()} />);
    expect(heroClock(container)).toBe("00:24:00");

    rerender(
      <Harness
        state={fixture({
          startMs: T0 - 5 * MINUTE,
          presence: true,
        })}
      />,
    );
    expect(heroClock(container)).toBe("00:05:00");
  });

  it("clears selected hero on native pause while preserving observed anchors across resume", () => {
    const { container, rerender } = render(<Harness state={fixture()} />);
    act(() => {
      vi.advanceTimersByTime(5_000);
    });
    expect(heroClock(container)).toBe("00:24:05");
    expect(runningClock(container)).toBe("00:24:05");

    const paused = fixture({
      presence: false,
      selectionOverrides: {
        mode: "paused",
        currentProfileId: null,
        source: "paused",
        reason: "Publishing is paused",
      },
    });
    rerender(<Harness state={paused} />);
    expect(heroLabel(container)).toBe("Inactive");
    expect(heroClock(container)).toBe("00:00:00");
    // Pausing publication nulls selection/presence, while the observed app anchor keeps original time.
    act(() => {
      vi.advanceTimersByTime(2_000);
    });
    expect(runningClock(container)).toBe("00:24:07");

    rerender(<Harness state={fixture()} />);
    expect(heroLabel(container)).toBe("Session elapsed");
    expect(heroClock(container)).toBe("00:24:07");
    expect(cardClock(container)).toBe("00:24:07 elapsed");
  });

  it("shows no fabricated timer when the application has no session start", () => {
    const { container } = render(<Harness state={fixture({ startMs: null, presence: false })} />);
    expect(heroLabel(container)).toBe("Inactive");
    expect(heroClock(container)).toBe("00:00:00");
    expect(runningClock(container)).toBe("—");
  });

  it("hides the published timer when the application disables it, without faking the local clock", () => {
    const { container } = render(<Harness state={fixture({ withTimer: false })} />);
    const card = container.querySelector(".discord-card");
    expect(card?.textContent ?? "").not.toContain("elapsed");
    expect(heroClock(container)).toBe("00:24:00");
  });

  it("survives a large negative or invalid clock without rendering NaN", () => {
    const future = fixture({ startMs: T0 + 10 * MINUTE, presence: false });
    const { container, rerender } = render(<Harness state={future} />);
    expect(heroClock(container)).toBe("00:00:00");

    const invalid = fixture({ startMs: null, presence: false });
    rerender(<Harness state={invalid} />);
    expect(heroClock(container)).not.toContain("NaN");
    expect(heroClock(container)).toBe("00:00:00");
  });

  it("cleans up the shared ticker on unmount without calling a backend action", () => {
    const clearSpy = vi.spyOn(window, "clearInterval");
    const { unmount } = render(<Harness state={fixture()} />);
    act(() => {
      vi.advanceTimersByTime(3_000);
    });
    unmount();
    expect(clearSpy).toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
    for (const spy of Object.values(callbacks)) {
      expect(spy).not.toHaveBeenCalled();
    }
  });

  it("renders the authoritative presence clock for a CLI-only agent absent from running windows", () => {
    const cliStart = T0 - 15 * MINUTE;
    const base = getMockState();
    const state: DashboardState = {
      ...base,
      selection: selection({
        mode: "activeAgent",
        currentProfileId: "codex-cli",
        source: "activeAgent",
        reason: "Active coding agent",
      }),
      presence: {
        ...presenceFor(cliStart, true),
        profileId: "codex-cli",
        displayName: "Codex CLI",
        source: "activeAgent",
        activity: {
          name: "Codex CLI",
          details: "AI coding agent",
          timestamps: { start: Math.floor(cliStart / 1000) },
        },
      },
      detected: base.detected.map((d) =>
        d.profileId === "codex-cli" ? { ...d, running: true, sessionStartMs: cliStart } : d,
      ),
      running: [],
    };
    const { container } = render(<Harness state={state} />);
    expect(heroClock(container)).toBe("00:15:00");
    expect(heroLabel(container)).toBe("Session elapsed");
    expect(cardClock(container)).toBe("00:15:00 elapsed");

    act(() => {
      vi.advanceTimersByTime(4_000);
    });
    expect(heroClock(container)).toBe("00:15:04");
    expect(cardClock(container)).toBe("00:15:04 elapsed");
  });

  it("keeps the authoritative CLI-only session anchor across pause and resume when running list is empty", () => {
    const cliStart = T0 - 15 * MINUTE;
    const base = getMockState();
    const detectedWithCli = base.detected.map((d) =>
      d.profileId === "codex-cli" ? { ...d, running: true, sessionStartMs: cliStart } : d,
    );
    const pausedState: DashboardState = {
      ...base,
      config: {
        ...base.config,
        selection: { ...base.config.selection, mode: "paused" },
        discovery: { ...base.config.discovery, showRunningApps: false },
      },
      selection: selection({
        mode: "paused",
        currentProfileId: null,
        source: "paused",
        reason: "Publishing is paused",
      }),
      presence: null,
      detected: detectedWithCli,
      running: [],
    };
    const { container, rerender } = render(<Harness state={pausedState} />);
    expect(heroLabel(container)).toBe("Inactive");
    expect(heroClock(container)).toBe("00:00:00");
    act(() => {
      vi.advanceTimersByTime(3_000);
    });

    // Resuming with a hidden running list derives the continuous anchor from detected/presence.
    const resumedPendingPresence: DashboardState = {
      ...pausedState,
      config: {
        ...pausedState.config,
        selection: { ...pausedState.config.selection, mode: "activeAgent" },
      },
      selection: selection({
        mode: "activeAgent",
        currentProfileId: "codex-cli",
        source: "activeAgent",
        reason: "Active coding agent",
      }),
      presence: null,
    };
    rerender(<Harness state={resumedPendingPresence} />);
    expect(heroLabel(container)).toBe("Session elapsed");
    expect(heroClock(container)).toBe("00:15:03");

    const resumedWithPresence: DashboardState = {
      ...resumedPendingPresence,
      presence: {
        ...presenceFor(cliStart, true),
        profileId: "codex-cli",
        displayName: "Codex CLI",
        source: "activeAgent",
        activity: {
          name: "Codex CLI",
          details: "AI coding agent",
          timestamps: { start: Math.floor(cliStart / 1000) },
        },
      },
    };
    rerender(<Harness state={resumedWithPresence} />);
    expect(heroClock(container)).toBe("00:15:03");
    expect(cardClock(container)).toBe("00:15:03 elapsed");
  });

  it("derives the active clock when the Running list is hidden by privacy settings", () => {
    const hidden = fixture({ showRunningApps: false });
    const { container } = render(<Harness state={hidden} />);
    expect(heroLabel(container)).toBe("Session elapsed");
    expect(heroClock(container)).toBe("00:24:00");
    expect(cardClock(container)).toBe("00:24:00 elapsed");
    act(() => {
      vi.advanceTimersByTime(4_000);
    });
    expect(heroClock(container)).toBe("00:24:04");
    expect(cardClock(container)).toBe("00:24:04 elapsed");
  });

  it("catches up immediately on focus and visibilitychange after a sleep gap", () => {
    const { container } = render(<Harness state={fixture()} />);
    expect(heroClock(container)).toBe("00:24:00");

    act(() => {
      vi.setSystemTime(T0 + 30 * MINUTE + 7_000);
      window.dispatchEvent(new Event("focus"));
    });
    expect(heroClock(container)).toBe("00:54:07");
    expect(cardClock(container)).toBe("00:54:07 elapsed");

    act(() => {
      vi.setSystemTime(T0 + 35 * MINUTE + 12_000);
      document.dispatchEvent(new Event("visibilitychange"));
    });
    expect(heroClock(container)).toBe("00:59:12");
  });

  it("prefers the published presence anchor over any stale running-row timestamp", () => {
    const publishedStart = T0 - 14 * MINUTE;
    const staleRunningStart = T0 - 90 * MINUTE;
    const base = getMockState();
    const state: DashboardState = {
      ...base,
      selection: selection(),
      presence: presenceFor(publishedStart, true),
      running: [runningApp(staleRunningStart)],
    };
    const { container } = render(<Harness state={state} />);
    expect(heroClock(container)).toBe("00:14:00");
    expect(cardClock(container)).toBe("00:14:00 elapsed");
  });
});
