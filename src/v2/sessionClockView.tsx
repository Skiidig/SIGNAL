// Leaf session clock: the only component that ticks once per second.
// Keeping the timer here means a dashboard tick updates the rendered duration
// text instead of re-rendering the whole view tree. The ticker pauses while
// the window is hidden and catches up from the authoritative start anchor on
// focus, visibility restore, or any parent re-render.

import { useEffect, useReducer } from "react";
import {
  SESSION_CLOCK_TICK_MS,
  elapsedMsSince,
  formatSessionClock,
  hasSessionStart,
} from "./sessionClock";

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
  const [, forceTick] = useReducer((value: number) => value + 1, 0);

  useEffect(() => {
    if (!hasSessionStart(startMs)) return;
    let timer: number | null = null;
    const tick = () => forceTick();
    const start = () => {
      if (timer !== null || document.hidden) return;
      timer = window.setInterval(tick, SESSION_CLOCK_TICK_MS);
    };
    const stop = () => {
      if (timer === null) return;
      window.clearInterval(timer);
      timer = null;
    };
    const onVisibility = () => {
      if (document.hidden) {
        stop();
        return;
      }
      tick();
      start();
    };
    const onFocus = () => {
      if (!document.hidden) tick();
    };

    start();
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("focus", onFocus);
    return () => {
      stop();
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("focus", onFocus);
    };
  }, [startMs]);

  const elapsedMs = elapsedMsSince(startMs, Date.now());
  const classes = [className, elapsedMs === null ? inactiveClassName : ""]
    .filter(Boolean)
    .join(" ");
  return <span className={classes || undefined}>{format(elapsedMs)}</span>;
}
