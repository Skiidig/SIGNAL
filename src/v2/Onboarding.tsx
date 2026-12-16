// First-run introduction for the production preview. Dismissing it only records
// a local preference; it never enables an app, connects Discord, or changes startup.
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
    <div className="onboarding-overlay" role="presentation">
      <section
        ref={dialogRef}
        className="onboarding-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="onboarding-title"
        aria-describedby="onboarding-desc"
      >
        <div className="onboarding-head">
          <BrandMark size={46} />
          <div>
            <span className="onboarding-kicker">
              {liveCapable ? "LIVE-CAPABLE CANDIDATE" : "PREVIEW / MOCK BUILD"}
            </span>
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
            ? "SIGNAL is a local companion for Windows. Live publication is inactive until you explicitly arm it for this session."
            : "SIGNAL is a local companion for Windows. Nothing leaves this machine in this build."}
        </p>

        <ul className="onboarding-points">
          <li>
            <strong>Detection is local.</strong>
            <span>
              SIGNAL reads process names, visible window ownership, and curated
              version metadata. It never reads window titles, files, prompts, or
              keystrokes.
            </span>
          </li>
          <li>
            <strong>Nothing is shared until you approve it.</strong>
            <span>
              Discovered applications are listed privately. Adding an application
              and enabling sharing are two explicit steps.
            </span>
          </li>
          <li>
            <strong>{liveCapable ? "Presence is explicit." : "Presence is a preview."}</strong>
            <span>
              {liveCapable
                ? "The dashboard shows what would be sent. Live Discord is inactive on launch and requires an explicit session arm in Settings."
                : "The dashboard shows what would be sent. This build uses a mock transport and cannot reach Discord."}
            </span>
          </li>
        </ul>

        <p className="onboarding-foot">
          Existing SIGNAL v1 and AMWin-RP installations are untouched. This
          preview uses its own data directory, log directory, and single-instance
          lock.
        </p>

        <div className="onboarding-actions">
          <Button variant="ghost" size="sm" onClick={onOpenApplications}>
            Open applications
          </Button>
          <Button
            variant="primary"
            size="sm"
            icon="arrowRight"
            autoFocus
            onClick={onDismiss}
          >
            Continue
          </Button>
        </div>
      </section>
    </div>
  );
}
