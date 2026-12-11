import { useSyncExternalStore } from "react";
import {
  VISUALIZER_MODES,
  VISUALIZER_STYLES,
  styleInfo,
  type VisualizerMode,
  type VisualizerStyle,
} from "./types";

const key = "tonearm.visualizer";

export interface VisualizerSettings {
  mode: VisualizerMode;
  /** The last style used in each mode. */
  styles: Record<VisualizerMode, VisualizerStyle>;
}

const defaults: VisualizerSettings = {
  mode: "spectrum",
  styles: { spectrum: "spectrum-bars", meters: "meters-bars", scope: "scope-waveform" },
};

function stored(): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function parse(raw: string | null): VisualizerSettings {
  try {
    const saved = JSON.parse(raw ?? "{}") as Partial<VisualizerSettings> | null;
    const mode = VISUALIZER_MODES.find((m) => m.id === saved?.mode)?.id ?? defaults.mode;
    const styles = { ...defaults.styles };
    for (const m of VISUALIZER_MODES) {
      const style = VISUALIZER_STYLES.find(
        (s) => s.id === saved?.styles?.[m.id] && s.mode === m.id,
      );
      if (style) styles[m.id] = style.id;
    }
    return { mode, styles };
  } catch {
    return defaults;
  }
}

export const readVisualizerSettings = () => parse(stored());

// Parse again only when the stored text changes, so the snapshot is stable between renders.
let raw: string | null | undefined;
let cached = defaults;
const listeners = new Set<() => void>();
function snapshot() {
  const r = stored();
  if (r !== raw) {
    raw = r;
    cached = parse(r);
  }
  return cached;
}

/** Changes the mode, or picks a style (which also switches to its mode), and saves it. */
export function updateVisualizerSettings(change: {
  mode?: VisualizerMode;
  style?: VisualizerStyle;
}) {
  const base = readVisualizerSettings();
  const next: VisualizerSettings = { mode: change.mode ?? base.mode, styles: { ...base.styles } };
  if (change.style) {
    const info = styleInfo(change.style);
    next.styles[info.mode] = info.id;
    next.mode = info.mode;
  }
  try {
    localStorage.setItem(key, JSON.stringify(next));
  } catch {
    // Still works for this session without storage.
    raw = undefined;
    cached = next;
  }
  listeners.forEach((notify) => notify());
}

export function useVisualizerSettings(): VisualizerSettings {
  return useSyncExternalStore((notify) => {
    listeners.add(notify);
    return () => {
      listeners.delete(notify);
    };
  }, snapshot);
}
