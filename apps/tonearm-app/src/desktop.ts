/** Desktop-only preferences that the Rust side needs: closing to the tray and the mini player's corner. */
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { inTauri } from "./bridge";

export type Corner = "top-right" | "top-left" | "bottom-right" | "bottom-left";

export interface DesktopPrefs {
  /** Closing the window hides it; playback carries on and the tray stays. */
  keepRunning: boolean;
  /** Where the mini player sits on Wayland compositors with layer shell. */
  miniCorner: Corner;
}

const KEY = "tonearm.desktop";
const corners: readonly Corner[] = ["top-right", "top-left", "bottom-right", "bottom-left"];
export const defaultDesktopPrefs: DesktopPrefs = { keepRunning: true, miniCorner: "top-right" };

function read(): DesktopPrefs {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<DesktopPrefs> | null;
    return {
      keepRunning:
        typeof saved?.keepRunning === "boolean"
          ? saved.keepRunning
          : defaultDesktopPrefs.keepRunning,
      miniCorner: corners.includes(saved?.miniCorner as Corner)
        ? (saved?.miniCorner as Corner)
        : defaultDesktopPrefs.miniCorner,
    };
  } catch {
    return defaultDesktopPrefs;
  }
}

let current: DesktopPrefs | null = null;
const listeners = new Set<() => void>();
const get = () => (current ??= read());

/** Tells the Rust side; it keeps the values in memory. */
function send(prefs: DesktopPrefs) {
  if (inTauri()) void invoke("desktop_prefs", { prefs }).catch(() => {});
}

/** Sends the saved preferences once at startup. */
export function startDesktopPrefs() {
  send(get());
}

export function updateDesktopPrefs(change: Partial<DesktopPrefs>) {
  current = { ...get(), ...change };
  try {
    localStorage.setItem(KEY, JSON.stringify(current));
  } catch {
    // Applies for this session only.
  }
  send(current);
  listeners.forEach((l) => l());
}

export function useDesktopPrefs(): DesktopPrefs {
  return useSyncExternalStore((l) => {
    listeners.add(l);
    return () => listeners.delete(l);
  }, get);
}

/** For tests: forget the cached values. */
export function resetDesktopPrefs() {
  current = null;
}
