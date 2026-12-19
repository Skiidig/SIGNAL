// Shared-clock store coverage: every mounted SessionClock subscribes to one
// ref-counted 1s ticker, so N clocks cost exactly one interval, the interval
// survives partial unmounts, and it is released when the last clock goes away.

import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SessionClock } from "./sessionClockView";

const T0 = new Date("2026-12-09T02:00:00.000Z").getTime();
const START = T0 - 60_000;

function texts(container: HTMLElement): string[] {
  return [...container.querySelectorAll("span")].map((node) => node.textContent?.trim() ?? "");
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(T0);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("shared session clock store", () => {
  it("shares a single interval across many mounted clocks", () => {
    const setIntervalSpy = vi.spyOn(window, "setInterval");
    const views = Array.from({ length: 6 }, () =>
      render(<SessionClock startMs={START} />),
    );
    expect(setIntervalSpy).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(1);
    for (const view of views) {
      expect(view.container.textContent).toBe("00:01:00");
    }

    act(() => {
      vi.advanceTimersByTime(2_000);
    });
    for (const view of views) {
      expect(view.container.textContent).toBe("00:01:02");
    }
    expect(setIntervalSpy).toHaveBeenCalledTimes(1);
  });

  it("keeps the shared timer alive until the last subscriber unmounts", () => {
    const clearIntervalSpy = vi.spyOn(window, "clearInterval");
    const first = render(<SessionClock startMs={START} />);
    const second = render(<SessionClock startMs={START} />);
    expect(vi.getTimerCount()).toBe(1);

    first.unmount();
    expect(clearIntervalSpy).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(1);

    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    expect(second.container.textContent).toBe("00:01:01");

    second.unmount();
    expect(clearIntervalSpy).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("creates a fresh shared timer when clocks mount again after full unmount", () => {
    const setIntervalSpy = vi.spyOn(window, "setInterval");
    const first = render(<SessionClock startMs={START} />);
    first.unmount();
    expect(vi.getTimerCount()).toBe(0);

    const second = render(<SessionClock startMs={START} />);
    expect(setIntervalSpy).toHaveBeenCalledTimes(2);
    act(() => {
      vi.advanceTimersByTime(3_000);
    });
    expect(second.container.textContent).toBe("00:01:03");
  });

  it("does not start a timer for clocks without a session start", () => {
    const { container } = render(<SessionClock startMs={null} />);
    expect(container.textContent).toBe("00:00:00");
    expect(vi.getTimerCount()).toBe(0);

    act(() => {
      vi.advanceTimersByTime(5_000);
    });
    expect(container.textContent).toBe("00:00:00");
    expect(vi.getTimerCount()).toBe(0);
  });

  it("catches up immediately on focus after a sleep gap", () => {
    const { container } = render(<SessionClock startMs={START} />);
    expect(container.textContent).toBe("00:01:00");

    act(() => {
      vi.setSystemTime(T0 + 65_000);
      window.dispatchEvent(new Event("focus"));
    });
    expect(container.textContent).toBe("00:02:05");
    expect(texts(container)).toEqual(["00:02:05"]);
  });

  it("re-anchors immediately when startMs changes", () => {
    const { container, rerender } = render(<SessionClock startMs={START} />);
    expect(container.textContent).toBe("00:01:00");

    rerender(<SessionClock startMs={T0 - 5 * 60_000} />);
    expect(container.textContent).toBe("00:05:00");
  });
});
