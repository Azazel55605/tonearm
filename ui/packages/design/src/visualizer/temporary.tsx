/** The styles beside the regular ones: the record, the speakers and the aurora. */
import { useEffect, useRef, useState, type RefObject } from "react";
import { createAurora } from "./aurora";
import { drawSpeakers, newDrawState, readColors, unitRgb } from "./draw";
import { drawVinyl, spatialChannels, vinylPose, type SpatialFrame } from "./experiments";
import type { VisualizerFrame, VisualizerSource } from "./types";

/** Where the track is, as last reported by whatever plays it. */
export interface PlaybackClock {
  positionMs: number;
  durationMs: number;
  playing: boolean;
}

/** Matches the canvas to its box; false while it has no size. */
function fit(el: HTMLCanvasElement, ratio: number) {
  const w = Math.round(el.clientWidth * ratio);
  const h = Math.round(el.clientHeight * ratio);
  if (!w || !h) return false;
  if (el.width !== w || el.height !== h) {
    el.width = w;
    el.height = h;
  }
  return true;
}

function useResize(el: RefObject<HTMLElement | null>, onResize: () => void) {
  const latest = useRef(onResize);
  useEffect(() => {
    latest.current = onResize;
  });
  useEffect(() => {
    if (!el.current || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => latest.current());
    ro.observe(el.current);
    return () => ro.disconnect();
  }, [el]);
}

/** A bigger difference than this is a seek; a smaller one is a late report. */
const SEEK_MS = 1200;

/**
 * Reports arrive a few times a second and a little late. The platter runs on its own clock
 * between them and eases towards each one, so it never jerks.
 */
export function nextOffset(offset: number | null, positionMs: number, now: number) {
  const exact = positionMs - now;
  if (offset === null || Math.abs(exact - offset) > SEEK_MS) return exact;
  return offset + (exact - offset) * 0.15;
}

/** A decoded cover, or null until it's there and when it can't load. */
function useSleeve(src: string | null | undefined, skip: boolean) {
  const [loaded, setLoaded] = useState<{ src: string; image: HTMLImageElement } | null>(null);
  useEffect(() => {
    if (!src || skip) return;
    let live = true;
    const image = new Image();
    image.onload = () => live && setLoaded({ src, image });
    image.src = src;
    return () => {
      live = false;
    };
  }, [src, skip]);
  return loaded && loaded.src === src ? loaded.image : null;
}

export function VinylCanvas({
  clock,
  cover,
  running,
  reduced,
  lowPower,
}: {
  clock: PlaybackClock;
  cover: string | null | undefined;
  running: boolean;
  reduced: boolean;
  lowPower: boolean;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const sleeve = useSleeve(cover, !running);
  const offset = useRef<number | null>(null);
  const reported = useRef<number | null>(null);
  const paint = (now: number) => {
    const el = canvas.current;
    const g = el?.getContext("2d");
    const ratio = lowPower ? 1 : window.devicePixelRatio || 1;
    if (!el || !g || !running || !fit(el, ratio)) return;
    const css = getComputedStyle(el);
    g.setTransform(ratio, 0, 0, ratio, 0, 0);
    drawVinyl(
      g,
      el.clientWidth,
      el.clientHeight,
      sleeve,
      {
        ...clock,
        positionMs: clock.playing ? now + (offset.current ?? 0) : clock.positionMs,
        reducedMotion: reduced,
        lowPower,
      },
      { ...readColors(el), base: css.getPropertyValue("--ta-visualizer-record").trim() },
    );
  };
  const latest = useRef(paint);
  useEffect(() => {
    const now = performance.now();
    if (!clock.playing) offset.current = null;
    // Drawing again without a new report mustn't hold the platter back.
    else if (offset.current === null || reported.current !== clock.positionMs)
      offset.current = nextOffset(offset.current, clock.positionMs, now);
    reported.current = clock.positionMs;
    latest.current = paint;
    // Seeks, pauses, a new cover and a still platter draw here, once per change.
    paint(now);
  });
  useResize(canvas, () => latest.current(performance.now()));
  const spinning = running && vinylPose({ ...clock, reducedMotion: reduced, lowPower }).animate;
  useEffect(() => {
    if (!spinning) return;
    let raf = requestAnimationFrame(function frame(now) {
      latest.current(now);
      raf = requestAnimationFrame(frame);
    });
    return () => cancelAnimationFrame(raf);
  }, [spinning]);
  return (
    <canvas
      ref={canvas}
      className="ta-visualizer__canvas"
      data-testid="vinyl-canvas"
      role="img"
      aria-label="A record with this cover. Its arm follows the track."
    />
  );
}

export function SpeakersCanvas({
  latest,
  running,
  reduced,
  lowPower,
}: {
  latest: RefObject<SpatialFrame | null>;
  running: boolean;
  reduced: boolean;
  lowPower: boolean;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const el = canvas.current;
    const g = el?.getContext("2d");
    if (!el || !g || !running) return;
    const state = newDrawState(lowPower);
    let last = 0;
    let raf = requestAnimationFrame(function frame(now) {
      raf = requestAnimationFrame(frame);
      const ratio = lowPower ? 1 : window.devicePixelRatio || 1;
      if ((reduced && now - last < 250) || !latest.current || !fit(el, ratio)) return;
      last = now;
      g.setTransform(ratio, 0, 0, ratio, 0, 0);
      g.clearRect(0, 0, el.clientWidth, el.clientHeight);
      drawSpeakers(
        g,
        el.clientWidth,
        el.clientHeight,
        spatialChannels(latest.current),
        readColors(el),
        state,
      );
    });
    return () => cancelAnimationFrame(raf);
  }, [latest, running, reduced, lowPower]);
  return <canvas ref={canvas} className="ta-visualizer__canvas" aria-hidden="true" />;
}

export function AuroraCanvas({
  source,
  clock,
  running,
  reduced,
  onUnavailable,
}: {
  source: VisualizerSource;
  clock: PlaybackClock | undefined;
  running: boolean;
  reduced: boolean;
  /** No WebGL 2 here, or its context was lost. */
  onUnavailable: () => void;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const time = useRef({ clock, at: 0 });
  const failed = useRef(onUnavailable);
  useEffect(() => {
    time.current = { clock, at: performance.now() };
    failed.current = onUnavailable;
  });
  useEffect(() => {
    const el = canvas.current;
    if (!el || !running) return;
    const effect = createAurora(el);
    // A second small canvas turns CSS colours into numbers.
    const colours = document.createElement("canvas").getContext("2d");
    if (!effect || !colours) {
      failed.current();
      return;
    }
    let frame: VisualizerFrame | undefined;
    const close = reduced
      ? undefined
      : source.subscribe(["glow", "spectrogram"], 30, (next) => (frame = next));
    let raf = 0;
    // Its own slow clock, so pausing holds the picture and a seek doesn't jump it.
    let seconds = (time.current.clock?.positionMs ?? 0) / 1000;
    let last = performance.now();
    const paint = (now: number) => {
      if (time.current.clock?.playing !== false) seconds += Math.min(0.1, (now - last) / 1000);
      last = now;
      fit(el, Math.min(1, window.devicePixelRatio || 1));
      const css = getComputedStyle(el);
      const drawn = effect.draw(seconds, frame, {
        base: unitRgb(colours, css.getPropertyValue("--ta-color-base-plinth-deep").trim()),
        tint: unitRgb(colours, readColors(el).art),
        reducedMotion: reduced,
        intensity: 1,
        speed: 1,
      });
      if (!drawn) failed.current();
      return drawn;
    };
    const ro =
      reduced && typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => paint(performance.now()))
        : null;
    if (reduced) {
      paint(last);
      ro?.observe(el);
    } else
      raf = requestAnimationFrame(function tick(now) {
        if (paint(now)) raf = requestAnimationFrame(tick);
      });
    return () => {
      cancelAnimationFrame(raf);
      ro?.disconnect();
      close?.();
      effect.dispose();
    };
  }, [source, running, reduced]);
  return (
    <canvas
      ref={canvas}
      className="ta-visualizer__canvas"
      data-testid="aurora-canvas"
      aria-hidden="true"
    />
  );
}
