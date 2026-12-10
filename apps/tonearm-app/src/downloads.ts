/**
 * Downloads: offline copies of tracks, grouped into the entries the listener
 * chose (a track, album, artist or folder).
 *
 * This store simulates downloading: progress advances at a plausible speed
 * and nothing is written to disk. The engine side will replace `tick` with
 * real transfers and keep the same snapshot shape.
 */
import { createContext, useContext, useSyncExternalStore } from "react";
import type { Track } from "./bridge";

export type DownloadKind = "track" | "album" | "artist" | "folder";
export type DownloadState = "waiting" | "downloading" | "paused" | "failed" | "done";

export interface DownloadTrack {
  id: number;
  title: string;
  artist: string;
  bytes: number;
}

export interface DownloadEntry {
  key: string;
  kind: DownloadKind;
  title: string;
  subtitle: string;
  artworkId: number | null;
  seed: string;
  tracks: DownloadTrack[];
  state: DownloadState;
  addedAt: number;
  /** Why it failed, and how many tracks. */
  failure: { tracks: number; reason: string } | null;
}

export interface DownloadSettings {
  /** Phones: only download on Wi-Fi. Recorded now, enforced with real downloads. */
  wifiOnly: boolean;
  limitBytes: number | null;
}

export interface DownloadSnapshot {
  entries: DownloadEntry[];
  /** Stored tracks and their sizes. */
  stored: Record<number, number>;
  /** The track being downloaded and how far it got. */
  partial: { id: number; bytes: number } | null;
  paused: boolean;
  settings: DownloadSettings;
}

/** What marks cards and rows as downloaded; changes only when something finishes. */
export interface DownloadMarks {
  done: ReadonlySet<string>;
  tracks: ReadonlySet<number>;
}

export type EntryInfo = Pick<
  DownloadEntry,
  "key" | "kind" | "title" | "subtitle" | "artworkId" | "seed"
>;

const STORAGE_KEY = "tonearm.downloads.v1";
/** Simulated transfer speed. */
const BYTES_PER_SECOND = 6_000_000;
const TICK_MS = 250;

export const isActive = (e: DownloadEntry) => e.state !== "done";

export const entryTotal = (e: DownloadEntry) => e.tracks.reduce((sum, t) => sum + t.bytes, 0);

/** Bytes of an entry that are on the device, including a track in progress. */
export function entryDone(e: DownloadEntry, s: DownloadSnapshot) {
  let done = 0;
  for (const t of e.tracks) {
    if (s.stored[t.id] !== undefined) done += t.bytes;
    else if (s.partial?.id === t.id) done += s.partial.bytes;
  }
  return done;
}

export const usedBytes = (s: DownloadSnapshot) =>
  Object.values(s.stored).reduce((sum, b) => sum + b, 0);

export function formatSize(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(bytes >= 1e10 ? 0 : 1)} GB`;
  if (bytes >= 1e6) return `${Math.round(bytes / 1e6)} MB`;
  return `${Math.max(1, Math.round(bytes / 1e3))} KB`;
}

const defaults = (): DownloadSnapshot => ({
  entries: [],
  stored: {},
  partial: null,
  paused: false,
  settings: { wifiOnly: true, limitBytes: null },
});

export class DownloadStore {
  private s: DownloadSnapshot;
  private marks: DownloadMarks = { done: new Set(), tracks: new Set() };
  private listeners = new Set<() => void>();
  private timer: ReturnType<typeof setInterval> | undefined;

  constructor(
    private storage: Pick<Storage, "getItem" | "setItem"> | null = safeStorage(),
    private autoRun = true,
    private now = Date.now,
  ) {
    this.s = defaults();
    try {
      const saved = this.storage?.getItem(STORAGE_KEY);
      if (saved) {
        const data = JSON.parse(saved) as Partial<DownloadSnapshot>;
        this.s = {
          ...this.s,
          ...data,
          settings: { ...this.s.settings, ...data.settings },
          partial: null,
          // A download in progress when the app closed starts its track again.
          entries: (data.entries ?? []).map((e) =>
            e.state === "downloading" ? { ...e, state: "waiting" } : e,
          ),
        };
      }
    } catch {
      /* Unreadable state starts empty. */
    }
    this.updateMarks();
    this.run();
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  getSnapshot = () => this.s;
  getMarks = () => this.marks;

  entry(key: string) {
    return this.s.entries.find((e) => e.key === key);
  }

  /** Bytes still to fetch for these tracks, not counting stored or already queued ones. */
  private needed(tracks: DownloadTrack[]) {
    const queued = new Set(
      this.s.entries.filter(isActive).flatMap((e) => e.tracks.map((t) => t.id)),
    );
    let bytes = 0;
    const seen = new Set<number>();
    for (const t of tracks) {
      if (this.s.stored[t.id] !== undefined || queued.has(t.id) || seen.has(t.id)) continue;
      seen.add(t.id);
      bytes += t.bytes;
    }
    return bytes;
  }

  /** Space the stored and waiting downloads will take. */
  committedBytes() {
    const queued = new Map<number, number>();
    for (const e of this.s.entries.filter(isActive))
      for (const t of e.tracks) if (this.s.stored[t.id] === undefined) queued.set(t.id, t.bytes);
    let total = usedBytes(this.s);
    for (const b of queued.values()) total += b;
    return total;
  }

  /** Starts downloading an item. Returns why it can't, if it can't. */
  add(info: EntryInfo, tracks: Track[]): string | null {
    if (this.entry(info.key)) return null;
    const list = tracks.map((t) => ({
      id: t.id,
      title: t.title,
      artist: t.artist.name,
      bytes: t.fileSize,
    }));
    const limit = this.s.settings.limitBytes;
    if (limit !== null) {
      const need = this.needed(list);
      const left = Math.max(0, limit - this.committedBytes());
      if (need > left)
        return `Not enough room under your ${formatSize(limit)} limit: this needs ${formatSize(need)} and ${formatSize(left)} is left.`;
    }
    const entry: DownloadEntry = {
      ...info,
      tracks: list,
      state: "waiting",
      addedAt: this.now(),
      failure: null,
    };
    this.commit({ ...this.s, entries: [...this.s.entries, entry] });
    this.run();
    return null;
  }

  private setState(key: string, state: DownloadState, failure: DownloadEntry["failure"] = null) {
    const partial = this.s.partial;
    const mine = partial && this.entry(key)?.tracks.some((t) => t.id === partial.id);
    this.commit({
      ...this.s,
      // Pausing drops the track in progress; it starts again on resume.
      partial: mine ? null : partial,
      entries: this.s.entries.map((e) => (e.key === key ? { ...e, state, failure } : e)),
    });
  }

  pause(key: string) {
    if (this.entry(key)?.state === "done") return;
    this.setState(key, "paused");
  }
  resume(key: string) {
    if (this.entry(key)?.state !== "paused") return;
    this.setState(key, "waiting");
    this.run();
  }
  retry(key: string) {
    if (this.entry(key)?.state !== "failed") return;
    this.setState(key, "waiting");
    this.run();
  }
  /** For the engine (and tests): the entry stopped with tracks it couldn't fetch. */
  fail(key: string, tracks: number, reason: string) {
    this.setState(key, "failed", { tracks, reason });
  }

  /** Removes an entry and the stored tracks no other entry needs. Cancel is the same. */
  remove(key: string) {
    const gone = this.entry(key);
    if (!gone) return;
    const entries = this.s.entries.filter((e) => e.key !== key);
    const kept = new Set(entries.flatMap((e) => e.tracks.map((t) => t.id)));
    const dropped = new Set(gone.tracks.filter((t) => !kept.has(t.id)).map((t) => t.id));
    const stored = Object.fromEntries(
      Object.entries(this.s.stored).filter(([id]) => !dropped.has(Number(id))),
    );
    const partial = this.s.partial && kept.has(this.s.partial.id) ? this.s.partial : null;
    this.commit({ ...this.s, entries, stored, partial });
    this.run();
  }

  removeAll() {
    this.commit({ ...this.s, entries: [], stored: {}, partial: null });
  }

  setPaused(paused: boolean) {
    this.commit({ ...this.s, paused });
    this.run();
  }

  setSettings(patch: Partial<DownloadSettings>) {
    this.commit({ ...this.s, settings: { ...this.s.settings, ...patch } });
  }

  /** Advances the simulated transfer by `ms`. */
  tick(ms: number) {
    if (this.s.paused) return;
    let budget = (BYTES_PER_SECOND * ms) / 1000;
    let s = this.s;
    let finished = false;
    while (budget > 0) {
      const entry = s.entries.find((e) => e.state === "downloading" || e.state === "waiting");
      if (!entry) break;
      const next = entry.tracks.find((t) => s.stored[t.id] === undefined);
      if (!next) {
        s = { ...s, entries: s.entries.map((e) => (e === entry ? { ...e, state: "done" } : e)) };
        finished = true;
        continue;
      }
      if (entry.state === "waiting")
        s = {
          ...s,
          entries: s.entries.map((e) => (e === entry ? { ...e, state: "downloading" } : e)),
        };
      const have = s.partial?.id === next.id ? s.partial.bytes : 0;
      const got = Math.min(next.bytes - have, budget);
      budget -= got;
      if (have + got >= next.bytes) {
        s = { ...s, stored: { ...s.stored, [next.id]: next.bytes }, partial: null };
        finished = true;
      } else {
        s = { ...s, partial: { id: next.id, bytes: have + got } };
      }
    }
    this.commit(s, finished);
    if (!s.entries.some((e) => e.state === "downloading" || e.state === "waiting")) this.stop();
  }

  private run() {
    if (!this.autoRun || this.timer || this.s.paused) return;
    if (!this.s.entries.some((e) => e.state === "waiting" || e.state === "downloading")) return;
    this.timer = setInterval(() => this.tick(TICK_MS), TICK_MS);
  }

  private stop() {
    clearInterval(this.timer);
    this.timer = undefined;
  }

  private updateMarks() {
    this.marks = {
      done: new Set(this.s.entries.filter((e) => e.state === "done").map((e) => e.key)),
      tracks: new Set(Object.keys(this.s.stored).map(Number)),
    };
  }

  private commit(next: DownloadSnapshot, save = true) {
    const marksChanged =
      next.stored !== this.s.stored ||
      next.entries.some((e, i) => e.state !== this.s.entries[i]?.state) ||
      next.entries.length !== this.s.entries.length;
    this.s = next;
    if (marksChanged) this.updateMarks();
    if (next.paused) this.stop();
    if (save) {
      try {
        const { entries, stored, paused, settings } = next;
        this.storage?.setItem(STORAGE_KEY, JSON.stringify({ entries, stored, paused, settings }));
      } catch {
        /* Storage may be full or unavailable. */
      }
    }
    for (const l of this.listeners) l();
  }
}

function safeStorage() {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** Opens the activity panel; null outside `DownloadsProvider`. */
export const ActivityContext = createContext<(() => void) | null>(null);
export const useOpenDownloads = () => useContext(ActivityContext);

let shared: DownloadStore | null = null;
const DownloadsContext = createContext<DownloadStore | null>(null);
export const DownloadsStoreProvider = DownloadsContext.Provider;

/** The store; tests can provide their own. */
export function useDownloadStore(): DownloadStore {
  const provided = useContext(DownloadsContext);
  if (provided) return provided;
  shared ??= new DownloadStore();
  return shared;
}

/** Everything about downloads; changes several times a second while downloading. */
export function useDownloads() {
  const store = useDownloadStore();
  return useSyncExternalStore(store.subscribe, store.getSnapshot);
}

/** Only what's finished, for marks on cards and rows. */
export function useDownloadMarks() {
  const store = useDownloadStore();
  return useSyncExternalStore(store.subscribe, store.getMarks);
}

/** The download entry key for an item. */
export function downloadKey(
  item:
    | { kind: "track"; track: { id: number } }
    | { kind: "album"; album: { id: number } }
    | { kind: "artist"; artist: { id: number } }
    | { kind: "folder"; folder: { rootId: number; path: string } },
): string {
  switch (item.kind) {
    case "track":
      return `track:${item.track.id}`;
    case "album":
      return `album:${item.album.id}`;
    case "artist":
      return `artist:${item.artist.id}`;
    case "folder":
      return `folder:${item.folder.rootId}:${item.folder.path}`;
  }
}
