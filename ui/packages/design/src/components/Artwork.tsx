import { useMemo, useState, type ReactNode } from "react";
import { cx } from "../util";

function hash(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
}

/**
 * A generated cover for items without artwork: a warm colour field with
 * concentric grooves, offset per item. Deterministic for a given seed.
 * Returns an SVG data URL so it can also feed the ambient light.
 */
export function generatedCover(seed: string): string {
  const h = hash(seed);
  const hue = h % 360;
  const hue2 = (hue + 25 + ((h >> 9) % 50)) % 360;
  const cx = 120 + ((h >> 3) % 160);
  const cy = 120 + ((h >> 11) % 160);
  const rings = Array.from({ length: 16 }, (_, i) => {
    const r = 30 + i * 22;
    const o = (0.03 + (i % 3) * 0.018).toFixed(3);
    return `<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="#fff" stroke-opacity="${o}" stroke-width="${1 + (i % 2)}"/>`;
  }).join("");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="400" viewBox="0 0 400 400"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue} 42% 34%)"/><stop offset="1" stop-color="hsl(${hue2} 38% 14%)"/></linearGradient></defs><rect width="400" height="400" fill="url(#g)"/>${rings}<circle cx="${cx}" cy="${cy}" r="26" fill="hsl(${hue2} 55% 62%)" fill-opacity="0.85"/><circle cx="${cx}" cy="${cy}" r="3" fill="#141312"/></svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

export interface ArtworkProps {
  src?: string | undefined;
  /** Used as the seed for the generated fallback, e.g. "Artist — Album". */
  seed: string;
  /** Alt text. Pass "" when the title is already next to the artwork. */
  alt: string;
  size?: number | string;
  className?: string;
  /** Adds the soft glow of the artwork's own colours beneath it. */
  glow?: boolean;
  /**
   * A different image for the glow, e.g. a still frame of an animated cover,
   * so the blurred copy isn't redrawn every frame. Defaults to the cover.
   */
  glowSrc?: string | undefined;
  /** Eagerly prepare the visible cover and its adjacent swipe targets. */
  loading?: "eager" | "lazy";
  /** view-transition-name, so the cover can morph between views. Must be unique on screen. */
  transitionName?: string | undefined;
  /** Drawn over the cover and clipped to it, e.g. a moving version of it. */
  children?: ReactNode;
}

export function Artwork({
  src,
  seed,
  alt,
  size,
  className,
  glow = false,
  glowSrc,
  loading = "lazy",
  transitionName,
  children,
}: ArtworkProps) {
  const [failed, setFailed] = useState<string>();
  const url = useMemo(
    () => (src && failed !== src ? src : generatedCover(seed)),
    [src, failed, seed],
  );
  return (
    <span
      className={cx("ta-artwork", className)}
      data-glow={glow || undefined}
      style={{
        ...(size === undefined ? {} : { width: size, height: size }),
        ...(transitionName ? { viewTransitionName: transitionName } : {}),
      }}
    >
      {glow && <img className="ta-artwork__glow" src={glowSrc ?? url} alt="" aria-hidden="true" />}
      <img
        className="ta-artwork__image"
        src={url}
        alt={alt}
        loading={loading}
        decoding="async"
        onLoad={
          loading === "eager"
            ? (e) => {
                void e.currentTarget.decode?.().catch(() => {});
              }
            : undefined
        }
        onError={() => setFailed(src)}
      />
      {children && <span className="ta-artwork__overlay">{children}</span>}
    </span>
  );
}
