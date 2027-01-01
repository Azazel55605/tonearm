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

/**
 * Styles beside the regular ones. They last until another style is picked or the app
 * closes, and never replace the saved style, which comes back when one can't be shown.
 */
export type TemporaryStyle = "vinyl" | "spatial" | "aurora";
let temporary: TemporaryStyle | null = null;

/** Null goes back to the saved style. */
export function setTemporaryStyle(style: TemporaryStyle | null) {
  if (temporary === style) return;
  temporary = style;
  listeners.forEach((notify) => notify());
}

/** Gives up one style; any other choice stays. */
export function clearTemporaryStyle(style: TemporaryStyle) {
  if (temporary === style) setTemporaryStyle(null);
}

/** Aurora is an experiment for computers: off, and not listed, until someone turns it on. */
const auroraKey = "tonearm.visualizer.aurora";
export function setAuroraEnabled(on: boolean) {
  try {
    localStorage.setItem(auroraKey, on ? "1" : "0");
  } catch {
    // Without storage it stays off.
  }
  if (!on && temporary === "aurora") temporary = null;
  listeners.forEach((notify) => notify());
}

function subscribe(notify: () => void) {
  listeners.add(notify);
  // The detached visualizer is another window with the same storage.
  window.addEventListener("storage", notify);
  return () => {
    listeners.delete(notify);
    window.removeEventListener("storage", notify);
  };
}
export const useTemporaryStyle = () => useSyncExternalStore(subscribe, () => temporary);
export const useAuroraEnabled = () =>
  useSyncExternalStore(subscribe, () => {
    try {
      return localStorage.getItem(auroraKey) === "1";
    } catch {
      return false;
    }
  });

/** Changes the mode, or picks a style (which also switches to its mode), and saves it. */
export function updateVisualizerSettings(change: {
  mode?: VisualizerMode;
  style?: VisualizerStyle;
}) {
  temporary = null;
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
  return useSyncExternalStore(subscribe, snapshot);
}
