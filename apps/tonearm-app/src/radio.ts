/** Fresh mixes from indexed music. The player owns refills, including in the background. */
import { invoke } from "@tauri-apps/api/core";
import { deviceSend, server, type Track } from "./bridge";
import { connect } from "./connectBridge";
import type { PlaylistScope, Send } from "./playlists";

export type RadioSeed =
  | { kind: "track" | "album" | "artist"; id: number }
  | { kind: "folder"; rootId: number; path: string }
  | { kind: "playlist"; id: string };

export interface Station {
  library: PlaylistScope;
  seed: RadioSeed;
  /** Integer from 0 (familiar) to 100 (discovery). Balanced is 50. */
  discovery: number;
}

export interface SavedStation {
  id: string;
  name: string;
  station: Station;
  available: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface RadioStatus {
  discovery: number;
  continuing: boolean;
  pending: boolean;
  exhausted: boolean;
  error: string | null;
}

export function makeRadioApi(send: Send) {
  const path = "radio/stations";
  const at = (id: string) => path + "/" + encodeURIComponent(id);
  return {
    list: () => send<SavedStation[]>("GET", path),
    get: (id: string) => send<SavedStation>("GET", at(id)),
    create: (name: string, station: Station) => send<SavedStation>("POST", path, { name, station }),
    update: (id: string, name: string, station: Station) =>
      send<SavedStation>("PUT", at(id), { name, station }),
    remove: (id: string) => send<null>("DELETE", at(id)),
    /** A separate draw for preview or saving a fixed playlist. Never use as a refill loop. */
    preview: (station: Station, exclude: number[] = [], recent: number[] = []) =>
      send<{ tracks: Track[] }>("POST", "radio/next", { station, exclude, recent }),
  };
}

/** For native-only playback (including TV). In the main app use the routed Player instead. */
export const radio = {
  get: () => invoke<RadioStatus | null>("radio_get"),
  start: (station: Station) => invoke<undefined>("radio_start", { station }),
  continue: (discovery: number) => invoke<undefined>("radio_continue", { discovery }),
  stop: () => invoke<undefined>("radio_stop"),
};

/** A station before its balance is chosen. */
export type StationSource = Omit<Station, "discovery">;

/** Saved stations of a library; null for the server while it can't be reached. */
export function stationsOf(library: PlaylistScope, connected: boolean) {
  if (library === "device") return makeRadioApi(deviceSend as Send);
  return connected ? makeRadioApi(server.send as Send) : null;
}

/** What a station draws from, for its row and editor. */
export function seedText(seed: RadioSeed): string {
  switch (seed.kind) {
    case "track":
      return "From a track";
    case "album":
      return "From an album";
    case "artist":
      return "From an artist";
    case "playlist":
      return "From a playlist";
    case "folder":
      return seed.path ? `From the folder ${seed.path}` : "From a whole music folder";
  }
}

/** The balance new radio starts with: the saved end-of-queue choice, or balanced. */
export function defaultDiscovery(): Promise<number> {
  return connect.settings().then(
    (p) => p.discovery ?? 50,
    () => 50,
  );
}
