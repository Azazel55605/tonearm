import { useEffect, useMemo, useRef, type ReactNode } from "react";
import "./ambientScreen.css";
import { layerUrl, type CoverLayer, type Motion } from "./ambientArt";

const pct = (v: number, of: number) => `${((v / of) * 100).toFixed(4)}%`;

function keyframes(motion: Motion, box: CoverLayer["box"]): Keyframe[] {
  const [, , w, h] = box;
  return motion.values.map((v, n) => {
    const offset =
      motion.keyTimes?.[n] ?? (motion.values.length > 1 ? n / (motion.values.length - 1) : 0);
    switch (motion.property) {
      case "x":
        return { offset, transform: `translateX(${(v / w) * 100}%)` };
      case "y":
        return { offset, transform: `translateY(${(v / h) * 100}%)` };
      case "rotate":
        return { offset, transform: `rotate(${v}deg)` };
      case "scale":
        return { offset, transform: `scale(${v})` };
      case "opacity":
        return { offset, opacity: v };
    }
  });
}

/**
 * An ambient cover whose patterns move. Each layer is drawn once; the compositor only
 * moves, turns, scales and fades it, so the cover's pixels are never redrawn. A layer's
 * mask stays in place while the layer moves beneath it.
 */
export function MovingCover({
  layers,
  width = 400,
  playing = true,
}: {
  layers: CoverLayer[];
  /** In cover units; the picture is 400 tall. */
  width?: number;
  /** It rests while the sound does. */
  playing?: boolean;
}) {
  const root = useRef<HTMLDivElement>(null);
  const moving = useRef<Animation[]>([]);
  const urls = useMemo(
    () =>
      layers.map((l) => ({
        image: layerUrl(l.box, l.svg, l.defs),
        mask: l.mask ? `url("${layerUrl(l.box, l.mask)}")` : undefined,
      })),
    [layers],
  );
  useEffect(() => {
    const animations: Animation[] = [];
    root.current?.querySelectorAll<HTMLElement>("[data-motion]").forEach((el) => {
      const [layer, motion] = (el.dataset.motion ?? "").split(":").map(Number);
      const l = layers[layer ?? -1];
      const m = l?.motions[motion ?? -1];
      if (!l || !m || typeof el.animate !== "function") return;
      animations.push(
        el.animate(keyframes(m, l.box), {
          duration: m.seconds * 1000,
          iterations: Infinity,
          easing: "linear",
        }),
      );
    });
    moving.current = animations;
    return () => animations.forEach((a) => a.cancel());
  }, [layers]);
  useEffect(() => {
    moving.current.forEach((a) => (playing ? a.play() : a.pause()));
  }, [layers, playing]);
  return (
    <div ref={root} className="app-moving-cover" aria-hidden="true">
      {layers.map((l, i) => {
        const [x, y, w, h] = l.box;
        const nested = l.motions.reduceRight<ReactNode>(
          (child, m, n) => (
            <div
              data-motion={`${i}:${n}`}
              style={
                m.origin
                  ? {
                      transformOrigin: `${((m.origin[0] - x) / w) * 100}% ${((m.origin[1] - y) / h) * 100}%`,
                    }
                  : undefined
              }
            >
              {child}
            </div>
          ),
          <img src={urls[i]?.image} alt="" decoding="async" />,
        );
        const mask = urls[i]?.mask;
        return (
          <div
            key={i}
            className="app-moving-cover__layer"
            style={{
              left: pct(x, width),
              top: pct(y, 400),
              width: pct(w, width),
              height: pct(h, 400),
              ...(mask ? { maskImage: mask, maskSize: "100% 100%" } : {}),
            }}
          >
            {nested}
          </div>
        );
      })}
    </div>
  );
}
