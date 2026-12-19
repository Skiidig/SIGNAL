import { useEffect, useState, type ReactNode } from "react";
import type { Category } from "../lib/types";
import { resolveBundledProfileIcon } from "../lib/appArtwork";
import { commands } from "../lib/bridge";

export type IconName =
  | "overview"
  | "apps"
  | "settings"
  | "diagnostics"
  | "recap"
  | "pause"
  | "play"
  | "clear"
  | "pin"
  | "search"
  | "plus"
  | "close"
  | "chevronDown"
  | "chevronUp"
  | "chevronRight"
  | "eye"
  | "eyeOff"
  | "sidebar"
  | "refresh"
  | "copy"
  | "check"
  | "alert"
  | "clock"
  | "terminal"
  | "shield"
  | "trash"
  | "edit"
  | "external"
  | "sliders"
  | "arrowRight"
  | "presence"
  | "info";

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
  recap: (
    <>
      <path d="M5 20h14" />
      <path d="M7.5 20v-5M12 20V8.5M16.5 20v-8.5" />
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
  chevronUp: <path d="M6 15l6-6 6 6" />,
  eye: (
    <>
      <path d="M3 12s3.5-6.5 9-6.5S21 12 21 12s-3.5 6.5-9 6.5S3 12 3 12z" />
      <circle cx="12" cy="12" r="2.8" />
    </>
  ),
  eyeOff: (
    <>
      <path d="M4 5l16 14" />
      <path d="M10.6 6.1A9.6 9.6 0 0 1 12 5.5c5.5 0 9 6.5 9 6.5a17.6 17.6 0 0 1-3.4 4M6.6 8A16.9 16.9 0 0 0 3 12s3.5 6.5 9 6.5c1.5 0 2.8-.4 4-1" />
    </>
  ),
  chevronRight: <path d="M9 6l6 6-6 6" />,
  sidebar: (
    <>
      <rect x="3.5" y="4.5" width="17" height="15" rx="2" />
      <path d="M9 4.5v15" />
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
  external: (
    <>
      <path d="M14 4h6v6" />
      <path d="M20 4l-8.5 8.5" />
      <path d="M18 14v4.5A1.5 1.5 0 0 1 16.5 20h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6H10" />
    </>
  ),
  sliders: (
    <>
      <path d="M4 7h10M18 7h2M4 17h4M12 17h8" />
      <circle cx="16" cy="7" r="2" />
      <circle cx="10" cy="17" r="2" />
    </>
  ),
  arrowRight: (
    <>
      <path d="M5 12h14" />
      <path d="M13 6l6 6-6 6" />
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
  info: (    <>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 11v5M12 8v.2" />
    </>
  ),
};

export function Icon({
  name,
  size = 16,
  className = "",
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
      strokeWidth="1.65"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      {paths[name]}
    </svg>
  );
}

export function BrandMark({ size = 28, className = "" }: { size?: number; className?: string }) {
  return (
    <img
      src="/assets/brand/signal_neutral.png"
      width={size}
      height={size}
      className={className}
      alt=""
      aria-hidden="true"
      draggable={false}
    />
  );
}

// Monochrome graphite tints for monogram fallbacks. Green stays reserved for
// brand, live presence, and active switches.
const categoryTint: Record<Category, string> = {
  agent: "#D5D8DE",
  development: "#C9CED6",
  creative: "#D1CDC8",
  browser: "#C4C9D2",
  other: "#B1B8AE",
};

const NATIVE_ICON_CACHE_LIMIT = 256;
const NATIVE_ICON_NEGATIVE_TTL_MS = 30_000;
type NativeIconEntry = { src: string | null; retryAt: number };

const nativeIconCache = new Map<string, NativeIconEntry>();
const nativeIconRequests = new Map<string, Promise<string | null>>();

function readNativeIcon(appKey: string): {
  hit: boolean;
  src: string | null;
  retryInMs: number | null;
} {
  const entry = nativeIconCache.get(appKey);
  if (!entry) return { hit: false, src: null, retryInMs: null };
  if (entry.src !== null) {
    nativeIconCache.delete(appKey);
    nativeIconCache.set(appKey, entry);
    return { hit: true, src: entry.src, retryInMs: null };
  }
  const retryInMs = entry.retryAt - Date.now();
  if (retryInMs <= 0) {
    nativeIconCache.delete(appKey);
    return { hit: false, src: null, retryInMs: null };
  }
  return { hit: true, src: null, retryInMs };
}

function rememberNativeIcon(appKey: string, src: string | null) {
  nativeIconCache.delete(appKey);
  nativeIconCache.set(appKey, {
    src,
    retryAt: src === null ? Date.now() + NATIVE_ICON_NEGATIVE_TTL_MS : 0,
  });
  while (nativeIconCache.size > NATIVE_ICON_CACHE_LIMIT) {
    const oldest = nativeIconCache.keys().next().value;
    if (oldest === undefined) break;
    nativeIconCache.delete(oldest);
  }
}

function loadNativeIcon(appKey: string): Promise<string | null> {
  const pending = nativeIconRequests.get(appKey);
  if (pending) return pending;
  const request = commands
    .getAppIcon(appKey)
    .then((payload) => {
      const candidate = payload.dataUrl?.trim() ?? "";
      const src =
        candidate.startsWith("data:image/png;base64,") && candidate.length <= 96 * 1024
          ? candidate
          : null;
      rememberNativeIcon(appKey, src);
      return src;
    })
    .catch(() => {
      rememberNativeIcon(appKey, null);
      return null;
    })
    .finally(() => {
      nativeIconRequests.delete(appKey);
    });
  nativeIconRequests.set(appKey, request);
  return request;
}

export function AppIcon({
  profileId,
  appKey,
  exeName,
  name,
  category,
  size = 32,
}: {
  profileId?: string | null;
  appKey?: string | null;
  exeName?: string | null;
  name: string;
  category: Category;
  size?: number;
}) {
  const bundled = resolveBundledProfileIcon(profileId, exeName, name);
  // Keyed by the failing src so a different icon retries immediately, while a
  // broken image (missing bundled file, undecodable native data) degrades to
  // the monogram below instead of rendering a broken-image box.
  const [failedSrc, setFailedSrc] = useState<string | null>(null);
  const [nativeSrc, setNativeSrc] = useState<string | null>(() => {
    if (!appKey) return null;
    const cached = readNativeIcon(appKey);
    return cached.hit ? cached.src : null;
  });

  useEffect(() => {
    if (bundled || !appKey) {
      setNativeSrc(null);
      return;
    }
    let cancelled = false;
    let retryTimer: number | null = null;
    let attempts = 0;
    const load = () => {
      attempts += 1;
      void loadNativeIcon(appKey).then((src) => {
        if (cancelled) return;
        setNativeSrc(src);
        if (src === null && attempts < 2) {
          retryTimer = window.setTimeout(load, NATIVE_ICON_NEGATIVE_TTL_MS);
        }
      });
    };
    const cached = readNativeIcon(appKey);
    if (cached.hit) {
      setNativeSrc(cached.src);
      if (cached.src === null && cached.retryInMs !== null) {
        retryTimer = window.setTimeout(load, cached.retryInMs);
      }
    } else {
      setNativeSrc(null);
      load();
    }
    return () => {
      cancelled = true;
      if (retryTimer !== null) window.clearTimeout(retryTimer);
    };
  }, [appKey, bundled]);

  const src = bundled ?? nativeSrc;

  if (src && failedSrc !== src) {
    return (
      <span className="app-icon-box" style={{ width: size, height: size }}>
        <img
          src={src}
          alt=""
          className="app-icon-img"
          width={size}
          height={size}
          draggable={false}
          onError={() => setFailedSrc(src)}
        />
      </span>
    );
  }

  const monogram = name.trim().slice(0, 2).toUpperCase() || "AP";
  const color = categoryTint[category] ?? "#B1B8AE";

  return (
    <span
      className="app-icon-box"
      style={{ width: size, height: size, color }}
      aria-hidden="true"
    >
      <svg width={size * 0.62} height={size * 0.62} viewBox="0 0 24 24" fill="none">
        <rect x="3" y="3" width="18" height="18" rx="4" stroke={color} strokeWidth="1.5" opacity="0.55" />
        <text
          x="12"
          y="15.2"
          textAnchor="middle"
          fill={color}
          fontSize="9.5"
          fontWeight="600"
          fontFamily="Segoe UI Variable Text, Segoe UI, sans-serif"
        >
          {monogram}
        </text>
      </svg>
    </span>
  );
}
