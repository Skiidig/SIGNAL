import { type KeyboardEvent as ReactKeyboardEvent, type ReactNode, useEffect, useId, useRef, useState } from "react";
import { Icon, type IconName } from "./Icons";
export interface ToastItem {
  id: number;
  tone: "default" | "accent" | "warn" | "danger";
  message: string;
}

export type PillTone = "neutral" | "accent" | "warn" | "danger" | "muted";

export function StatusPill({
  tone = "neutral",
  dot = false,
  live = false,
  children,
}: {
  tone?: PillTone;
  dot?: boolean;
  live?: boolean;
  children: ReactNode;
}) {
  return (
    <span className={`pill pill-${tone}${live ? " is-live" : ""}`}>
      {dot ? <span className="pill-dot" aria-hidden="true" /> : null}
      <span>{children}</span>
    </span>
  );
}

export function Button({
  variant = "secondary",
  size = "md",
  icon,
  children,
  onClick,
  disabled = false,
  title,
  ariaLabel,
  ariaPressed,
  ariaBusy = false,
  autoFocus = false,
  type = "button",
  className = "",
}: {
  variant?: "primary" | "secondary" | "ghost" | "danger";
  size?: "sm" | "md";
  icon?: IconName;
  children: ReactNode;
  onClick?: () => void;
  disabled?: boolean;
  title?: string;
  ariaLabel?: string;
  ariaPressed?: boolean;
  ariaBusy?: boolean;
  autoFocus?: boolean;
  type?: "button" | "submit";
  className?: string;
}) {
  return (
    <button
      type={type}
      className={`btn btn-${variant} ${size === "sm" ? "btn-sm" : ""} ${className}`.trim()}
      onClick={onClick}
      disabled={disabled}
      title={title}
      aria-label={ariaLabel}
      aria-pressed={ariaPressed}
      aria-busy={ariaBusy || undefined}
      autoFocus={autoFocus}
    >
      {icon ? <Icon name={icon} size={14} /> : null}
      <span>{children}</span>
    </button>
  );
}

export function IconButton({
  icon,
  label,
  active = false,
  disabled = false,
  onClick,
}: {
  icon: IconName;
  label: string;
  active?: boolean;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className={`icon-btn ${active ? "is-active" : ""}`.trim()}
      aria-label={label}
      aria-pressed={active}
      title={label}
      disabled={disabled}
      onClick={onClick}
    >
      <Icon name={icon} size={15} />
    </button>
  );
}

export function Segmented<T extends string>({
  label,
  value,
  options,
  disabledValues = [],
  onChange,
}: {
  label: string;
  value: T;
  options: Array<{ value: T; label: string; count?: number }>;
  disabledValues?: T[];
  onChange: (next: T) => void;
}) {
  const btnRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const hasActiveOption = options.some((o) => o.value === value && !disabledValues.includes(o.value));

  const onKeyDown = (event: ReactKeyboardEvent<HTMLButtonElement>, index: number) => {
    const enabled = options.filter((o) => !disabledValues.includes(o.value));
    const currentEnabledIdx = enabled.findIndex((o) => o.value === options[index].value);
    if (currentEnabledIdx === -1) return;
    let nextIdx: number | null = null;
    if (event.key === "ArrowRight") nextIdx = (currentEnabledIdx + 1) % enabled.length;
    if (event.key === "ArrowLeft") nextIdx = (currentEnabledIdx - 1 + enabled.length) % enabled.length;
    if (nextIdx !== null) {
      event.preventDefault();
      const targetValue = enabled[nextIdx].value;
      onChange(targetValue);
      const targetIndex = options.findIndex((o) => o.value === targetValue);
      if (targetIndex >= 0) btnRefs.current[targetIndex]?.focus();
    }
  };

  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((opt, index) => {
        const active = opt.value === value;
        const disabled = disabledValues.includes(opt.value);
        return (
          <button
            key={opt.value}
            ref={(el) => {
              btnRefs.current[index] = el;
            }}
            type="button"
            role="radio"
            aria-checked={active}
            aria-label={opt.label}
            tabIndex={active || !hasActiveOption ? 0 : -1}
            disabled={disabled}
            className={`seg-btn ${active ? "is-active" : ""}`.trim()}
            onClick={() => onChange(opt.value)}
            onKeyDown={(e) => onKeyDown(e, index)}
          >
            <span>{opt.label}</span>
            {typeof opt.count === "number" ? <span className="seg-count">{opt.count}</span> : null}
          </button>
        );
      })}
    </div>
  );
}

export function SwitchRow({
  label,
  description,
  describedBy,
  checked,
  disabled = false,
  pending = false,
  badge,
  onChange,
}: {
  label: string;
  description?: string;
  describedBy?: string;
  checked: boolean;
  disabled?: boolean;
  pending?: boolean;
  badge?: ReactNode;
  onChange: (next: boolean) => void;
}) {
  const descriptionId = useId();
  return (
    <div className="switch-row">
      <div className="switch-copy">
        <span className="switch-label">
          <span>{label}</span>
          {badge}
        </span>
        {description ? <span className="switch-desc" id={descriptionId}>{description}</span> : null}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        aria-describedby={description ? descriptionId : describedBy}
        aria-disabled={pending || undefined}
        aria-busy={pending || undefined}
        disabled={disabled}
        className="switch-btn"
        onClick={() => {
          if (!pending) onChange(!checked);
        }}
      >
        <span className="switch-track" aria-hidden="true">
          <span className="switch-thumb" />
        </span>
      </button>
    </div>
  );
}

export function TextField({
  id,
  label,
  value,
  placeholder,
  hint,
  error,
  mono = false,
  maxLength,
  disabled = false,
  onChange,
}: {
  id: string;
  label: string;
  value: string;
  placeholder?: string;
  hint?: string;
  error?: string | null;
  mono?: boolean;
  maxLength?: number;
  disabled?: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <div className="field">
      <label className="field-label" htmlFor={id}>
        {label}
      </label>
      <input
        id={id}
        type="text"
        className={`input ${mono ? "mono" : ""}`.trim()}
        value={value}
        placeholder={placeholder}
        maxLength={maxLength}
        disabled={disabled}
        aria-invalid={error ? true : undefined}
        onChange={(e) => onChange(e.target.value)}
      />
      {error ? (
        <p className="field-error" role="alert">
          {error}
        </p>
      ) : hint ? (
        <p className="field-hint">{hint}</p>
      ) : null}
    </div>
  );
}

export function NumberField({
  id,
  label,
  value,
  min,
  max,
  step = 1,
  suffix,
  hint,
  disabled = false,
  onChange,
}: {
  id: string;
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  suffix?: string;
  hint?: string;
  disabled?: boolean;
  onChange: (value: number) => void;
}) {
  const [draft, setDraft] = useState(() => String(value));

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const commit = () => {
    const trimmed = draft.trim();
    const parsed = trimmed === "" ? Number.NaN : Number(trimmed);
    if (!Number.isFinite(parsed)) {
      setDraft(String(value));
      return;
    }
    const clamped = Math.min(max, Math.max(min, parsed));
    setDraft(String(clamped));
    if (clamped !== value) onChange(clamped);
  };

  return (
    <div className="field">
      <label className="field-label" htmlFor={id}>
        {label}
      </label>
      <div className="input-suffix-wrap">
        <input
          id={id}
          type="number"
          className="input mono tabular"
          value={draft}
          min={min}
          max={max}
          step={step}
          disabled={disabled}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              commit();
            } else if (e.key === "Escape") {
              setDraft(String(value));
            }
          }}
        />
        {suffix ? <span className="input-suffix">{suffix}</span> : null}
      </div>
      {hint ? <p className="field-hint">{hint}</p> : null}
    </div>
  );
}

export function Disclosure({
  title,
  badge,
  defaultOpen = false,
  children,
}: {
  title: string;
  badge?: ReactNode;
  defaultOpen?: boolean;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <div className="disclosure">
      <button
        type="button"
        className="disclosure-trigger"
        aria-expanded={open}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span className="disclosure-trigger-left">
          <span>{title}</span>
        </span>
        <span className="disclosure-trigger-right">
          {badge}
          <Icon name="chevronDown" size={15} className="disclosure-chevron" />
        </span>
      </button>
      {open ? <div className="disclosure-body">{children}</div> : null}
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  body,
  action,
}: {
  icon: IconName;
  title: string;
  body: string;
  action?: ReactNode;
}) {
  return (
    <div className="empty-box">
      <Icon name={icon} size={18} />
      <h3>{title}</h3>
      <p>{body}</p>
      {action}
    </div>
  );
}

export function ToastRegion({ toasts }: { toasts: ToastItem[] }) {
  if (toasts.length === 0) return null;
  return (
    <div className="toast-region" role="status" aria-live="polite">
      {toasts.map((item) => (
        <div key={item.id} className={`toast is-${item.tone}`}>
          <Icon name={item.tone === "warn" || item.tone === "danger" ? "alert" : "check"} size={14} />
          <span>{item.message}</span>
        </div>
      ))}
    </div>
  );
}
