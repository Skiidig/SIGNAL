// Pure session-clock contract tests (no React, deterministic clocks).

import { describe, expect, it } from "vitest";
import { formatClock } from "../lib/format";
import { elapsedMsSince, formatSessionClock } from "./sessionClock";

const T0 = new Date("2026-12-09T02:00:00.000Z").getTime();

describe("elapsedMsSince", () => {
  it("returns the exact elapsed milliseconds from the anchor", () => {
    expect(elapsedMsSince(T0 - 65_000, T0)).toBe(65_000);
    expect(elapsedMsSince(T0 - 24 * 60 * 60_000, T0)).toBe(86_400_000);
  });

  it("returns null for absent, zero or malformed starts", () => {
    expect(elapsedMsSince(null, T0)).toBeNull();
    expect(elapsedMsSince(undefined, T0)).toBeNull();
    expect(elapsedMsSince(0, T0)).toBeNull();
    expect(elapsedMsSince(-1, T0)).toBeNull();
    expect(elapsedMsSince(Number.NaN, T0)).toBeNull();
    expect(elapsedMsSince(Number.POSITIVE_INFINITY, T0)).toBeNull();
  });

  it("clamps a future start to zero instead of showing a negative duration", () => {
    expect(elapsedMsSince(T0 + 10_000, T0)).toBe(0);
  });

  it("returns null when the clock itself is invalid", () => {
    expect(elapsedMsSince(T0 - 1_000, Number.NaN)).toBeNull();
    expect(elapsedMsSince(T0 - 1_000, Number.POSITIVE_INFINITY)).toBeNull();
  });

  it("floors fractional milliseconds", () => {
    expect(elapsedMsSince(T0 - 1_500.9, T0)).toBe(1_500);
  });
});

describe("formatSessionClock", () => {
  it("renders the anchor-derived milliseconds, not a per-callback counter", () => {
    expect(formatSessionClock(elapsedMsSince(T0 - 24 * 60_000, T0))).toBe("00:24:00");
    expect(formatSessionClock(elapsedMsSince(T0 - 65_000, T0))).toBe("00:01:05");
  });

  it("renders no timer for an absent start", () => {
    expect(formatSessionClock(null)).toBe("00:00:00");
  });

  it("renders long sessions without wrapping at 24 hours", () => {
    const elapsed = (25 * 3600 + 62) * 1_000;
    expect(formatSessionClock(elapsed)).toBe("25:01:02");
  });

  it("never renders NaN or a negative clock", () => {
    expect(formatClock(Number.NaN)).toBe("00:00:00");
    expect(formatClock(-5_000)).toBe("00:00:00");
    expect(formatSessionClock(Number.NaN)).toBe("00:00:00");
  });

  it("derives continuous elapsed time after sleep or wall-clock jump from one anchor", () => {
    const anchor = T0 - 20 * 60_000;
    const afterSleepNow = T0 + 45 * 60_000 + 12_000;
    expect(formatSessionClock(elapsedMsSince(anchor, afterSleepNow))).toBe("01:05:12");
  });
});
