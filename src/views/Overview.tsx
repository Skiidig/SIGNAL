// Primary Overview: current presence, one-sentence selection intent, running apps.
import type { ReactNode } from "react";
import type { DashboardState, SelectionMode } from "../lib/types";
import type { SignalActions } from "../state/useSignal";
import type { SettingsTab } from "../lib/ui";
import { PresenceCard } from "../components/PresenceCard";
import {
  AppGlyph,
  Button,
  EmptyState,
  IconButton,
  Segmented,
  useNow,
} from "../components/ui";
import { agentStateLabel, formatClock, modeLabel } from "../lib/format";

type Intent = "auto" | "pinned" | "paused";

const intentOptions: Array<{ value: Intent; label: string }> = [
  { value: "auto", label: "Auto-detect" },
  { value: "pinned", label: "Pinned" },
  { value: "paused", label: "Paused" },
];

export function Overview({
  state,
  actions,
  onOpenAgent,
  onOpenSettings,
}: {
  state: DashboardState;
  actions: SignalActions;
  onOpenAgent: (profileId?: string) => void;
  onOpenSettings: (tab?: SettingsTab) => void;
}) {
  const now = useNow(1000);
  const running = state.detected
    .filter((app) => app.running)
    .sort(
      (a, b) =>
        Number(b.foreground) - Number(a.foreground) ||
        b.priority - a.priority ||
        a.displayName.localeCompare(b.displayName),
    );
  const policy: SelectionMode = state.selection.mode;
  const intent: Intent =
    policy === "pinned" ? "pinned" : policy === "paused" ? "paused" : "auto";
  const advanced = policy === "activeAgent" || policy === "priority";
  const pinnedId = state.selection.pinnedProfileId;
  const pinnedApp = pinnedId
    ? state.detected.find((app) => app.profileId === pinnedId)
    : undefined;
  const pinCandidate =
    running.find((app) => app.enabled && app.foreground) ??
    running.find((app) => app.enabled);
  const sharedProfileId = state.presence?.profileId ?? null;
  const sharedLabel =
    state.connection.mode === "mock"
      ? "Previewing"
      : state.connection.state === "ready"
        ? "Sharing"
        : "Selected";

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
        <span>Using advanced selection: {modeLabel(policy)}.</span>
        <button
          type="button"
          className="link-btn"
          onClick={() => onOpenSettings("behavior")}
        >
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
        : "Pin a running app below to share it.";
  } else if (intent === "paused") {
    helper = "Activity is hidden from Discord until you resume.";
  } else {
    helper = "Follows the app in focus and switches automatically.";
  }

  return (
    <div className="overview-stack view-enter">
      <section className="presence-hero" aria-label="Current Rich Presence">
        <div className="presence-hero-head">
          <span className="presence-kicker">Current presence</span>
        </div>
        <PresenceCard
          presence={state.presence}
          connection={state.connection}
          compact
        />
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
      </section>

      <section className="section-block" aria-labelledby="detected-agents-heading">
        <div className="section-head">
          <div className="section-head-copy">
            <h2 id="detected-agents-heading" className="section-title">
              Detected agents
            </h2>
            <p className="section-desc">
              {running.length === 0
                ? "Nothing running right now"
                : `${running.length} running`}
            </p>
          </div>
          <Button variant="ghost" size="sm" onClick={() => onOpenAgent()}>
            Manage all
          </Button>
        </div>

        {running.length === 0 ? (
          <div className="agents-empty">
            <EmptyState
              icon="apps"
              title="No running apps detected"
              body="Open an AI coding agent or another monitored application. SIGNAL lists detected apps here automatically."
              action={
                <Button
                  variant="secondary"
                  size="sm"
                  icon="plus"
                  onClick={() => onOpenAgent()}
                >
                  Manage profiles
                </Button>
              }
            />
          </div>
        ) : (
          <ul className="agent-list" aria-label="Running applications">
            {running.map((app) => {
              const session = app.sessionStartMs ? now - app.sessionStartMs : null;
              const isPinned = pinnedId === app.profileId;
              const isShared = sharedProfileId === app.profileId;
              return (
                <li
                  key={app.profileId}
                  className={`agent-card ${isShared ? "is-shared" : ""}`.trim()}
                >
                  <div className="agent-card-id">
                    <AppGlyph
                      name={app.displayName}
                      category={app.category}
                      profileId={app.profileId}
                      size={36}
                    />
                    <div className="agent-card-copy">
                      <div className="agent-card-name">
                        <span>{app.displayName}</span>
                        {isShared ? (
                          <span className="agent-card-shared">{sharedLabel}</span>
                        ) : null}
                      </div>
                      <span className="agent-card-state">{agentStateLabel(app)}</span>
                    </div>
                  </div>
                  <span className="agent-card-clock">
                    <span className="sr-only">Session elapsed </span>
                    {session !== null ? formatClock(session) : "—"}
                  </span>
                  <div className="agent-card-actions">
                    <IconButton
                      icon="pin"
                      label={`${isPinned ? "Unpin" : "Pin"} ${app.displayName}`}
                      active={isPinned}
                      onClick={() => void actions.pin(isPinned ? null : app.profileId)}
                    />
                    <Button
                      variant="ghost"
                      size="sm"
                      icon="edit"
                      onClick={() => onOpenAgent(app.profileId)}
                    >
                      Edit
                    </Button>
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
