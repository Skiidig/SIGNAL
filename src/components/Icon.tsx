import type { ReactNode } from "react";

export type IconName =
  | "overview"
  | "apps"
  | "presence"
  | "settings"
  | "diagnostics"
  | "pause"
  | "play"
  | "clear"
  | "pin"
  | "search"
  | "plus"
  | "close"
  | "chevronDown"
  | "external"
  | "refresh"
  | "copy"
  | "check"
  | "alert"
  | "clock"
  | "terminal"
  | "link"
  | "shield"
  | "trash"
  | "edit"
  | "arrowRight";

const paths: Record<IconName, ReactNode> = {
  overview: (
    <>
      <path d="M4 13a8 8 0 1 1 16 0" />
      <path d="M12 13l3.2-3.2" />
      <path d="M4 13h2M18 13h2" />
      <circle cx="12" cy="13" r="1.2" />
    </>
  ),
  apps: (
    <>
      <rect x="4" y="4" width="6.5" height="6.5" rx="1.4" />
      <rect x="13.5" y="4" width="6.5" height="6.5" rx="1.4" />
      <rect x="4" y="13.5" width="6.5" height="6.5" rx="1.4" />
      <rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.4" />
    </>
  ),
  presence: (
    <>
      <circle cx="12" cy="12" r="1.7" />
      <path d="M8.5 8.5a5 5 0 0 0 0 7" />
      <path d="M15.5 8.5a5 5 0 0 1 0 7" />
      <path d="M5.8 5.8a9 9 0 0 0 0 12.4" />
      <path d="M18.2 5.8a9 9 0 0 1 0 12.4" />
    </>
  ),
  settings: (
    <>
      <path d="M4 7h9M17 7h3M4 17h3M11 17h9" />
      <circle cx="15" cy="7" r="2" />
      <circle cx="9" cy="17" r="2" />
    </>
  ),
  diagnostics: (
    <>
      <rect x="3.5" y="4" width="17" height="16" rx="2.2" />
      <path d="M7 13h2.6l1.6-4 2.2 7 1.4-3H17" />
    </>
  ),
  pause: (
    <>
      <rect x="7" y="5" width="3.4" height="14" rx="1.2" />
      <rect x="13.6" y="5" width="3.4" height="14" rx="1.2" />
    </>
  ),
  play: <path d="M8 5.5l10 6.5-10 6.5z" />,
  clear: (
    <>
      <circle cx="12" cy="12" r="8.2" />
      <path d="M9 9l6 6M15 9l-6 6" />
    </>
  ),
  pin: (
    <>
      <path d="M9 4h6l-1 5 3 3v1H7v-1l3-3z" />
      <path d="M12 13v7" />
    </>
  ),
  search: (
    <>
      <circle cx="10.8" cy="10.8" r="5.8" />
      <path d="M15.2 15.2L20 20" />
    </>
  ),
  plus: <path d="M12 5v14M5 12h14" />,
  close: <path d="M6 6l12 12M18 6L6 18" />,
  chevronDown: <path d="M6 9l6 6 6-6" />,
  external: (
    <>
      <path d="M14 4h6v6" />
      <path d="M20 4l-8.5 8.5" />
      <path d="M18 14v4.5A1.5 1.5 0 0 1 16.5 20h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6H10" />
    </>
  ),
  refresh: (
    <>
      <path d="M19 8.5A7.5 7.5 0 1 0 19.2 15" />
      <path d="M19 4v5h-5" />
    </>
  ),
  copy: (
    <>
      <rect x="8" y="8" width="11" height="11" rx="2" />
      <path d="M16 8V6.5A1.5 1.5 0 0 0 14.5 5h-9A1.5 1.5 0 0 0 4 6.5v9A1.5 1.5 0 0 0 5.5 17H8" />
    </>
  ),
  check: <path d="M5 12.5l4.5 4.5L19 7" />,
  alert: (
    <>
      <path d="M12 4.5L21 20H3z" />
      <path d="M12 10v4.5M12 17.2v.2" />
    </>
  ),
  clock: (
    <>
      <circle cx="12" cy="12" r="8" />
      <path d="M12 7.5V12l3 2" />
    </>
  ),
  terminal: (
    <>
      <rect x="3.5" y="5" width="17" height="14" rx="2" />
      <path d="M7 9.5l2.5 2.5L7 14.5M12 15h4.5" />
    </>
  ),
  link: (
    <>
      <path d="M10 13.8a4 4 0 0 0 5.6 0l2.2-2.2a4 4 0 0 0-5.6-5.6L11 7.2" />
      <path d="M14 10.2a4 4 0 0 0-5.6 0l-2.2 2.2a4 4 0 0 0 5.6 5.6l1.2-1.2" />
    </>
  ),
  shield: (
    <>
      <path d="M12 3.5l7 2.5v5.5c0 4.4-2.8 7.5-7 9-4.2-1.5-7-4.6-7-9V6z" />
      <path d="M9 12l2.2 2.2L15.5 10" />
    </>
  ),
  trash: (
    <>
      <path d="M4.5 7h15M9 7V4.8h6V7M6.5 7l.8 12.2h9.4L17.5 7" />
      <path d="M10 11v5M14 11v5" />
    </>
  ),
  edit: (
    <>
      <path d="M4 20h4l10.5-10.5a2.1 2.1 0 0 0-3-3L5 17z" />
      <path d="M13.5 6.5l3 3" />
    </>
  ),
  arrowRight: <path d="M5 12h13M13 6.5l5.5 5.5L13 17.5" />,
};

export function Icon({
  name,
  size = 18,
  className,
}: {
  name: IconName;
  size?: number;
  className?: string;
}) {
  return (
    <svg
      aria-hidden="true"
      focusable="false"
      className={className}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.7"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      {paths[name]}
    </svg>
  );
}
