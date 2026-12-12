import { useEffect, useRef, type PointerEvent } from "react";
import { curvePoints } from "../sound/response";
import { clampBand, type EqBand, type EqPreset } from "../sound/types";
import { cx } from "../util";

const W = 800;
const H = 220;
const F0 = 20;
const F1 = 20000;
const GRID_FREQS = [50, 100, 200, 500, 1000, 2000, 5000, 10000];
const x = (f: number) => (Math.log(f / F0) / Math.log(F1 / F0)) * W;
const freqAt = (px: number) => F0 * Math.pow(F1 / F0, Math.min(Math.max(px, 0), W) / W);

export interface EqCurveProps {
  preset: EqPreset;
  sampleRate?: number | undefined;
  selected?: number | undefined;
  onSelect?: ((index: number) => void) | undefined;
  /** Makes the dots draggable: drag for frequency and gain, scroll on a dot for Q. */
  onBandChange?: ((index: number, band: EqBand) => void) | undefined;
  className?: string;
}

/**
 * The EQ's response from 20 Hz to 20 kHz with a dot per band. One image for assistive tech:
 * the sliders or the band table next to it carry the same values.
 */
export function EqCurve({
  preset,
  sampleRate,
  selected,
  onSelect,
  onBandChange,
  className,
}: EqCurveProps) {
  const svg = useRef<SVGSVGElement>(null);
  const dragging = useRef<number | null>(null);
  const latest = useRef({ preset, onBandChange });
  useEffect(() => {
    latest.current = { preset, onBandChange };
  });
  const interactive = onBandChange !== undefined;

  const points = curvePoints(preset, 200, sampleRate);
  const peak = Math.max(
    0,
    ...points.map((p) => Math.abs(p.db)),
    ...preset.bands.map((b) => Math.abs(b.gainDb)),
  );
  const range = Math.max(12, Math.ceil(peak / 6) * 6);
  const y = (db: number) => ((range - db) / (2 * range)) * H;
  const dbAt = (py: number) => range - (Math.min(Math.max(py, 0), H) / H) * 2 * range;
  const line = points
    .map((p, i) => `${i ? "L" : "M"}${x(p.freq).toFixed(1)} ${y(p.db).toFixed(1)}`)
    .join("");

  // Scroll on a dot changes its Q; React's wheel listener is passive, so attach our own.
  useEffect(() => {
    const el = svg.current;
    if (!el || !interactive) return;
    const onWheel = (e: WheelEvent) => {
      const i = Number((e.target as Element).getAttribute("data-band"));
      const band = latest.current.preset.bands[i];
      if (!band) return;
      e.preventDefault();
      const q = Math.round(band.q * (e.deltaY < 0 ? 1.1 : 1 / 1.1) * 100) / 100;
      latest.current.onBandChange?.(i, clampBand({ ...band, q }));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [interactive]);

  const move = (e: PointerEvent<SVGSVGElement>) => {
    const i = dragging.current;
    const band = i === null ? undefined : preset.bands[i];
    const r = svg.current?.getBoundingClientRect();
    if (i === null || !band || !onBandChange || !r || !r.width || !r.height) return;
    const px = ((e.clientX - r.left) / r.width) * W;
    const py = ((e.clientY - r.top) / r.height) * H;
    onBandChange(
      i,
      clampBand({
        ...band,
        freqHz: Math.round(freqAt(px)),
        gainDb: Math.round(dbAt(py) * 10) / 10,
      }),
    );
  };
  const stop = () => {
    dragging.current = null;
  };

  return (
    <svg
      ref={svg}
      className={cx("ta-eq-curve", interactive && "ta-eq-curve--interactive", className)}
      viewBox={`0 0 ${W} ${H}`}
      role="img"
      aria-label="EQ curve"
      onPointerMove={move}
      onPointerUp={stop}
      onPointerCancel={stop}
    >
      {[range, range / 2, 0, -range / 2, -range].map((db) => (
        <g key={`db${db}`}>
          <line
            className={cx("ta-eq-curve__grid", db === 0 && "ta-eq-curve__grid--zero")}
            x1={0}
            x2={W}
            y1={y(db)}
            y2={y(db)}
          />
          {Math.abs(db) !== range && (
            <text className="ta-eq-curve__label" x={4} y={y(db) - 3}>
              {db > 0 ? `+${db}` : db}
            </text>
          )}
        </g>
      ))}
      {GRID_FREQS.map((f) => (
        <g key={`f${f}`}>
          <line className="ta-eq-curve__grid" x1={x(f)} x2={x(f)} y1={0} y2={H} />
          <text className="ta-eq-curve__label" x={x(f) + 3} y={H - 4}>
            {f >= 1000 ? `${f / 1000}k` : f}
          </text>
        </g>
      ))}
      <path
        className="ta-eq-curve__fill"
        d={`${line}L${x(points.at(-1)?.freq ?? F1)} ${y(0)}L0 ${y(0)}Z`}
      />
      <path className="ta-eq-curve__line" d={line} />
      {preset.bands.map((b, i) => (
        <circle
          key={`band${i}`}
          data-band={i}
          className="ta-eq-curve__dot"
          data-selected={i === selected || undefined}
          cx={x(b.freqHz)}
          cy={y(b.gainDb)}
          r={interactive ? 9 : 5}
          onPointerDown={
            interactive
              ? (e) => {
                  e.currentTarget.ownerSVGElement?.setPointerCapture?.(e.pointerId);
                  dragging.current = i;
                  onSelect?.(i);
                }
              : undefined
          }
        />
      ))}
    </svg>
  );
}
