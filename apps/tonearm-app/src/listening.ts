/** Favourites, history, stats and mixes: one API for both libraries, and the favourites store. */
import { createContext, useContext, useMemo, useSyncExternalStore } from "react";
import type { FavouriteState, ListeningBar, SmartRules } from "@tonearm/design";
import {
  deviceSend,
  errorText,
  onDevice,
  server,
  type Album,
  type Artist,
  type Track,
} from "./bridge";
import { makeRadioApi } from "./radio";
import { makeDiscoveryApi } from "./discovery";
import type { PlaylistScope, Send } from "./playlists";

export type FavouriteKind = "track" | "album" | "artist";
export interface FavouriteIds {
  tracks: number[];
  albums: number[];
  artists: number[];
}
export interface Favourite<T> {
  addedAt: number;
  item: T;
}
export interface Play {
  id: string;
  trackId: number | null;
  startedAt: number;
  playedMs: number;
  title: string;
  artist: string;
  album: string;
  track: Track | null;
}
export interface PlaysPage {
  plays: Play[];
  next: number | null;
}
export type Period = "week" | "month" | "year" | "all";
export interface Stats {
  period: Period;
  listenedMs: number;
  plays: number;
  artists: { plays: number; artist: Artist }[];
  albums: { plays: number; album: Album }[];
  tracks: { plays: number; track: Track }[];
  /** `[start of the hour, milliseconds listened]`, for the last year at most. Older servers leave
   * it out. */
  hours?: [number, number][] | undefined;
}

const DAY_MS = 86_400_000;

/** Listening sorted into days (or months, for a year and longer) and hours of the week, in the
 * listener's own time zone. */
export function listeningRhythm(
  hours: [number, number][],
  period: Period,
  now = Date.now(),
): { bars: ListeningBar[]; week: number[][] } {
  const byMonth = period === "year" || period === "all";
  const keyOf = (d: Date) =>
    byMonth ? `${d.getFullYear()}-${d.getMonth()}` : `${d.toDateString()}`;
  const sums = new Map<string, number>();
  const week = Array.from({ length: 7 }, () => Array<number>(24).fill(0));
  for (const [at, ms] of hours) {
    const d = new Date(at);
    sums.set(keyOf(d), (sums.get(keyOf(d)) ?? 0) + ms);
    const day = week[(d.getDay() + 6) % 7];
    if (day) day[d.getHours()] = (day[d.getHours()] ?? 0) + ms;
  }
  const today = new Date(now);
  const count = byMonth ? 12 : period === "month" ? 30 : 7;
  const bars = Array.from({ length: count }, (_, i): ListeningBar => {
    const back = count - 1 - i;
    // Noon, so that a day is never skipped or doubled when the clocks change.
    const d = byMonth
      ? new Date(today.getFullYear(), today.getMonth() - back, 1)
      : new Date(new Date(now).setHours(12, 0, 0, 0) - back * DAY_MS);
    const say = (options: Intl.DateTimeFormatOptions) => d.toLocaleDateString("en-GB", options);
    return {
      key: keyOf(d),
      ms: sums.get(keyOf(d)) ?? 0,
      name: byMonth
        ? say({ month: "long", year: "numeric" })
        : say({ weekday: "long", day: "numeric", month: "long" }),
      label: byMonth
        ? say({ month: "short" })
        : period === "week"
          ? say({ weekday: "short" })
          : back % 7 === 0
            ? say({ day: "numeric", month: "short" })
            : undefined,
    };
  });
  return { bars, week };
}
export interface MixSummary {
  id: string;
  kind: "mix" | "smart";
  name: string;
  description: string;
  trackCount: number;
  durationMs: number;
  artworkIds: number[];
}
export interface Mix {
  mix: MixSummary;
  tracks: Track[];
}
export interface SmartPlaylist {
  id: string;
  name: string;
  rules: SmartRules;
  createdAt: number;
  updatedAt: number;
}

const plural: Record<FavouriteKind, keyof FavouriteIds> = {
  track: "tracks",
  album: "albums",
  artist: "artists",
};

export function makeListeningApi(send: Send) {
  const smartAt = (id: string) => `smart-playlists/${encodeURIComponent(id)}`;
  return {
    radio: makeRadioApi(send),
    discovery: makeDiscoveryApi(send),
    ids: () => send<FavouriteIds>("GET", "favourites/ids"),
    favourites: <T>(kind: FavouriteKind) =>
      send<{ items: Favourite<T>[] }>("GET", `favourites?kind=${kind}`),
    setFavourite: (kind: FavouriteKind, id: number, on: boolean) =>
      send<null>(on ? "PUT" : "DELETE", `favourites/${kind}/${id}`, undefined),
    plays: (before?: number, limit = 100) =>
      send<PlaysPage>(
        "GET",
        `plays?limit=${limit}${before === undefined ? "" : `&before=${before}`}`,
      ),
    removePlay: (id: string) => send<null>("DELETE", `plays/${encodeURIComponent(id)}`),
    clearPlays: () => send<null>("DELETE", "plays"),
    stats: (period: Period) => send<Stats>("GET", `stats?period=${period}`),
    mixes: () => send<MixSummary[]>("GET", "mixes"),
    mix: (id: string) => send<Mix>("GET", `mixes/${encodeURIComponent(id)}`),
    smart: (id: string) => send<SmartPlaylist>("GET", smartAt(id)),
    createSmart: (name: string, rules: SmartRules) =>
      send<SmartPlaylist>("POST", "smart-playlists", { name, rules }),
    updateSmart: (id: string, name: string, rules: SmartRules) =>
      send<SmartPlaylist>("PUT", smartAt(id), { name, rules }),
    deleteSmart: (id: string) => send<null>("DELETE", smartAt(id)),
    preview: (rules: SmartRules) =>
      send<{ trackCount: number; durationMs: number }>("POST", "smart-playlists/preview", {
        rules,
      }),
  };
}
export type ListeningApi = ReturnType<typeof makeListeningApi>;

const none: FavouriteIds = { tracks: [], albums: [], artists: [] };
const scopeOf = (id: number): PlaylistScope => (onDevice(id) ? "device" : "server");

/**
 * Favourite ids of both libraries. Changes show at once and revert if the request fails.
 * Server ids are also kept on this device, so hearts show offline (and can't be changed).
 */
export class FavouriteStore {
  private sets: Record<PlaylistScope, Record<keyof FavouriteIds, Set<number>>>;
  private listeners = new Set<() => void>();
  private version = 0;

  constructor(
    private apis: { server: ListeningApi | null; device: ListeningApi },
    private storage: Pick<Storage, "getItem" | "setItem"> | null = null,
    private storageKey = "tonearm.favourites",
    private problem: (message: string) => void = () => {},
  ) {
    this.sets = { server: this.toSets(this.saved()), device: this.toSets(none) };
  }

  subscribe = (l: () => void) => {
    this.listeners.add(l);
    return () => this.listeners.delete(l);
  };
  /** Changes whenever any favourite changes, for `useSyncExternalStore`. */
  getVersion = () => this.version;

  private emit() {
    this.version += 1;
    for (const l of this.listeners) l();
  }
  private toSets(ids: FavouriteIds) {
    return {
      tracks: new Set(ids.tracks),
      albums: new Set(ids.albums),
      artists: new Set(ids.artists),
    };
  }
  private saved(): FavouriteIds {
    try {
      const raw = this.storage?.getItem(this.storageKey);
      if (raw) return { ...none, ...(JSON.parse(raw) as Partial<FavouriteIds>) };
    } catch {
      // A broken copy is treated as none.
    }
    return none;
  }
  private save() {
    const s = this.sets.server;
    try {
      this.storage?.setItem(
        this.storageKey,
        JSON.stringify({ tracks: [...s.tracks], albums: [...s.albums], artists: [...s.artists] }),
      );
    } catch {
      // Full storage: hearts still work online.
    }
  }

  ids = (scope: PlaylistScope) => this.sets[scope];
  isOn = (kind: FavouriteKind, id: number) => this.sets[scopeOf(id)][plural[kind]].has(id);
  private offline = false;
  setOffline(value: boolean) {
    if (this.offline === value) return;
    this.offline = value;
    this.emit();
  }
  canChange = (id: number) =>
    scopeOf(id) === "device" || (!this.offline && this.apis.server !== null);
  count = (scope: PlaylistScope, kind: FavouriteKind) => this.sets[scope][plural[kind]].size;

  async refresh(scope: PlaylistScope) {
    const api = scope === "server" ? this.apis.server : this.apis.device;
    if (!api) return;
    const ids = await api.ids();
    this.sets = { ...this.sets, [scope]: this.toSets(ids) };
    if (scope === "server") this.save();
    this.emit();
  }

  private set(kind: FavouriteKind, id: number, on: boolean) {
    const scope = scopeOf(id);
    const next = new Set(this.sets[scope][plural[kind]]);
    if (on) next.add(id);
    else next.delete(id);
    this.sets = { ...this.sets, [scope]: { ...this.sets[scope], [plural[kind]]: next } };
    if (scope === "server") this.save();
    this.emit();
  }

  async toggle(kind: FavouriteKind, id: number) {
    if (!this.canChange(id)) return;
    const api = scopeOf(id) === "server" ? this.apis.server : this.apis.device;
    if (!api) return;
    const on = !this.isOn(kind, id);
    this.set(kind, id, on);
    try {
      await api.setFavourite(kind, id, on);
    } catch (e) {
      this.set(kind, id, !on);
      this.problem(`Couldn't ${on ? "add to" : "remove from"} favourites: ${errorText(e)}`);
    }
  }
}

/** What native code needs for the lock-screen heart. */
export interface FavouriteReport {
  server: number[];
  device: number[];
  serverWritable: boolean;
}

/** Sends the favourite tracks now and whenever they change; returns a function that stops. */
export function reportFavourites(
  store: FavouriteStore,
  send: (report: FavouriteReport) => void,
): () => void {
  const report = () =>
    send({
      server: [...store.ids("server").tracks],
      device: [...store.ids("device").tracks],
      serverWritable: store.canChange(1),
    });
  report();
  const unsubscribe = store.subscribe(report);
  return () => {
    unsubscribe();
  };
}

const FavouriteContext = createContext<FavouriteStore | null>(null);
export const FavouriteProvider = FavouriteContext.Provider;
export const useFavouriteStore = () => useContext(FavouriteContext);
const noop = () => () => {};

/** The heart of one item, for code that renders many rows (call `useFavourites()` once above). */
export function favouriteOf(
  store: FavouriteStore | null,
  kind: FavouriteKind,
  id: number,
): FavouriteState | undefined {
  if (!store) return undefined;
  const can = store.canChange(id);
  return {
    on: store.isOn(kind, id),
    onToggle: () => void store.toggle(kind, id),
    disabled: !can,
    hint: can ? undefined : "Needs the server",
  };
}

/** The store, re-rendering when any favourite changes. */
export function useFavourites(): FavouriteStore | null {
  const store = useFavouriteStore();
  useSyncExternalStore(store?.subscribe ?? noop, () => store?.getVersion() ?? 0);
  return store;
}

/** The heart for one item, or undefined outside a provider. */
export function useFavourite(
  kind: FavouriteKind,
  id: number | undefined,
): FavouriteState | undefined {
  const store = useFavourites();
  return id === undefined ? undefined : favouriteOf(store, kind, id);
}

/** The listening API of a library; the server one is null without a connection. */
export function useListeningApi(scope: PlaylistScope, connected: boolean): ListeningApi | null {
  return useMemo(
    () =>
      scope === "device"
        ? makeListeningApi(deviceSend as Send)
        : connected
          ? makeListeningApi(server.send as Send)
          : null,
    [scope, connected],
  );
}

const DAY = 86_400_000;
const startOfDay = (ms: number) => {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
};

/** "Today", "Yesterday", or the day in the device's own style, with the year if it's another one. */
export function dayLabel(ms: number, now = Date.now()): string {
  const days = Math.round((startOfDay(now) - startOfDay(ms)) / DAY);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  const d = new Date(ms);
  return d.toLocaleDateString(undefined, {
    weekday: "short",
    day: "numeric",
    month: "short",
    ...(d.getFullYear() !== new Date(now).getFullYear() && { year: "numeric" }),
  });
}

export function groupByDay(plays: Play[], now = Date.now()): { label: string; plays: Play[] }[] {
  const groups: { day: number; label: string; plays: Play[] }[] = [];
  for (const p of plays) {
    const day = startOfDay(p.startedAt);
    const last = groups[groups.length - 1];
    if (last?.day === day) last.plays.push(p);
    else groups.push({ day, label: dayLabel(p.startedAt, now), plays: [p] });
  }
  return groups.map(({ label, plays: list }) => ({ label, plays: list }));
}

export const timeOfDay = (ms: number) =>
  new Date(ms).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

/** "Just now", "5 min ago", "2 h ago", "3 days ago". */
export function ago(ms: number, now = Date.now()): string {
  const minutes = Math.floor((now - ms) / 60_000);
  if (minutes < 1) return "Just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  const days = Math.floor(hours / 24);
  return days === 1 ? "1 day ago" : `${days} days ago`;
}
