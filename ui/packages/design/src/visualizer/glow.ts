import { useEffect, type RefObject } from "react";
import { useMaterials } from "../materials";
import { useReducedMotion } from "../motion";
import type { VisualizerSource } from "./types";

export interface GlowShape {
  opacity: number;
  scale: number;
  /** Playback rate of the Now Playing colour fields. */
  drift: number;
}

/** Smoothing state carried between frames. */
export interface GlowMemory {
  env: number;
  bass: number;
  soft: number;
}

/** The glow with no music: the same as with the setting off. */
export const restingGlow: GlowShape = { opacity: 0.55, scale: 1, drift: 1 };

/**
 * Turns raw loudness and bass into the cover glow. The numbers match the mockups
 * chosen in the design (docs/superpowers/specs/2026-12-11-visualizer-design.md).
 */
export function shapeGlow(
  level: "subtle" | "lively",
  mem: GlowMemory,
  input: { loudness: number; bass: number },
  dt: number,
): GlowShape {
  // Loudness envelope over about 0.3 s.
  mem.env += (input.loudness - mem.env) * Math.min(1, dt / 0.3);
  if (level === "lively") {
    // Kicks jump up, then decay by 12% per 60 Hz frame.
    mem.bass = Math.max(input.bass, mem.bass * Math.pow(0.88, dt * 60));
    return {
      opacity: Math.min(1, 0.55 + 0.28 * mem.env + 0.28 * mem.bass),
      scale: 1 + 0.16 * mem.bass + 0.04 * mem.env,
      drift: 1 + 1.5 * mem.env,
    };
  }
  // Subtle: the same beat at about half the size, a soft rise and a long, gentle fall.
  const target = input.bass * 0.8 + mem.env * 0.2;
  mem.soft += (target - mem.soft) * Math.min(1, dt / (target > mem.soft ? 0.09 : 0.45));
  return {
    opacity: Math.min(1, 0.55 + 0.14 * mem.env + 0.16 * mem.soft),
    scale: 1 + 0.08 * mem.soft + 0.03 * mem.env,
    drift: 1,
  };
}

function setDrift(root: HTMLElement, rate: number) {
  root
    .querySelectorAll(".ta-immersive__field")
    .forEach((field) => field.getAnimations?.().forEach((a) => a.updatePlaybackRate(rate)));
}

/** The glow layers: the cover's own glow, the phone's backdrop glow, the mini player's or the
 * player bar's. */
const GLOW_SELECTOR =
  ".ta-artwork__glow, .ta-np-mobile__glow, .ta-flyout__glow, .ta-player-bar__glow img";

/**
 * Moves the cover glow inside `target` with the music, following the "Glow behind the cover"
 * setting, and for Lively speeds up the Now Playing colour fields. Still with reduced motion,
 * while hidden, or without a source.
 *
 * Only `transform` and `opacity` of the glow elements change, and they get their own
 * compositing layer while moving, so the blur is drawn once and each frame is a cheap
 * composite. Nothing is set on `target` itself: an inherited value there would restyle the
 * whole view every frame.
 */
export function useReactiveGlow(
  target: RefObject<HTMLElement | null>,
  source: VisualizerSource | null | undefined,
  fps = 60,
) {
  const { glow } = useMaterials();
  const reduced = useReducedMotion();
  useEffect(() => {
    const el = target.current;
    if (!el || !source || glow === "off" || reduced) return;
    const mem: GlowMemory = { env: 0, bass: 0, soft: 0 };
    let input = { loudness: 0, bass: 0 };
    let last = performance.now();
    let drift = 1;
    let raf = 0;
    let off: (() => void) | null = null;
    let layers: HTMLElement[] = [];
    const touched = new Set<HTMLElement>();
    const findLayers = () => {
      if (layers.length && layers.every((l) => l.isConnected)) return layers;
      layers = [...el.querySelectorAll<HTMLElement>(GLOW_SELECTOR)];
      for (const l of layers) {
        l.style.willChange = "transform, opacity";
        touched.add(l);
      }
      return layers;
    };
    const listen = () => {
      if (document.visibilityState === "hidden") {
        off?.();
        off = null;
        input = { loudness: 0, bass: 0 };
      } else
        off ??= source.subscribe(["glow"], fps, (f) => {
          if (f.glow) input = f.glow;
        });
    };
    listen();
    document.addEventListener("visibilitychange", listen);
    const tick = (now: number) => {
      raf = requestAnimationFrame(tick);
      const s = shapeGlow(glow, mem, input, Math.min(0.1, (now - last) / 1000));
      last = now;
      const transform = `scale(${s.scale.toFixed(3)})`;
      const opacity = s.opacity.toFixed(3);
      for (const l of findLayers()) {
        l.style.transform = transform;
        l.style.opacity = opacity;
      }
      if (Math.abs(s.drift - drift) > 0.05) {
        drift = s.drift;
        setDrift(el, drift);
      }
    };
    raf = requestAnimationFrame(tick);
    return () => {
      off?.();
      document.removeEventListener("visibilitychange", listen);
      cancelAnimationFrame(raf);
      for (const l of touched) {
        l.style.removeProperty("transform");
        l.style.removeProperty("opacity");
        l.style.removeProperty("will-change");
        if (!l.getAttribute("style")) l.removeAttribute("style");
      }
      setDrift(el, 1);
    };
  }, [target, source, glow, reduced, fps]);
}
