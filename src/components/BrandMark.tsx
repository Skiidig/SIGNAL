interface BrandMarkProps {
  size?: number;
  className?: string;
}

/**
 * SIGNAL Relay symbol: the owner-approved three-polygon mark.
 * Rendered as a bundled local PNG so the dashboard, tray and desktop icons all
 * share one canonical mark with genuine alpha and no baked-in tile.
 */
export function BrandMark({ size = 24, className }: BrandMarkProps) {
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
