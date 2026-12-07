import { useState } from "react";

interface Layer {
  key: number;
  src: string;
}

/**
 * Keeps the previous artwork visible while the next one fades in over it, then
 * drops the old layer. Works everywhere (CSS cannot transition background-image
 * outside Chromium).
 */
function useCrossfade(src: string | undefined) {
  const [state, setState] = useState<{ src: string | undefined; layers: Layer[]; next: number }>(
    () => ({ src, layers: src ? [{ key: 0, src }] : [], next: 1 }),
  );
  if (state.src !== src) {
    // Adjusting state while rendering when a prop changes (React's documented pattern).
    setState((s) => ({
      src,
      // Keep at most two old layers in case animations never finish (e.g. hidden).
      layers: src ? [...s.layers.slice(-2), { key: s.next, src }] : [],
      next: s.next + 1,
    }));
  }
  const settle = (key: number) =>
    setState((s) => ({ ...s, layers: s.layers.filter((l) => l.key >= key) }));
  return { layers: state.layers, settle };
}

export interface AmbientBackdropProps {
  /** Artwork URL whose colours light the interface. */
  src?: string | undefined;
  /** Fill the nearest positioned ancestor instead of the viewport (previews, embedded frames). */
  contained?: boolean;
}

/**
 * The album-art light behind all glass. Mount once per app, at the root.
 * Brightness is capped by the `ambient.opacity` token, which the contrast
 * check uses as its worst case.
 */
export function AmbientBackdrop({ src, contained = false }: AmbientBackdropProps) {
  const { layers, settle } = useCrossfade(src);
  return (
    <div className="ta-ambient" data-contained={contained || undefined} aria-hidden="true">
      {layers.map((l, i) => (
        <div
          key={l.key}
          className="ta-ambient__light"
          data-entering={i > 0 || undefined}
          style={{ backgroundImage: `url("${l.src}")` }}
          onAnimationEnd={() => settle(l.key)}
        />
      ))}
    </div>
  );
}

export interface ImmersiveBackdropProps {
  src?: string | undefined;
  /** Colour fields drift only while music plays. */
  playing: boolean;
}

/**
 * Dynamic background for the dedicated Now Playing view. Uses the album
 * colours from the nearest `--ta-art-*` scope. Fills its positioned parent.
 */
export function ImmersiveBackdrop({ src, playing }: ImmersiveBackdropProps) {
  const { layers, settle } = useCrossfade(src);
  return (
    <div className="ta-immersive" data-playing={playing || undefined} aria-hidden="true">
      {layers.map((l, i) => (
        <div
          key={l.key}
          className="ta-immersive__art"
          data-entering={i > 0 || undefined}
          style={{ backgroundImage: `url("${l.src}")` }}
          onAnimationEnd={() => settle(l.key)}
        />
      ))}
      <div className="ta-immersive__field" data-field="a" />
      <div className="ta-immersive__field" data-field="b" />
      <div className="ta-immersive__scrim" />
    </div>
  );
}
