import { useState, type RefObject } from "react";
import type { ConnectionInfo } from "../../../lib/types";
import type { UiRule, UiRunningApp, UiSettings } from "../../types";
import { AppIcon, Icon } from "../../Icons";
import { DiscordPreviewCard } from "../../DiscordPreviewCard";
import { Button, Disclosure, NumberField, SwitchRow, TextField } from "../../Primitives";
import { shownStatusLabel } from "../../autoShow";
import { ArtworkSourceField } from "./ArtworkSourceField";
import { ButtonsEditor } from "./ButtonsEditor";
import type { PendingNavigation, SanitizedDraft } from "./types";

/**
 * The single mounted Discord preview. The orchestrator mounts this either in
 * the inspector body (compact widths) or in the ultrawide preview rail, never
 * both. Renders the native-sanitized draft preview only.
 */
export function DraftPreview({
  previewRule,
  sanitizedStatus,
  previewStartMs,
  connection,
  settings,
  isDraft,
}: {
  previewRule: UiRule | null;
  sanitizedStatus: SanitizedDraft["status"];
  previewStartMs: number | null;
  connection?: ConnectionInfo;
  settings: UiSettings;
  /** True when the inspector draft has unsaved edits (or is a new rule). */
  isDraft: boolean;
}) {
  // The inspector always previews a rule, never the live delivered presence,
  // so the card stays a draft preview unless edits/a real update are pending.
  const hasUnsavedEdits = isDraft;
  return (
    <>
      {sanitizedStatus === "error" ? (
        <div className="inline-alert is-danger" role="alert">
          <span>
            Draft preview unavailable: the text could not be sanitized. Raw draft text is not
            shown here.
          </span>
        </div>
      ) : null}
      {previewRule ? (
        <DiscordPreviewCard
          rule={previewRule}
          appKey={previewRule.key}
          exeName={previewRule.exeName}
          connection={connection}
          startMs={previewStartMs}
          mode={settings.selectionMode}
          neutralKey={settings.neutralArtwork.largeImage ?? "signal_neutral"}
          live={settings.discordMode === "live"}
          isDraft
          updatePending={hasUnsavedEdits || connection?.publicationPending === true}
        />
      ) : null}
    </>
  );
}

export interface RuleInspectorProps {
  draft: UiRule;
  selectedRule: UiRule;
  isNewRule: boolean;
  isDirty: boolean;
  saving: boolean;
  isLiveTransport: boolean;
  isSelectedForPreview: boolean;
  isUltrawide: boolean;
  drawerOpen: boolean;
  drawerCloseRef: RefObject<HTMLButtonElement | null>;
  pendingNav: PendingNavigation | null;
  previewRule: UiRule | null;
  sanitizedStatus: SanitizedDraft["status"];
  previewStartMs: number | null;
  connection?: ConnectionInfo;
  settings: UiSettings;
  runningApps: UiRunningApp[];
  updateDraft: (updater: (current: UiRule) => UiRule) => void;
  onCloseRequest: () => void;
  onSave: () => Promise<boolean>;
  onDiscardDraft: () => void;
  onDirtySave: () => void | Promise<void>;
  onDirtyDiscard: () => void;
  onDirtyStay: () => void;
  onToggleEnabled: (ruleId: string, enabled: boolean) => Promise<boolean>;
  onResetRule: (ruleId: string) => void;
  onDeleteRule: (ruleId: string) => void;
  onPin: (profileId: string | null) => void;
}

export function RuleInspector({
  draft,
  selectedRule,
  isNewRule,
  isDirty,
  saving,
  isLiveTransport,
  isSelectedForPreview,
  isUltrawide,
  drawerOpen,
  drawerCloseRef,
  pendingNav,
  previewRule,
  sanitizedStatus,
  previewStartMs,
  connection,
  settings,
  runningApps,
  updateDraft,
  onCloseRequest,
  onSave,
  onDiscardDraft,
  onDirtySave,
  onDirtyDiscard,
  onDirtyStay,
  onToggleEnabled,
  onResetRule,
  onDeleteRule,
  onPin,
}: RuleInspectorProps) {
  const [savingEnabled, setSavingEnabled] = useState(false);

  const sourceLabel =
    draft.source === "builtin"
      ? "Built-in app"
      : draft.source === "custom"
        ? "Custom app"
        : "Added app";
  const subtitle = [draft.company?.trim(), sourceLabel, isNewRule ? "Suggested defaults" : ""]
    .filter(Boolean)
    .join(" · ");

  const runningApp = runningApps.find((item) => item.key === draft.key || item.profileId === draft.id);
  const runningDetail = runningApp
    ? `${runningApp.windowCount} ${runningApp.windowCount === 1 ? "window" : "windows"} · ${runningApp.processCount} ${runningApp.processCount === 1 ? "process" : "processes"}`
    : draft.running
      ? "Running (hidden from the Running list)"
      : "Not running";

  const headerStatus = isDirty ? (
    <span className="status-line is-warn">
      <span className="status-dot is-warn" aria-hidden="true" />
      <span className="status-text">Unsaved changes</span>
    </span>
  ) : isSelectedForPreview ? (
    <span className={`status-line${isLiveTransport ? " is-live" : ""}`.trim()}>
      <span
        className={`status-dot ${isLiveTransport ? "is-live" : "is-active"}`}
        aria-hidden="true"
      />
      <span className="status-text">{isLiveTransport ? "Live" : "Selected"}</span>
    </span>
  ) : (
    <span className="status-line">
      <span className={`status-dot ${draft.enabled ? "is-active" : "is-off"}`} aria-hidden="true" />
      <span className="status-text">
        {isNewRule
          ? draft.enabled
            ? "Shown on Discord"
            : "Not shown"
          : shownStatusLabel(selectedRule.shownStatus, selectedRule.running)}
      </span>
    </span>
  );

  const smartToggleDescription =
    settings.autoShowMode === "smart" && !isNewRule
      ? {
          auto: "Shown automatically while this app is open. Turn off to mute it in Smart Auto.",
          explicit: "When on, this app can appear on your Discord status when selected.",
          muted: "Muted in Smart Auto. Turn on to allow this app again.",
          blocked:
            "Hidden by Smart Auto. Turn on to allow this specific app, overriding the default block.",
          off: "When on, this app can appear on your Discord status when selected. New apps start off.",
        }[selectedRule.shownStatus]
      : "When on, this app can appear on your Discord status when selected. New apps start off.";

  return (
    <div
      className="inspector-shell"
      aria-label={`${draft.displayName || "Application"} inspector`}
    >
      <div className="inspector-header">
        <div className="panel-head">
          <div className="inspector-head-main">
            <AppIcon
              profileId={draft.id}
              appKey={draft.key}
              exeName={draft.exeName}
              name={draft.displayName}
              category={draft.category}
              size={38}
            />
            <div className="inspector-head-copy">
              <h2 className="panel-title">{draft.displayName || "Untitled app"}</h2>
              <p className="panel-desc">{subtitle}</p>
            </div>
          </div>

          <div className="inspector-head-actions">
            <span className="inspector-status">{headerStatus}</span>
            {drawerOpen ? (
              <button
                ref={drawerCloseRef}
                type="button"
                className="icon-btn"
                aria-label="Close inspector"
                onClick={onCloseRequest}
              >
                <Icon name="close" size={16} />
              </button>
            ) : null}
          </div>
        </div>

        {pendingNav ? (
          <div
            className="dirty-guard"
            role="alertdialog"
            aria-label="Unsaved changes confirmation"
          >
            <span>
              You have unsaved edits to <strong>{selectedRule.displayName}</strong>.
            </span>
            <div className="dirty-guard-actions">
              <Button
                variant="primary"
                size="sm"
                disabled={saving}
                onClick={() => void onDirtySave()}
              >
                Save &amp; continue
              </Button>
              <Button variant="secondary" size="sm" onClick={onDirtyDiscard}>
                Discard changes
              </Button>
              <Button variant="ghost" size="sm" autoFocus onClick={onDirtyStay}>
                Stay
              </Button>
            </div>
          </div>
        ) : null}
      </div>

      <div className="inspector-scroll">
        <SwitchRow
          label="Show on Discord"
          description={smartToggleDescription}
          checked={isNewRule ? draft.enabled : selectedRule.enabled}
          pending={savingEnabled}
          onChange={async (checked) => {
            if (isNewRule) {
              updateDraft((current) => ({ ...current, enabled: checked }));
              return;
            }
            setSavingEnabled(true);
            try {
              if (await onToggleEnabled(draft.id, checked)) {
                updateDraft((current) =>
                  current.id === draft.id ? { ...current, enabled: checked } : current,
                );
              }
            } finally {
              setSavingEnabled(false);
            }
          }}
        />

        {draft.identity === "basenameOnly" ? (
          <div className="inline-alert">
            <span>
              <strong>Review identity:</strong> matched by executable name only without publisher
              metadata.
            </span>
          </div>
        ) : null}

        {!isUltrawide ? (
          <div className="apps-inspector-inline-preview">
            <DraftPreview
              previewRule={previewRule}
              sanitizedStatus={sanitizedStatus}
              previewStartMs={previewStartMs}
              connection={connection}
              settings={settings}
              isDraft={isDirty || isNewRule}
            />
          </div>
        ) : null}

        <TextField
          id="inspector-display-name"
          label="Display name"
          value={draft.displayName}
          maxLength={64}
          disabled={draft.source === "builtin"}
          hint={
            draft.source === "builtin"
              ? "Built-in app names can't be changed."
              : undefined
          }
          onChange={(val) => updateDraft((current) => ({ ...current, displayName: val }))}
        />

        <TextField
          id="inspector-details"
          label="Activity details"
          value={draft.details}
          placeholder="e.g. Working in workspace"
          hint="Local file paths (C:\\...) and tokens are automatically redacted to [path hidden]."
          maxLength={128}
          onChange={(val) => updateDraft((current) => ({ ...current, details: val }))}
        />

        <TextField
          id="inspector-state"
          label="Activity state (optional)"
          value={draft.state}
          placeholder={
            draft.bridgeSupported && draft.bridgeEnabled && settings.allowBridgeMetadata
              ? "Blank uses opted-in bridge metadata"
              : "e.g. Editing components"
          }
          hint={
            draft.bridgeSupported
              ? "Manual text overrides bridge metadata; leave blank to use bridge metadata when enabled."
              : undefined
          }
          maxLength={128}
          onChange={(val) => updateDraft((current) => ({ ...current, state: val }))}
        />

        <ArtworkSourceField
          iconUrl={draft.iconUrl}
          largeImage={draft.artwork.largeImage}
          appName={draft.displayName}
          exeName={draft.exeName}
          allowAutoIcon={draft.source !== "builtin"}
          onChange={({ iconUrl, largeImage }) =>
            updateDraft((current) => ({
              ...current,
              iconUrl,
              artwork: { ...current.artwork, largeImage },
            }))
          }
        />

        <ButtonsEditor
          idPrefix="inspector-btn"
          buttons={draft.buttons ?? []}
          onChange={(buttons) => updateDraft((current) => ({ ...current, buttons }))}
        />

        <SwitchRow
          label="Show session elapsed timer"
          checked={draft.showSessionTimer}
          onChange={(checked) =>
            updateDraft((current) => ({ ...current, showSessionTimer: checked }))
          }
        />

        <Disclosure
          title="Advanced & technical details"
          badge={<span className="disclosure-meta">{draft.capability}</span>}
        >
          <div className="form-grid-2">
            <TextField
              id="inspector-large-text"
              label="Large image text"
              value={draft.artwork.largeText ?? ""}
              maxLength={128}
              onChange={(val) =>
                updateDraft((current) => ({
                  ...current,
                  artwork: { ...current.artwork, largeText: val || null },
                }))
              }
            />
            <TextField
              id="inspector-small-text"
              label="Small image text"
              value={draft.artwork.smallText ?? ""}
              maxLength={128}
              onChange={(val) =>
                updateDraft((current) => ({
                  ...current,
                  artwork: { ...current.artwork, smallText: val || null },
                }))
              }
            />
          </div>

          <div className="form-grid-2">
            <TextField
              id="inspector-small-asset"
              label="Small image key"
              value={draft.artwork.smallImage ?? ""}
              maxLength={64}
              mono
              onChange={(val) =>
                updateDraft((current) => ({
                  ...current,
                  artwork: { ...current.artwork, smallImage: val || null },
                }))
              }
            />
            <NumberField
              id="inspector-priority"
              label="Selection priority"
              value={draft.priority}
              min={0}
              max={1000}
              onChange={(val) => updateDraft((current) => ({ ...current, priority: val }))}
            />
          </div>

          <TextField
            id="inspector-appid-override"
            label="Per-app Discord Application ID (optional)"
            value={draft.discordAppId ?? ""}
            placeholder="Uses global ID if blank"
            mono
            maxLength={20}
            onChange={(val) =>
              updateDraft((current) => ({ ...current, discordAppId: val || null }))
            }
          />

          {draft.bridgeSupported ? (
            <SwitchRow
              label="Use local bridge metadata"
              description="Reads opt-in local bridge metadata only when Activity state is blank and privacy allows it."
              checked={draft.bridgeEnabled}
              onChange={(checked) =>
                updateDraft((current) => ({ ...current, bridgeEnabled: checked }))
              }
            />
          ) : null}

          <dl className="kv-list">
            <div className="kv-item">
              <dt>Executable(s)</dt>
              <dd className="mono">{draft.exeNames.join(", ")}</dd>
            </div>
            <div className="kv-item">
              <dt>Canonical key</dt>
              <dd className="mono">{draft.key}</dd>
            </div>
            <div className="kv-item">
              <dt>Identity confidence</dt>
              <dd>{draft.identity}</dd>
            </div>
            <div className="kv-item">
              <dt>Running</dt>
              <dd className="tabular">{runningDetail}</dd>
            </div>
          </dl>
        </Disclosure>
      </div>

      <div className="inspector-footer">
        <div className="inspector-footer-actions">
          <Button
            variant="primary"
            size="sm"
            disabled={saving || (!isDirty && !isNewRule)}
            onClick={() => void onSave()}
          >
            {saving ? "Saving…" : isNewRule ? "Add application" : "Save changes"}
          </Button>
          {isDirty ? (
            <Button variant="ghost" size="sm" onClick={onDiscardDraft}>
              Discard
            </Button>
          ) : null}
        </div>

        {!isNewRule ? (
          <div className="inspector-footer-actions">
            <Button
              variant="secondary"
              size="sm"
              icon="pin"
              ariaLabel={`${settings.pinnedProfileId === draft.id ? "Unpin" : "Pin"} ${draft.displayName}`}
              disabled={
                settings.pinnedProfileId !== draft.id && !selectedRule.enabled
              }
              onClick={() => onPin(settings.pinnedProfileId === draft.id ? null : draft.id)}
            >
              {settings.pinnedProfileId === draft.id ? "Unpin" : "Pin"}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => {
                onResetRule(draft.id);
                onDiscardDraft();
              }}
            >
              Reset defaults
            </Button>
            {draft.source !== "builtin" ? (
              <Button
                variant="danger"
                size="sm"
                icon="trash"
                onClick={() => onDeleteRule(draft.id)}
              >
                Remove
              </Button>
            ) : null}
          </div>
        ) : null}
      </div>
    </div>
  );
}
