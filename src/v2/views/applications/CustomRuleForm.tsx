import { useState, type RefObject } from "react";
import type { Category, PresenceButton } from "../../../lib/types";
import type { UiRule } from "../../types";
import {
  isValidButtonLabel,
  isValidHttpsButtonUrl,
  isValidHttpsIconUrl,
} from "../../../lib/appArtwork";
import { Icon } from "../../Icons";
import { Button, NumberField, TextField } from "../../Primitives";
import { ButtonsEditor } from "./ButtonsEditor";
import { IconUrlField } from "./ArtworkSourceField";
import type { CustomRuleDraftInput } from "./types";

export function CustomRuleForm({
  drawerOpen,
  drawerCloseRef,
  onCreateRule,
  onCreated,
  onCancel,
}: {
  drawerOpen: boolean;
  drawerCloseRef: RefObject<HTMLButtonElement | null>;
  onCreateRule: (draft: CustomRuleDraftInput) => Promise<UiRule | null>;
  onCreated: (rule: UiRule) => void;
  onCancel: () => void;
}) {
  const [name, setName] = useState("");
  const [exe, setExe] = useState("");
  const [path, setPath] = useState("");
  const [exclude, setExclude] = useState("");
  const [category, setCategory] = useState<Category>("development");
  const [priority, setPriority] = useState(60);
  const [iconUrl, setIconUrl] = useState("");
  const [buttons, setButtons] = useState<PresenceButton[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const submit = async () => {
    if (submitting) return;
    if (!name.trim()) {
      setError("Enter a display name.");
      return;
    }
    if (!exe.trim()) {
      setError("Enter an executable name (for example, app.exe).");
      return;
    }
    if (iconUrl.trim() && !isValidHttpsIconUrl(iconUrl.trim())) {
      setError("Icon URL must be a valid https:// URL.");
      return;
    }
    const nonEmptyButtons = buttons
      .map((button) => ({ label: button.label.trim(), url: button.url.trim() }))
      .filter((button) => button.label.length > 0 || button.url.length > 0);
    if (
      nonEmptyButtons.some(
        (button) => !isValidButtonLabel(button.label) || !isValidHttpsButtonUrl(button.url),
      )
    ) {
      setError("Each button needs a 1–32 char label and a valid https:// URL.");
      return;
    }

    setError(null);
    setSubmitting(true);
    try {
      const created = await onCreateRule({
        displayName: name,
        exeName: exe,
        pathContains: path,
        excludePath: exclude,
        category,
        priority,
        iconUrl: iconUrl.trim() || undefined,
        buttons: nonEmptyButtons,
      });
      if (!created) {
        setError("The rule could not be saved. Review the values and try again.");
        return;
      }
      onCreated(created);
    } catch {
      setError("The rule could not be saved. Review the values and try again.");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="inspector-shell" aria-label="Create custom rule">
      <div className="inspector-header">
        <div className="panel-head">
          <div>
            <h2 className="panel-title">New custom rule</h2>
            <p className="panel-desc">
              New rules stay off until you turn on Show on Discord after saving.
            </p>
          </div>
          {drawerOpen ? (
            <button
              ref={drawerCloseRef}
              type="button"
              className="icon-btn"
              aria-label="Close inspector"
              onClick={onCancel}
            >
              <Icon name="close" size={16} />
            </button>
          ) : null}
        </div>
      </div>

      <div className="inspector-scroll">
        <TextField
          id="custom-name"
          label="Display name"
          value={name}
          placeholder="e.g. Godot Engine"
          onChange={setName}
        />
        <TextField
          id="custom-exe"
          label="Executable name"
          value={exe}
          placeholder="e.g. Godot.exe"
          mono
          onChange={setExe}
        />
        <TextField
          id="custom-path"
          label="Optional folder constraint"
          value={path}
          placeholder="e.g. Tools\\Godot"
          hint="Only matches when the app runs from a folder containing this text. Folder paths are never shown on Discord."
          mono
          onChange={setPath}
        />
        <TextField
          id="custom-exclude"
          label="Optional exclusion fragment"
          value={exclude}
          placeholder="e.g. WindowsApps\\Vendor"
          hint="Ignore a match when its path contains this text."
          mono
          onChange={setExclude}
        />
        <IconUrlField
          id="custom-icon-url"
          value={iconUrl}
          appName={name}
          exeName={exe}
          allowAutoIcon
          hint="Optional. Leave blank for automatic icon detection."
          onChange={setIconUrl}
        />
        <ButtonsEditor idPrefix="custom-btn" buttons={buttons} onChange={setButtons} />
        <div className="form-grid-2">
          <div className="field">
            <label className="field-label" htmlFor="custom-category">
              Category
            </label>
            <select
              id="custom-category"
              className="select"
              value={category}
              onChange={(e) => setCategory(e.target.value as Category)}
            >
              <option value="agent">Agent</option>
              <option value="development">Development</option>
              <option value="creative">Creative</option>
              <option value="browser">Browser</option>
              <option value="other">Other</option>
            </select>
          </div>
          <NumberField
            id="custom-priority"
            label="Priority"
            value={priority}
            min={0}
            max={1000}
            onChange={setPriority}
          />
        </div>

        {error ? (
          <p className="field-error" role="alert">
            {error}
          </p>
        ) : null}
      </div>

      <div className="inspector-footer">
        <div className="inspector-footer-actions">
          <Button
            variant="primary"
            size="sm"
            disabled={submitting}
            ariaBusy={submitting}
            onClick={() => void submit()}
          >
            {submitting ? "Creating…" : "Create rule"}
          </Button>
          <Button variant="ghost" size="sm" onClick={onCancel}>
            Cancel
          </Button>
        </div>
      </div>
    </div>
  );
}
