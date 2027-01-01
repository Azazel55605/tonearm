import type { VisualizerFrame, VisualizerKind, VisualizerOpen, VisualizerSource } from "./types";

const ORDER: readonly VisualizerKind[] = [
  "glow",
  "meters",
  "scope",
  "spatial",
  "spectrogram",
  "spectrum",
  "stereo",
];

interface Subscriber {
  kinds: VisualizerKind[];
  fps: number;
  onFrame: (frame: VisualizerFrame) => void;
}

/**
 * Merges every on-screen consumer (the visualizer and the cover glow) into one engine
 * subscription: the union of their kinds at the highest frame rate any of them asks for.
 * Reopens only when that set changes.
 */
export function createVisualizerHub(open: VisualizerOpen): VisualizerSource {
  const subs = new Set<Subscriber>();
  let close: (() => void) | null = null;
  let key = "";
  const dispatch = (frame: VisualizerFrame) => subs.forEach((s) => s.onFrame(frame));
  function update() {
    const all = [...subs];
    const kinds = ORDER.filter((k) => all.some((s) => s.kinds.includes(k)));
    const fps = Math.max(0, ...all.map((s) => s.fps));
    const next = all.length ? `${kinds.join()}@${fps}` : "";
    if (next === key) return;
    key = next;
    close?.();
    close = next ? open(kinds, fps, dispatch) : null;
  }
  return {
    subscribe(kinds, fps, onFrame) {
      const sub = { kinds, fps, onFrame };
      subs.add(sub);
      update();
      return () => {
        subs.delete(sub);
        update();
      };
    },
  };
}
