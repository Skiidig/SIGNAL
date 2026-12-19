// Leaf session clock: every mounted clock shares one ref-counted 1s ticker
// (via `useSyncExternalStore`) instead of owning a private interval and
// visibility/focus listeners. Dozens of running-app rows therefore cost a
// single timer. The ticker pauses while the window is hidden and catches up
// from the authoritative start anchor on focus or visibility restore, so a
// throttled or late callback never drifts.

import { useSyncExternalStore } from "react";
import {
  SESSION_CLOCK_TICK_MS,
  elapsedMsSince,
  formatSessionClock,
  hasSessionStart,
} from "./sessionClock";

// --- Shared clock store (module singleton, ref-counted) --------------------

const listeners = new Set<() => void>();
let timer: number | null = null;
let snapshotNow = 0;

function notifySharedClock() {
  snapshotNow = Date.now();
  for (const listener of [...listeners]) listener();
}

function startSharedTimer() {
  if (timer !== null || document.hidden) return;
  timer = window.setInterval(notifySharedClock, SESSION_CLOCK_TICK_MS);
}

function stopSharedTimer() {
  if (timer === null) return;
  window.clearInterval(timer);
  timer = null;
}

function onSharedVisibilityChange() {
  if (document.hidden) {
    stopSharedTimer();
    return;
  }
  notifySharedClock();
  startSharedTimer();
}

function onSharedFocus() {
  if (!document.hidden) notifySharedClock();
}

function subscribeSharedClock(listener: () => void): () => void {
  const first = listeners.size === 0;
  listeners.add(listener);
  if (first) {
    snapshotNow = Date.now();
    document.addEventListener("visibilitychange", onSharedVisibilityChange);
    window.addEventListener("focus", onSharedFocus);
    startSharedTimer();
    // No notify needed: `useSyncExternalStore` re-checks the snapshot right
    // after subscribing and re-renders when it moved since the first render.
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) {
      stopSharedTimer();
      document.removeEventListener("visibilitychange", onSharedVisibilityChange);
      window.removeEventListener("focus", onSharedFocus);
    }
  };
}

function getSharedClockSnapshot(): number {
  return snapshotNow;
}

function subscribeNoop(): () => void {
  return () => undefined;
}

function getInactiveSnapshot(): number {
  return 0;
}

// --- Leaf component ---------------------------------------------------------

export function SessionClock({
  startMs,
  className,
  inactiveClassName,
  format = formatSessionClock,
}: {
  startMs: number | null | undefined;
  className?: string;
  inactiveClassName?: string;
  format?: (elapsedMs: number | null) => string;
}) {
  const hasStart = hasSessionStart(startMs);
  const nowMs = useSyncExternalStore(
    hasStart ? subscribeSharedClock : subscribeNoop,
    hasStart ? getSharedClockSnapshot : getInactiveSnapshot,
    getInactiveSnapshot,
  );

  const elapsedMs = elapsedMsSince(startMs, hasStart ? nowMs : Date.now());
  const classes = [className, elapsedMs === null ? inactiveClassName : ""]
    .filter(Boolean)
    .join(" ");
  return <span className={classes || undefined}>{format(elapsedMs)}</span>;
}
