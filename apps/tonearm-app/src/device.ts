/**
 * Music on this device: the folders the user picked and their scans.
 *
 * Native contract (Tauri commands and events):
 * - `local_state` → `DeviceState`
 * - `local_action({ action })` with `DeviceAction`; `addFolder` opens the
 *   system folder picker (Storage Access Framework on Android) and resolves
 *   once a folder was added or the picker was closed.
 * - `local_get({ path })` answers the server's library API paths
 *   (`albums?…`, `albums/{id}`, `library/folders?…`, `search?q=…`, …) from
 *   the device index. Every ID it returns is negative.
 * - event `local-library-changed` whenever folders or scan progress change.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createContext, useContext, useSyncExternalStore } from "react";
import { errorText } from "./bridge";

export interface DeviceFolder {
  id: number;
  name: string;
  /** Where it is, as the user would recognise it. */
  location: string;
  trackCount: number;
  /** Last finished scan, ms since the epoch; null before the first. */
  scannedAt: number | null;
  scanning: boolean;
  issueCount?: number;
  issues?: { path: string; message: string }[];
}

export interface DeviceState {
  /** Changes when library data is published, independently of scan status. */
  catalogRevision?: number;
  discovery?: { enabled: boolean; running: boolean; pending: number };
  loudness?: { enabled: boolean; running: boolean; pending: number };
  error?: string | null;
  folders: DeviceFolder[];
  /** Tracks found so far by the running scan. */
  scan: { found: number } | null;
}

export type DeviceAction =
  | { kind: "discovery"; enabled: boolean }
  | { kind: "addFolder" }
  | { kind: "removeFolder"; id: number }
  | { kind: "rescan"; id: number };

export interface DeviceSnapshot extends DeviceState {
  loaded: boolean;
  /** This build can't index device folders yet. */
  unavailable: boolean;
  error: string | null;
}

const initial: DeviceSnapshot = {
  folders: [],
  scan: null,
  loaded: false,
  unavailable: false,
  error: null,
};

export class DeviceStore {
  private s: DeviceSnapshot = initial;
  private listeners = new Set<() => void>();

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  getSnapshot = () => this.s;

  private publish(patch: Partial<DeviceSnapshot>) {
    this.s = { ...this.s, ...patch };
    for (const listener of this.listeners) listener();
  }

  private revision = 0;

  async refresh() {
    const revision = ++this.revision;
    try {
      const state = await invoke<DeviceState>("local_state");
      if (revision !== this.revision) return;
      this.publish({ ...state, loaded: true, unavailable: false, error: state.error ?? null });
    } catch (e) {
      if (revision !== this.revision) return;
      const text = errorText(e);
      // An unknown command means the native side doesn't have it yet.
      const unavailable = /not found|unknown command|unmocked/i.test(text);
      this.publish({ loaded: true, unavailable, error: unavailable ? null : text });
    }
  }

  start() {
    let live = true;
    const off = listen("local-library-changed", () => {
      if (live) void this.refresh();
    });
    void this.refresh();
    return () => {
      live = false;
      void off.then((f) => f()).catch(() => {});
    };
  }

  async act(action: DeviceAction) {
    try {
      await invoke("local_action", { action });
      await this.refresh();
    } catch (e) {
      this.publish({ error: errorText(e) });
    }
  }
}

const DeviceContext = createContext<DeviceStore | null>(null);
export const DeviceStoreProvider = DeviceContext.Provider;
export const useDeviceStore = () => useContext(DeviceContext);

const none = () => () => {};
const empty = () => initial;

export function useDevice(): DeviceSnapshot {
  const store = useDeviceStore();
  return useSyncExternalStore(store ? store.subscribe : none, store ? store.getSnapshot : empty);
}

export const deviceTrackCount = (s: DeviceState) =>
  s.folders.reduce((sum, f) => sum + f.trackCount, 0);
