// Session elapsed display contract.
//
// The native engine is authoritative: `session_start_ms` is a Unix epoch
// millisecond timestamp for the earliest verified process in the application
// group. The dashboard must never invent a start, a duration or a tick rate.
//
// The display clock is derived from that anchor on every tick, so a throttled,
// restored or late callback catches up instead of drifting. Formatting uses the
// existing millisecond formatter (`formatClock`); the unit conversion happens
// exactly once, here.

import { formatClock } from "../lib/format";

/** One tick per second is enough for a hh:mm:ss display. */
export const SESSION_CLOCK_TICK_MS = 1_000;

/**
 * True when the value is a usable Unix-ms session anchor (Rust uses 0 for
 * "unknown"). Keeps anchor validation in one place for the clock leaf.
 */
export function hasSessionStart(startMs: number | null | undefined): startMs is number {
  return typeof startMs === "number" && Number.isFinite(startMs) && startMs > 0;
}

/**
 * Elapsed milliseconds since an authoritative session start.
 *
 * Returns null when the start is absent, zero or malformed (Rust uses 0 for
 * "unknown"). A start in the future is a clock inconsistency and is clamped to
 * zero so the UI never shows a negative or fabricated duration.
 */
export function elapsedMsSince(
  startMs: number | null | undefined,
  nowMs: number,
): number | null {
  if (!hasSessionStart(startMs)) return null;
  if (!Number.isFinite(nowMs)) return null;
  return Math.max(0, Math.floor(nowMs - startMs));
}

/** Render an elapsed value; null means no verified session start. */
export function formatSessionClock(elapsedMs: number | null): string {
  if (elapsedMs === null) return "00:00:00";
  return formatClock(elapsedMs);
}
