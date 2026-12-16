import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Icon, type IconName } from "./Icon";
import { getProfileIcon } from "../lib/appArtwork";
import {
  capabilityDescription,
  categoryLabel,
  connectionUserLabel,
} from "../lib/format";
import type { CapabilityLevel, Category, ConnectionInfo } from "../lib/types";

export function useNow(intervalMs = 1000, active = true): number {
  const [now, setNow] = useState(() => Date.now());
  const [hidden, setHidden] = useState(() => document.hidden);

  useEffect(() => {
    const onVisibility = () => setHidden(document.hidden);
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);

  useEffect(() => {
    if (!active || hidden) return;
    const tick = () => setNow(Date.now());
    tick();
    const timer = window.setInterval(tick, intervalMs);
    return () => window.clearInterval(timer);
  }, [intervalMs, active, hidden]);

  return now;
}

type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";

export function Button({
  children,
  variant = "secondary",
  size = "md",
  icon,
  trailingIcon,
  onClick,
  disabled,
  type = "button",
  className = "",
  title,
  ariaBusy = false,
  ariaLabel,
}: {
  children?: ReactNode;
  variant?: ButtonVariant;
  size?: "sm" | "md";
  icon?: IconName;
  trailingIcon?: IconName;
  onClick?: () => void;
  disabled?: boolean;
  type?: "button" | "submit";
  className?: string;
  title?: string;
  ariaBusy?: boolean;
  ariaLabel?: string;
}) {
  return (
    <button
      type={type}
      className={`btn btn-${variant} btn-${size} ${className}`.trim()}
      onClick={onClick}
      disabled={disabled}
      title={title}
      aria-busy={ariaBusy || undefined}
      aria-label={ariaLabel}
    >
      {icon ? <Icon name={icon} size={size === "sm" ? 14 : 15} /> : null}
      {children ? <span>{children}</span> : null}
      {trailingIcon ? <Icon name={trailingIcon} size={size === "sm" ? 14 : 15} /> : null}
    </button>
  );
}

export function IconButton({
  icon,
  label,
  onClick,
  active = false,
  disabled = false,
  size = 16,
}: {
  icon: IconName;
  label: string;
  onClick?: () => void;
  active?: boolean;
  disabled?: boolean;
  size?: number;
}) {
  return (
    <button
      type="button"
      className={`icon-btn ${active ? "is-active" : ""}`.trim()}
      aria-label={label}
      title={label}
      aria-pressed={active || undefined}
      onClick={onClick}
      disabled={disabled}
    >
      <Icon name={icon} size={size} />
    </button>
  );
}

type BadgeTone =
  | "neutral"
  | "accent"
  | "green"
  | "amber"
  | "red"
  | "warn"
  | "danger"
  | "outline";

export function Badge({
  children,
  tone = "neutral",
  title,
}: {
  children: ReactNode;
  tone?: BadgeTone;
  title?: string;
}) {
  return (
    <span className={`badge badge-${tone}`} title={title}>
      {children}
    </span>
  );
}

export function CapabilityBadge({
  level,
  bridged = false,
}: {
  level: CapabilityLevel;
  bridged?: boolean;
}) {
  const tone = level === "L3" ? "accent" : level === "L2" ? "neutral" : "outline";
  return (
    <Badge
      tone={tone}
      title={`${capabilityDescription(level)}${bridged ? " Metadata currently supplied by a bridge." : ""}`}
    >
      {level}
      {bridged ? <span className="badge-dot" aria-hidden="true" /> : null}
    </Badge>
  );
}

export function Switch({
  checked,
  onChange,
  label,
  disabled = false,
}: {
  checked: boolean;
  onChange: (value: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      className={`switch ${checked ? "is-on" : ""}`.trim()}
      onClick={() => onChange(!checked)}
      disabled={disabled}
    >
      <span className="switch-thumb" aria-hidden="true" />
    </button>
  );
}

export function SwitchField({
  label,
  description,
  checked,
  onChange,
  disabled = false,
  badge,
}: {
  label: string;
  description: string;
  checked: boolean;
  onChange: (value: boolean) => void;
  disabled?: boolean;
  badge?: ReactNode;
}) {
  return (
    <div className={`switch-field ${disabled ? "is-disabled" : ""}`.trim()}>
      <div className="switch-copy">
        <div className="switch-title">
          <span>{label}</span>
          {badge}
        </div>
        <p>{description}</p>
      </div>
      <Switch checked={checked} onChange={onChange} label={label} disabled={disabled} />
    </div>
  );
}

export function Segmented<T extends string>({
  label,
  value,
  options,
  onChange,
  disabled = false,
  disabledValues,
}: {
  label: string;
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (value: T) => void;
  disabled?: boolean;
  disabledValues?: T[];
}) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((option) => {
        const optionDisabled = disabled || Boolean(disabledValues?.includes(option.value));
        return (
          <label
            key={option.value}
            className={`segment ${value === option.value ? "is-selected" : ""} ${optionDisabled ? "is-disabled" : ""}`.trim()}
          >
            <input
              type="radio"
              name={label.replace(/\s+/g, "-").toLowerCase()}
              value={option.value}
              checked={value === option.value}
              onChange={() => onChange(option.value)}
              disabled={optionDisabled}
            />
            <span>{option.label}</span>
          </label>
        );
      })}
    </div>
  );
}

export function Field({
  label,
  htmlFor,
  hint,
  error,
  children,
}: {
  label: string;
  htmlFor?: string;
  hint?: string;
  error?: string | null;
  children: ReactNode;
}) {
  return (
    <div className="field">
      <label htmlFor={htmlFor}>{label}</label>
      {children}
      {error ? (
        <p className="field-error" id={htmlFor ? `${htmlFor}-error` : undefined} role="alert">
          {error}
        </p>
      ) : hint ? (
        <p className="field-hint" id={htmlFor ? `${htmlFor}-hint` : undefined}>
          {hint}
        </p>
      ) : null}
    </div>
  );
}

export function TextField({
  id,
  label,
  value,
  onChange,
  hint,
  error,
  placeholder,
  mono = false,
  maxLength,
  disabled = false,
}: {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  hint?: string;
  error?: string | null;
  placeholder?: string;
  mono?: boolean;
  maxLength?: number;
  disabled?: boolean;
}) {
  return (
    <Field label={label} htmlFor={id} hint={hint} error={error}>
      <input
        id={id}
        className={`input ${mono ? "mono" : ""}`.trim()}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        placeholder={placeholder}
        maxLength={maxLength}
        aria-invalid={error ? true : undefined}
        aria-describedby={
          error ? `${id}-error` : hint ? `${id}-hint` : undefined
        }
        disabled={disabled}
        spellCheck={false}
      />
    </Field>
  );
}

/** Compact search field used by list views. Labelled for screen readers. */
export function SearchInput({
  value,
  onChange,
  label,
  placeholder = "Search",
}: {
  value: string;
  onChange: (value: string) => void;
  label: string;
  placeholder?: string;
}) {
  return (
    <div className="search-input">
      <Icon name="search" size={15} />
      <input
        type="search"
        value={value}
        aria-label={label}
        placeholder={placeholder}
        onChange={(event) => onChange(event.target.value)}
        spellCheck={false}
      />
      {value ? (
        <button
          type="button"
          className="search-clear"
          aria-label="Clear search"
          onClick={() => onChange("")}
        >
          <Icon name="close" size={13} />
        </button>
      ) : null}
    </div>
  );
}

export function NumberField({
  id,
  label,
  value,
  onCommit,
  min,
  max,
  step = 1,
  hint,
  suffix,
  disabled = false,
}: {
  id: string;
  label: string;
  value: number;
  onCommit: (value: number) => void;
  min: number;
  max: number;
  step?: number;
  hint?: string;
  suffix?: string;
  disabled?: boolean;
}) {
  const [draft, setDraft] = useState(String(value));
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setDraft(String(value));
    setError(null);
  }, [value]);

  const commit = () => {
    const parsed = Number(draft);
    if (!Number.isFinite(parsed)) {
      setError("Enter a number.");
      return;
    }
    const rounded = Math.round(parsed);
    if (rounded < min || rounded > max) {
      setError(`Use a value between ${min} and ${max}.`);
      return;
    }
    setError(null);
    if (rounded !== value) onCommit(rounded);
  };

  return (
    <Field label={label} htmlFor={id} hint={hint} error={error}>
      <div className="input-with-suffix">
        <input
          id={id}
          className="input mono"
          type="number"
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.currentTarget.blur();
            }
          }}
          min={min}
          max={max}
          step={step}
          disabled={disabled}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? `${id}-error` : hint ? `${id}-hint` : undefined}
        />
        {suffix ? <span className="input-suffix">{suffix}</span> : null}
      </div>
    </Field>
  );
}

export function Section({
  title,
  description,
  actions,
  children,
  className = "",
}: {
  title: string;
  description?: string;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={`panel ${className}`.trim()}>
      <header className="panel-header">
        <div>
          <h2>{title}</h2>
          {description ? <p>{description}</p> : null}
        </div>
        {actions ? <div className="panel-actions">{actions}</div> : null}
      </header>
      <div className="panel-body">{children}</div>
    </section>
  );
}

export function EmptyState({
  icon = "apps",
  title,
  body,
  action,
}: {
  icon?: IconName;
  title: string;
  body: string;
  action?: ReactNode;
}) {
  return (
    <div className="empty-state">
      <div className="empty-icon">
        <Icon name={icon} size={20} />
      </div>
      <h3>{title}</h3>
      <p>{body}</p>
      {action ? <div className="empty-action">{action}</div> : null}
    </div>
  );
}

export function Stat({
  label,
  value,
  detail,
  mono = false,
  spanFull = false,
}: {
  label: string;
  value: ReactNode;
  detail?: string;
  mono?: boolean;
  spanFull?: boolean;
}) {
  return (
    <div className={`stat ${spanFull ? "stat-span" : ""}`.trim()}>
      <span className="stat-label">{label}</span>
      <span className={`stat-value ${mono ? "mono" : ""}`.trim()}>{value}</span>
      {detail ? <span className="stat-detail">{detail}</span> : null}
    </div>
  );
}

export function AppGlyph({
  name,
  category,
  profileId,
  size = 34,
  framed = false,
}: {
  name: string;
  category: Category;
  profileId?: string;
  size?: number;
  framed?: boolean;
}) {
  const iconUrl = profileId ? getProfileIcon(profileId) : null;
  const initials = useMemo(() => {
    const words = name.trim().split(/\s+/).filter(Boolean);
    if (words.length === 0) return "?";
    if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
    return (words[0][0] + words[1][0]).toUpperCase();
  }, [name]);

  if (iconUrl) {
    const img = (
      <img
        className="app-art"
        src={iconUrl}
        alt=""
        width={size}
        height={size}
      />
    );
    if (framed) {
      return (
        <span
          className="presence-art-frame"
          style={{ width: size, height: size }}
          aria-hidden="true"
        >
          {img}
        </span>
      );
    }
    return img;
  }

  return (
    <span
      className="app-monogram"
      style={{
        width: size,
        height: size,
        fontSize: Math.max(11, Math.round(size * 0.38)),
      }}
      aria-hidden="true"
      title={categoryLabel(category)}
    >
      {initials}
    </span>
  );
}

export function ConnectionPill({ connection }: { connection: ConnectionInfo }) {
  const stateClass =
    connection.mode === "mock"
      ? connection.state === "error"
        ? "bad"
        : connection.state === "mockReady"
          ? "wait"
          : "idle"
      : connection.state === "ready"
        ? "ok"
        : connection.state === "backoff" ||
            connection.state === "connecting" ||
            connection.state === "handshaking"
          ? "wait"
          : connection.state === "error"
            ? "bad"
            : "idle";
  return (
    <span className={`connection-pill connection-${stateClass}`}>
      <span className="status-dot" aria-hidden="true" />
      <span>{connectionUserLabel(connection)}</span>
      {connection.rateLimited ? <span className="pill-note">queued</span> : null}
    </span>
  );
}

export function Modal({
  open,
  title,
  description,
  onClose,
  children,
  footer,
  width = 520,
}: {
  open: boolean;
  title: string;
  description?: string;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  width?: number;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  }, [open]);

  return (
    <dialog
      ref={ref}
      className="modal"
      style={{ width }}
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === ref.current) onClose();
      }}
    >
      <div className="modal-inner">
        <header className="modal-header">
          <div>
            <h2 id={titleId}>{title}</h2>
            {description ? <p>{description}</p> : null}
          </div>
          <IconButton icon="close" label="Close dialog" onClick={onClose} />
        </header>
        <div className="modal-body">{children}</div>
        {footer ? <footer className="modal-footer">{footer}</footer> : null}
      </div>
    </dialog>
  );
}

type ToastTone = "info" | "success" | "error";

type ToastItem = { id: number; tone: ToastTone; message: string };

const ToastContext = createContext<(tone: ToastTone, message: string) => void>(
  () => undefined,
);

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toast, setToast] = useState<ToastItem | null>(null);
  const nextId = useRef(1);
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
    };
  }, []);

  const notify = useCallback((tone: ToastTone, message: string) => {
    const id = nextId.current++;
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
    }
    setToast({ id, tone, message });
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      setToast((current) => (current?.id === id ? null : current));
    }, 2800);
  }, []);

  return (
    <ToastContext.Provider value={notify}>
      {children}
      <div className="toasts" aria-live="polite" aria-atomic="true">
        {toast ? (
          <div
            key={toast.id}
            className={`toast toast-${toast.tone} ${toast.tone === "error" ? "is-error" : ""}`.trim()}
            role={toast.tone === "error" ? "alert" : "status"}
          >
            <Icon
              name={
                toast.tone === "error"
                  ? "alert"
                  : toast.tone === "success"
                    ? "check"
                    : "presence"
              }
              size={14}
            />
            <span>{toast.message}</span>
          </div>
        ) : null}
      </div>
    </ToastContext.Provider>
  );
}

export function useToast() {
  return useContext(ToastContext);
}
