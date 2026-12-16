// First-run introduction. It never enables an application, connects to Discord,
// or changes startup. The only effects are local: dismiss, or open Applications.
import { Button, Modal } from "../components/ui";
import { BrandMark } from "../components/BrandMark";

export function Onboarding({
  open,
  onDismiss,
  onOpenApplications,
}: {
  open: boolean;
  onDismiss: () => void;
  onOpenApplications: () => void;
}) {
  return (
    <Modal
      open={open}
      title="Your activity. Your presence."
      description="SIGNAL is a local companion for Windows. Nothing leaves this machine in this build."
      onClose={onDismiss}
      width={580}
      footer={
        <div className="editor-actions">
          <span />
          <div className="editor-actions-right">
            <Button variant="ghost" size="sm" onClick={onOpenApplications}>
              Open applications
            </Button>
            <Button variant="primary" size="sm" icon="arrowRight" onClick={onDismiss}>
              Continue
            </Button>
          </div>
        </div>
      }
    >
      <div className="onboarding">
        <div className="onboarding-brand">
          <BrandMark size={44} />
          <div>
            <p className="onboarding-kicker">Preview / mock build</p>
            <p className="onboarding-sub">Live Discord publication is disabled.</p>
          </div>
        </div>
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
              and enabling it are two explicit steps.
            </span>
          </li>
          <li>
            <strong>Presence is a preview.</strong>
            <span>
              The dashboard shows exactly what would be sent. In this build the
              transport is a labelled mock and cannot reach Discord.
            </span>
          </li>
        </ul>
        <p className="onboarding-foot">
          Existing SIGNAL v1 and AMWin-RP installations are untouched. This
          preview uses its own data directory, log directory, and single-instance
          lock.
        </p>
      </div>
    </Modal>
  );
}
