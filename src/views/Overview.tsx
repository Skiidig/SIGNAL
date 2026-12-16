// Primary Overview: the current selection, honest publication state, and the
// applications that are running now. A row is never labelled "shared" unless a
// configured, enabled profile is actually selected.
import type { ReactNode } from "react";
import type { DashboardState, SelectionMode } from "../lib/types";
import type { SignalActions } from "../state/useSignal";
import type { SettingsTab } from "../lib/ui";
import { PresenceCard } from "../components/PresenceCard";
import { Badge, Button, EmptyState, IconButton, Segmented, useNow } from "../components/ui";
import { AppIconView } from "./Applications";
import { formatClock, modeLabel } from "../lib/format";

type Intent = "auto" | "pinned" | "paused";

const intentOptions: Array<{ value: Intent; label: string }> = [
  { value: "auto", label: "Auto-detect" },
  { value: "pinned", label: "Pinned" },
  { value: "paused", label: "Paused" },
];

export function Overview({
  state,
  actions,
  onOpenApplications,
  onOpenSettings,
}: {
  state: DashboardState;
  actions: SignalActions;
  onOpenApplications: (profileId?: string) => void;
  onOpenSettings: (tab?: SettingsTab) => void;
}) {
  const now = useNow(1000);
  const running = state.running;
  const previewOnly = !state.environment.livePublicationAvailable || state.connection.mode === "mock";
  const policy: SelectionMode = state.selection.mode;
  const intent: Intent =
    policy === "pinned" ? "pinned" : policy === "paused" ? "paused" : "auto";
  const advanced = policy === "activeAgent" || policy === "priority";
  const pinnedId = state.selection.pinnedProfileId;
  const pinnedApp = pinnedId
    ? state.detected.find((app) => app.profileId === pinnedId)
    : undefined;
  const pinCandidate =
    state.detected.find((app) => app.enabled && app.running && app.foreground) ??
    state.detected.find((app) => app.enabled && app.running);
  const sharedProfileId = state.presence?.profileId ?? null;
  const selectedRunning = running.filter((app) => app.configured && app.enabled);

  const changeIntent = (next: Intent) => {
    if (next === "paused") {
      void actions.pause();
      return;
    }
    const pinTarget = next === "pinned" && !pinnedId ? pinCandidate : undefined;
    if (next === "pinned" && !pinnedId && !pinTarget) return;
    void (async () => {
      if (policy === "paused") {
        const resumed = await actions.resume();
        if (!resumed) return;
      }
      if (pinTarget) {
        await actions.pin(pinTarget.profileId);
        return;
      }
      await actions.setMode(next === "auto" ? "foreground" : "pinned");
    })();
  };

  let helper: ReactNode;
  if (advanced) {
    helper = (
      <>
        <span>Advanced selection: {modeLabel(policy)}.</span>
        <button type="button" className="link-btn" onClick={() => onOpenSettings("behavior")}>
          Change in Settings
        </button>
      </>
    );
  } else if (intent === "pinned") {
    helper = pinnedApp
      ? pinnedApp.running
        ? `Pinned to ${pinnedApp.displayName}. It stays selected until you unpin it.`
        : `Pinned to ${pinnedApp.displayName}. It will be selected when the app is running.`
      : pinnedId
        ? "The pinned app is not available right now. Choose another below."
        : "Pin a running application to keep it selected.";
  } else if (intent === "paused") {
    helper = previewOnly
      ? "The preview is paused. Detection continues locally."
      : "Activity is hidden from Discord until you resume.";
  } else {
    helper = "Follows the application in focus and switches with a short settle time.";
  }

  return (
    <div className="overview-stack view-enter">
      <section className="presence-hero" aria-label="Current Rich Presence preview">
        <div className="presence-hero-head">
          <span className="presence-kicker">Current presence</span>
          <Badge tone={previewOnly ? "warn" : "accent"}>
            {previewOnly ? "Preview only" : "Live"}
          </Badge>
        </div>
        <PresenceCard presence={state.presence} connection={state.connection} compact />
        <div className="presence-hero-foot">
          <div className="presence-controls">
            <Segmented
              label="Selection mode"
              value={intent}
              options={intentOptions}
              onChange={changeIntent}
              disabledValues={pinnedId || pinCandidate ? [] : ["pinned"]}
            />
          </div>
          <p className="presence-helper">{helper}</p>
        </div>
        <div className="presence-scope">
          <span className="status-dot is-preview" aria-hidden="true" />
          <span>{state.environment.publicationScope}</span>
          <Button variant="ghost" size="sm" trailingIcon="arrowRight" onClick={() => onOpenSettings("connection")}>
            What this means
          </Button>
        </div>
      </section>

      <section className="section-block" aria-labelledby="running-heading">
        <div className="section-head">
          <div className="section-head-copy">
            <h2 id="running-heading" className="section-title">
              Running applications
            </h2>
            <p className="section-desc">
              {running.length === 0
                ? "No user-facing windows observed"
                : `${running.length} observed · ${selectedRunning.length} shared`}
            </p>
          </div>
          <Button variant="ghost" size="sm" onClick={() => onOpenApplications()}>
            Manage all
          </Button>
        </div>

        {running.length === 0 ? (
          <div className="agents-empty">
            <EmptyState
              icon="apps"
              title="Nothing running right now"
              body="Open an application with a window. SIGNAL lists user-facing applications and never reads window titles or documents."
              action={
                <Button variant="secondary" size="sm" icon="plus" onClick={() => onOpenApplications()}>
                  Add an application
                </Button>
              }
            />
          </div>
        ) : (
          <ul className="agent-list" aria-label="Running applications">
            {running.slice(0, 8).map((app) => {
              const session = app.sessionStartMs ? now - app.sessionStartMs : null;
              const isPinned = app.profileId !== null && pinnedId === app.profileId;
              const isShared = app.profileId !== null && sharedProfileId === app.profileId;
              return (
                <li key={app.key} className={`agent-card ${isShared ? "is-shared" : ""}`.trim()}>
                  <div className="agent-card-id">
                    <AppIconView
                      appKey={app.key}
                      name={app.displayName}
                      category={app.category}
                      profileId={app.profileId ?? undefined}
                      size={34}
                    />
                    <div className="agent-card-copy">
                      <div className="agent-card-name">
                        <span>{app.displayName}</span>
                        {isShared ? <span className="agent-card-shared">Selected</span> : null}
                        {!app.configured ? <Badge tone="outline">Not shared</Badge> : null}
                      </div>
                      <span className="agent-card-state">
                        {app.foreground ? "In focus" : "Running in background"}
                        {app.configured
                          ? app.enabled
                            ? " · Sharing enabled"
                            : " · Sharing off"
                          : ""}
                      </span>
                    </div>
                  </div>
                  <span className="agent-card-clock">
                    <span className="sr-only">Session elapsed </span>
                    {session !== null ? formatClock(session) : "—"}
                  </span>
                  <div className="agent-card-actions">
                    {app.configured && app.profileId ? (
                      <>
                        <IconButton
                          icon="pin"
                          label={`${isPinned ? "Unpin" : "Pin"} ${app.displayName}`}
                          active={isPinned}
                          disabled={!app.enabled}
                          onClick={() => void actions.pin(isPinned ? null : app.profileId)}
                        />
                        <Button
                          variant="ghost"
                          size="sm"
                          icon="edit"
                          onClick={() => onOpenApplications(app.profileId ?? undefined)}
                        >
                          Edit
                        </Button>
                      </>
                    ) : (
                      <Button
                        variant="secondary"
                        size="sm"
                        icon="plus"
                        onClick={() => onOpenApplications()}
                      >
                        Add
                      </Button>
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </div>
  );
}
