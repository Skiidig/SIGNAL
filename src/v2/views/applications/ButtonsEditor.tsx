import { useEffect, useState } from "react";
import type { PresenceButton } from "../../../lib/types";
import {
  isValidButtonLabel,
  isValidHttpsButtonUrl,
  MAX_BUTTON_LABEL_LENGTH,
  MAX_BUTTON_URL_LENGTH,
  MAX_PRESENCE_BUTTONS,
} from "../../../lib/appArtwork";
import { Icon } from "../../Icons";
import { Button } from "../../Primitives";

export function areButtonsEqual(a: PresenceButton[], b: PresenceButton[]): boolean {
  if (a.length !== b.length) return false;
  return a.every((btn, i) => btn.label === b[i].label && btn.url === b[i].url);
}

/**
 * Presence button editor. When there are no buttons it collapses to one quiet
 * row so the inspector stays calm; existing buttons start expanded, and the
 * editor still enforces the 2-button limit and HTTPS validation.
 */
export function ButtonsEditor({
  idPrefix,
  buttons,
  onChange,
}: {
  idPrefix: string;
  buttons: PresenceButton[];
  onChange: (next: PresenceButton[]) => void;
}) {
  const hasButtons = buttons.length > 0;
  const [open, setOpen] = useState(hasButtons);

  useEffect(() => {
    if (hasButtons) setOpen(true);
  }, [hasButtons]);

  const canAdd = buttons.length < MAX_PRESENCE_BUTTONS;

  const updateRow = (index: number, patch: Partial<PresenceButton>) => {
    onChange(buttons.map((row, i) => (i === index ? { ...row, ...patch } : row)));
  };

  const removeRow = (index: number) => {
    onChange(buttons.filter((_, i) => i !== index));
  };

  const addRow = () => {
    if (!canAdd) return;
    onChange([...buttons, { label: "", url: "" }]);
  };

  if (!open) {
    return (
      <button
        type="button"
        className="buttons-collapse-row"
        aria-expanded="false"
        onClick={() => setOpen(true)}
      >
        <span className="buttons-collapse-copy">
          <span className="field-label">Buttons (max 2)</span>
          <span className="field-hint">None added</span>
        </span>
        <span className="buttons-collapse-meta">
          <span>Add buttons</span>
          <Icon name="chevronDown" size={14} />
        </span>
      </button>
    );
  }

  return (
    <div className="field buttons-editor">
      <div className="buttons-editor-head">
        <span className="field-label">Buttons (max 2)</span>
        <div className="buttons-editor-actions">
          {canAdd ? (
            <Button variant="ghost" size="sm" icon="plus" onClick={addRow}>
              Add button
            </Button>
          ) : null}
          {buttons.length === 0 ? (
            <button
              type="button"
              className="icon-btn"
              aria-label="Collapse buttons"
              title="Collapse buttons"
              onClick={() => setOpen(false)}
            >
              <Icon name="chevronUp" size={14} />
            </button>
          ) : null}
        </div>
      </div>

      {buttons.map((button, index) => {
        const touched = button.label.trim().length > 0 || button.url.trim().length > 0;
        const labelInvalid = touched && !isValidButtonLabel(button.label);
        const urlInvalid = touched && !isValidHttpsButtonUrl(button.url.trim());
        return (
          <div key={`${idPrefix}-${index}`} className="buttons-editor-item">
            <div className="buttons-editor-row">
              <input
                id={`${idPrefix}-label-${index}`}
                type="text"
                className="input"
                value={button.label}
                placeholder={`Button ${index + 1} label`}
                aria-label={`Button ${index + 1} label`}
                maxLength={MAX_BUTTON_LABEL_LENGTH}
                aria-invalid={labelInvalid || undefined}
                onChange={(e) => updateRow(index, { label: e.target.value })}
              />
              <input
                id={`${idPrefix}-url-${index}`}
                type="url"
                className="input mono"
                value={button.url}
                placeholder="https://example.com"
                aria-label={`Button ${index + 1} URL (HTTPS)`}
                maxLength={MAX_BUTTON_URL_LENGTH}
                aria-invalid={urlInvalid || undefined}
                onChange={(e) => updateRow(index, { url: e.target.value })}
              />
              <button
                type="button"
                className="icon-btn"
                aria-label={`Remove button ${index + 1}`}
                title="Remove button"
                onClick={() => removeRow(index)}
              >
                <Icon name="trash" size={14} />
              </button>
            </div>
            {labelInvalid || urlInvalid ? (
              <span className="field-error" role="alert">
                {labelInvalid
                  ? `Label must be 1–${MAX_BUTTON_LABEL_LENGTH} characters.`
                  : `URL must be a valid https:// URL (max ${MAX_BUTTON_URL_LENGTH} characters, no spaces).`}
              </span>
            ) : null}
          </div>
        );
      })}

      <span className="field-hint">
        Up to 2 buttons. On Discord, only other people can click them.
      </span>
    </div>
  );
}
