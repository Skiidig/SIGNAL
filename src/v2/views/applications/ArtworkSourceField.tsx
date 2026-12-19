import { useEffect, useState } from "react";
import {
  AUTHORIZED_ARTWORK_KEYS,
  AUTHORIZED_ARTWORK_LABELS,
  isValidHttpsIconUrl,
  MAX_ICON_URL_LENGTH,
  resolveAutoIconUrl,
  resolveLocalFirstPreviewUrl,
} from "../../../lib/appArtwork";
import { Icon } from "../../Icons";

export type ArtworkSource = "automatic" | "bundled" | "custom";

const SIGNAL_NEUTRAL_KEY = "signal_neutral";
const BUNDLED_KEYS = new Set<string>([SIGNAL_NEUTRAL_KEY, ...AUTHORIZED_ARTWORK_KEYS]);

function isHttpsUrl(value: string): boolean {
  return value.trim().toLowerCase().startsWith("https://");
}

/** How long a typed icon URL must sit unchanged before its thumbnail loads. */
export const ICON_URL_PREVIEW_DEBOUNCE_MS = 300;

export function deriveArtworkSource(
  iconUrl: string | null,
  largeImage: string | null,
): ArtworkSource {
  if (iconUrl !== null) return "custom";
  const trimmed = (largeImage ?? "").trim();
  // A URL is never a bundled asset key: URL-backed built-ins (Tier-2 CDN and
  // custom-ID Tier-1) stay in Automatic mode rather than "bundled".
  if (trimmed.length > 0 && !isHttpsUrl(trimmed)) return "bundled";
  return "automatic";
}

/** Validated HTTPS icon URL input with a compact inline preview. */
export function IconUrlField({
  id,
  value,
  appName = "",
  exeName = "",
  allowAutoIcon = true,
  label = "Icon URL (HTTPS)",
  hint,
  onChange,
}: {
  id: string;
  value: string;
  appName?: string;
  exeName?: string;
  allowAutoIcon?: boolean;
  label?: string;
  hint?: string;
  onChange: (value: string) => void;
}) {
  const trimmed = value.trim();
  const validUrl = trimmed.length > 0 && isValidHttpsIconUrl(trimmed);
  const invalidUrl = trimmed.length > 0 && !validUrl;
  const autoUrl =
    trimmed.length === 0 && allowAutoIcon ? resolveAutoIconUrl(appName, exeName) : null;
  // Local-first: built-in CDN art (typed or auto-detected) maps to its bundled
  // local copy; arbitrary custom HTTPS URLs pass through unchanged.
  const previewCandidate =
    (validUrl ? resolveLocalFirstPreviewUrl(trimmed) : null) ??
    (autoUrl ? resolveLocalFirstPreviewUrl(autoUrl) : null);
  // Debounce/guard: typing fires a thumbnail load at most once the URL has
  // been unchanged for ICON_URL_PREVIEW_DEBOUNCE_MS, never per keystroke.
  const [debouncedPreviewSrc, setDebouncedPreviewSrc] = useState<string | null>(null);
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setDebouncedPreviewSrc(previewCandidate);
    }, ICON_URL_PREVIEW_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [previewCandidate]);
  const previewSrc = debouncedPreviewSrc;
  const previewIsRemote = previewSrc !== null && previewSrc.startsWith("https://");
  const [loadError, setLoadError] = useState(false);

  useEffect(() => {
    setLoadError(false);
  }, [previewSrc]);

  return (
    <div className="field icon-url-field">
      <label className="field-label" htmlFor={id}>
        {label}
      </label>
      <div className="icon-url-row">
        <div
          className={`icon-url-thumb${previewSrc && !loadError ? " is-loaded" : ""}`}
          aria-hidden="true"
          title={
            previewSrc
              ? loadError
                ? "Icon preview could not load"
                : "Icon preview"
              : "No icon preview"
          }
        >
          {previewSrc && !loadError ? (
            <img
              src={previewSrc}
              alt=""
              width={24}
              height={24}
              draggable={false}
              referrerPolicy={previewIsRemote ? "no-referrer" : undefined}
              onError={() => setLoadError(true)}
            />
          ) : (
            <Icon name="apps" size={15} />
          )}
        </div>
        <input
          id={id}
          type="url"
          className="input mono"
          value={value}
          placeholder="https://cdn.example.com/icon.png"
          maxLength={MAX_ICON_URL_LENGTH}
          aria-invalid={invalidUrl || undefined}
          onChange={(e) => onChange(e.target.value)}
        />
      </div>
      {invalidUrl ? (
        <span className="field-error" role="alert">
          Must be a valid https:// URL (max {MAX_ICON_URL_LENGTH} characters, no spaces).
        </span>
      ) : loadError ? (
        <span className="field-hint">
          Preview could not load. Check the link or pick another source.
        </span>
      ) : (
        <span className="field-hint">
          {hint ?? "Paste a direct https:// image link. Up to 256 characters."}
        </span>
      )}
    </div>
  );
}

/**
 * One Artwork source selector for the inspector: Automatic, Bundled asset, or
 * Custom HTTPS URL. Switching source clears the inactive field so a stale URL
 * or artwork key can never silently override the chosen source.
 */
export function ArtworkSourceField({
  iconUrl,
  largeImage,
  appName,
  exeName,
  allowAutoIcon = true,
  onChange,
}: {
  iconUrl: string | null;
  largeImage: string | null;
  appName: string;
  exeName: string;
  allowAutoIcon?: boolean;
  onChange: (next: { iconUrl: string | null; largeImage: string | null }) => void;
}) {
  const source = deriveArtworkSource(iconUrl, largeImage);
  const rawBundledValue = (largeImage ?? "").trim();
  const bundledValue = isHttpsUrl(rawBundledValue) ? "" : rawBundledValue;
  const currentBundled = bundledValue.length > 0;
  const currentAuthorized = currentBundled && BUNDLED_KEYS.has(bundledValue);

  const changeSource = (next: ArtworkSource) => {
    if (next === source) return;
    if (next === "automatic") {
      onChange({ iconUrl: null, largeImage: null });
      return;
    }
    if (next === "bundled") {
      onChange({
        iconUrl: null,
        largeImage: currentBundled ? bundledValue : SIGNAL_NEUTRAL_KEY,
      });
      return;
    }
    onChange({ iconUrl: iconUrl ?? "", largeImage: null });
  };

  return (
    <div className="field artwork-source-field">
      <label className="field-label" htmlFor="inspector-artwork-source">
        Artwork source
      </label>
      <select
        id="inspector-artwork-source"
        className="select"
        value={source}
        onChange={(e) => changeSource(e.target.value as ArtworkSource)}
      >
        <option value="automatic">Automatic</option>
        <option value="bundled">Bundled asset</option>
        <option value="custom">Custom HTTPS URL</option>
      </select>

      {source === "automatic" ? (
        <p className="field-hint">
          SIGNAL picks a matching icon when it has one; otherwise it uses the neutral SIGNAL
          image.
        </p>
      ) : null}

      {source === "bundled" ? (
        <div className="artwork-subfield">
          <label className="field-label" htmlFor="inspector-artwork-bundled">
            Bundled artwork
          </label>
          <select
            id="inspector-artwork-bundled"
            className="select"
            value={bundledValue || SIGNAL_NEUTRAL_KEY}
            onChange={(e) =>
              onChange({
                iconUrl: null,
                largeImage: e.target.value || SIGNAL_NEUTRAL_KEY,
              })
            }
          >
            <option value={SIGNAL_NEUTRAL_KEY}>SIGNAL neutral fallback</option>
            {AUTHORIZED_ARTWORK_KEYS.map((key) => (
              <option key={key} value={key}>
                {AUTHORIZED_ARTWORK_LABELS[key] ?? key}
              </option>
            ))}
            {currentBundled && !currentAuthorized ? (
              <option value={bundledValue}>{bundledValue} (not bundled)</option>
            ) : null}
          </select>
          <p className="field-hint">
            Uses a bundled SIGNAL artwork asset that is safe to preview locally.
          </p>
        </div>
      ) : null}

      {source === "custom" ? (
        <div className="artwork-subfield">
          <IconUrlField
            id="inspector-icon-url"
            label="Icon URL (HTTPS)"
            value={iconUrl ?? ""}
            appName={appName}
            exeName={exeName}
            allowAutoIcon={allowAutoIcon}
            hint={
              allowAutoIcon
                ? "Leave blank to fall back to automatic detection."
                : "Leave blank to use the neutral SIGNAL image."
            }
            onChange={(value) => onChange({ iconUrl: value, largeImage: null })}
          />
        </div>
      ) : null}
    </div>
  );
}
