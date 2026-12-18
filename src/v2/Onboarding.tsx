// First-run introduction. Dismissing it only records a local preference; it
// never enables an app, connects Discord, or changes startup.
import { useRef } from "react";
import { Button } from "./Primitives";
import { BrandMark, Icon } from "./Icons";
import { useFocusTrap } from "./useFocusTrap";

export function Onboarding({
  open,
  liveCapable = false,
  onDismiss,
  onOpenApplications,
}: {
  open: boolean;
  liveCapable?: boolean;
  onDismiss: () => void;
  onOpenApplications: () => void;
}) {
  const dialogRef = useRef<HTMLElement | null>(null);
  useFocusTrap(dialogRef, open, onDismiss);

  if (!open) return null;

  return (
    <div className="onboarding-overlay is-wave3-overlay" role="presentation">
      <section
        ref={dialogRef}
        className="onboarding-dialog is-wave3-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="onboarding-title"
        aria-describedby="onboarding-desc"
      >
        <div className="onboarding-head">
          <BrandMark size={44} />
          <div>
            <span className="onboarding-kicker">Welcome to SIGNAL</span>
            <h2 id="onboarding-title">Your activity. Your presence.</h2>
          </div>
          <button
            type="button"
            className="icon-btn"
            aria-label="Close introduction"
            onClick={onDismiss}
          >
            <Icon name="close" size={16} />
          </button>
        </div>
        <p id="onboarding-desc" className="onboarding-lead">
          {liveCapable
            ? "SIGNAL keeps your activity on this device and shares your presence only when you choose to go live."
            : "SIGNAL keeps your activity on this device. Presence is previewed locally and Discord sharing is not enabled in this build."}
        </p>

        <ul className="onboarding-points">
          <li>
            <strong>Your activity stays local.</strong>
            <span>
              SIGNAL notices open apps and which window is in focus on this PC. It never reads
              window titles, files, prompts, or keystrokes.
            </span>
          </li>
          <li>
            <strong>You choose what's visible.</strong>
            <span>
              Open apps are listed privately. Nothing appears on Discord until you turn on Show
              on Discord for that app.
            </span>
          </li>
          <li>
            <strong>{liveCapable ? "Live is opt-in." : "Preview stays private."}</strong>
            <span>
              {liveCapable
                ? "Live Discord is off by default. You can go live from Settings when you want, and pause or clear your status at any time."
                : "This build shows what SIGNAL would share. Nothing is sent to Discord, and live Discord is off."}
            </span>
          </li>
        </ul>

        <p className="onboarding-foot">
          You can change any of this later in Settings. SIGNAL keeps its own local settings, logs,
          and activity history.
        </p>

        <div className="onboarding-actions">
          <Button variant="ghost" size="sm" onClick={onOpenApplications}>
            Open applications
          </Button>
          <Button variant="primary" size="sm" icon="arrowRight" autoFocus onClick={onDismiss}>
            Continue
          </Button>
        </div>
      </section>
    </div>
  );
}
