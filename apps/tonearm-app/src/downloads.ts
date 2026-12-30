/** Live view of the downloads owned by the native player. */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createContext, useContext, useSyncExternalStore } from "react";
import { errorText, type Track } from "./bridge";
import type { ConnectionMonitor } from "./connection";

export type DownloadKind =
  "track" | "album" | "artist" | "folder" | "playlist" | "library" | "favourites" | "mix";
export type DownloadState = "waiting" | "downloading" | "paused" | "failed" | "done";

export interface DownloadTrack {
  id: number;
  title: string;
  artist: string;
  bytes: number;
  /** An older quality is still playable until this transfer completes. */
  replacing?: boolean;
}

export interface DownloadEntry {
  key: string;
  quality?: AudioQuality;
  /** Missing for every manually saved item. Previous files retire after replacements arrive. */
  dynamicSource?: DynamicSource | "previous";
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

export type AudioQuality = "original" | "320" | "192" | "128";
/** The choices for streams, downloads and rotating sources. */
export const qualityChoices: { value: AudioQuality; label: string }[] = [
  { value: "original", label: "Original" },
  ...(["320", "192", "128"] as const).map((rate) => ({ value: rate, label: `MP3 · ${rate} kbps` })),
];
export type DynamicSource = "recent" | "favourites" | "frequent" | "discovery";

export interface DynamicPolicy {
  budgetBytes: number;
  /** Omit disabled sources. At least one source is required. */
  sources: Partial<Record<DynamicSource, AudioQuality>>;
  network: "any" | "wifi" | "unmetered";
  chargingOnly: boolean;
  discoveryMode?: "forYou" | "unheard" | "rediscover";
}

export interface DynamicState {
  policy: DynamicPolicy | null;
  updatedAt: number | null;
  blockedBy: "offline" | "paused" | "background" | "wifi" | "unmetered" | "charging" | null;
  refreshing: boolean;
  error: string | null;
  /** May be smaller than the requested budget when manual downloads need space. */
  budgetBytes: number;
  plannedBytes: number;
  storedBytes: number;
  spaceLimited: boolean;
  freeBytes: number | null;
  reserveBytes: number;
}

export interface DynamicChange extends DownloadTrack {
  source: DynamicSource | "previous";
  quality: AudioQuality;
}

export interface DynamicPreview {
  add: DynamicChange[];
  remove: DynamicChange[];
  kept: number;
  sources: Partial<Record<DynamicSource, { tracks: number; bytes: number }>>;
  plannedBytes: number;
  downloadBytes: number;
  reclaimBytes: number;
  pinnedBytes: number;
  budgetBytes: number;
  freeBytes: number;
  reserveBytes: number;
  spaceLimited: boolean;
  blockedBy: "lowSpace" | null;
}

export interface DownloadSettings {
  offlineMode?: boolean;
  streamQuality?: AudioQuality;
  mobileQuality?: AudioQuality;
  downloadQuality?: AudioQuality;
  prefetch?: boolean;
  cacheBytes?: number;
  /** Only transfer on Wi-Fi on Android. */
  wifiOnly: boolean;
  limitBytes: number | null;
}

export interface DownloadSnapshot {
  dynamic?: DynamicState;
  /** Optional album extras, keyed by server album ID. Missing means off. */
  materials?: Record<
    number,
    { count: number; bytes: number; waiting: boolean; error: string | null }
  >;
  generation?: number;
  cacheUsed?: number;
  syncError?: string | null;
  waitingWifi?: boolean;
  error?: string;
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

export const isActive = (e: DownloadEntry) => e.state !== "done";

export const entryTotal = (e: DownloadEntry) => e.tracks.reduce((sum, t) => sum + t.bytes, 0);

/** Bytes of an entry that are on the device, including a track in progress. */
export function entryDone(e: DownloadEntry, s: DownloadSnapshot) {
  let done = 0;
  for (const t of e.tracks) {
    if (s.stored[t.id] !== undefined && !t.replacing) done += t.bytes;
    else if (s.partial?.id === t.id) done += s.partial.bytes;
  }
  return done;
}

export const usedBytes = (s: DownloadSnapshot) =>
  Object.values(s.stored).reduce((sum, b) => sum + b, 0) +
  Object.values(s.materials ?? {}).reduce((sum, m) => sum + m.bytes, 0);

export function formatSize(bytes: number): string {
  if (bytes <= 0) return "0 B";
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
  private s: DownloadSnapshot = defaults();
  private marks: DownloadMarks = { done: new Set(), tracks: new Set() };
  private listeners = new Set<() => void>();
  private request = 0;
  constructor(readonly account: string) {}

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  getSnapshot = () => this.s;
  getMarks = () => this.marks;
  entry(key: string) {
    return this.s.entries.find((e) => e.key === key);
  }
  private publish(snapshot: DownloadSnapshot) {
    this.s = snapshot;
    for (const listener of this.listeners) listener();
  }
  receive(snapshot: DownloadSnapshot) {
    const done = new Set(snapshot.entries.filter((e) => e.state === "done").map((e) => e.key));
    const tracks = new Set(Object.keys(snapshot.stored).map(Number));
    const same = <T>(a: Set<T>, b: ReadonlySet<T>) =>
      a.size === b.size && [...a].every((v) => b.has(v));
    if (
      snapshot.generation !== this.s.generation ||
      !same(done, this.marks.done) ||
      !same(tracks, this.marks.tracks)
    )
      this.marks = { done, tracks };
    this.publish(snapshot);
  }
  problem(e: unknown) {
    this.publish({ ...this.s, error: errorText(e) });
  }
  async refresh() {
    const token = ++this.request;
    try {
      const data = await invoke<DownloadSnapshot>("downloads_state", { account: this.account });
      if (token === this.request) this.receive(data);
    } catch (e) {
      if (token === this.request) this.problem(e);
    }
  }
  private syncing = false;
  async sync(force = true) {
    if (this.syncing || this.s.settings.offlineMode || this.s.paused) return;
    this.syncing = true;
    try {
      await invoke("downloads_sync", { account: this.account, force });
      if (force) await this.refresh();
    } finally {
      this.syncing = false;
    }
  }
  /** Poll only a small revision while visible. Native transfers outlive the webview. */
  watch(monitor: ConnectionMonitor) {
    let online = false;
    const run = () => {
      if (!online || document.visibilityState === "hidden") return;
      void this.sync(false).catch((e: unknown) => monitor.report(e));
    };
    const status = () => {
      const next = monitor.getSnapshot().status === "online";
      const changed = online !== next;
      online = next;
      if (changed) run();
    };
    const off = monitor.subscribe(status);
    const settings = this.subscribe(() => {
      const mode = this.s.settings.offlineMode;
      if (mode !== undefined) monitor.setOfflineMode(mode);
    });
    status();
    const timer = setInterval(run, 60_000);
    document.addEventListener("visibilitychange", run);
    window.addEventListener("online", run);
    return () => {
      clearInterval(timer);
      off();
      settings();
      document.removeEventListener("visibilitychange", run);
      window.removeEventListener("online", run);
    };
  }
  start() {
    let live = true;
    // Completing a track and starting the next both emit a change. Coalesce
    // those events and leave large catalog snapshots on the native side
    // while Android has the webview in the background.
    let timer: ReturnType<typeof setTimeout> | undefined;
    let fetching = false;
    let dirty = false;
    const visible = () => document.visibilityState !== "hidden";
    const changed = () => {
      dirty = true;
      if (!live || fetching || timer !== undefined || !visible()) return;
      timer = setTimeout(() => {
        timer = undefined;
        if (!live || !visible()) return;
        dirty = false;
        fetching = true;
        void this.refresh().finally(() => {
          fetching = false;
          if (dirty) changed();
        });
      }, 200);
    };
    document.addEventListener("visibilitychange", changed);
    const subs = [
      listen<string>("downloads-changed", ({ payload }) => {
        if (payload === this.account) changed();
      }),
      listen<{ account: string; partial: NonNullable<DownloadSnapshot["partial"]> }>(
        "download-progress",
        ({ payload }) => {
          if (
            live &&
            visible() &&
            payload.account === this.account &&
            this.s.partial?.id === payload.partial.id
          )
            this.publish({ ...this.s, partial: payload.partial });
        },
      ),
    ];
    void Promise.all(subs)
      .then(() => {
        if (live) void this.refresh();
      })
      .catch((e) => {
        if (live) this.problem(e);
      });
    return () => {
      live = false;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", changed);
      ++this.request;
      for (const sub of subs) void sub.then((off) => off()).catch(() => {});
    };
  }
  private async command(action: Record<string, unknown>) {
    await invoke("downloads_action", { account: this.account, action });
    await this.refresh();
  }
  private apply(action: Record<string, unknown>) {
    void this.command(action).catch((e) => this.problem(e));
  }
  add(info: EntryInfo, tracks: Track[]) {
    return this.command({ kind: "add", info, tracks });
  }
  /** Null previews turning automatic downloads off. Does not change saved files. */
  previewDynamic(policy: DynamicPolicy | null) {
    return invoke<DynamicPreview>("downloads_preview_dynamic", { account: this.account, policy });
  }
  /** Null removes only automatic copies. Native sync fills the selection when permitted. */
  setDynamic(policy: DynamicPolicy | null) {
    return this.command(policy ? { kind: "setDynamic", policy } : { kind: "clearDynamic" });
  }
  /** Turn a rotating track into an ordinary track download, including while offline. */
  pinDynamic(id: number) {
    return this.command({ kind: "pinDynamic", id });
  }
  /** Set true again to refresh a manifest or retry missing pages. */
  setAlbumMaterials(albumId: number, value: boolean) {
    return this.command({ kind: "setAlbumMaterials", albumId, value });
  }
  pause(key: string) {
    this.apply({ kind: "pause", key });
  }
  resume(key: string) {
    this.apply({ kind: "resume", key });
  }
  retry(key: string) {
    this.apply({ kind: "retry", key });
  }
  remove(key: string) {
    this.apply({ kind: "remove", key });
  }
  removeAll() {
    this.apply({ kind: "removeAll" });
  }
  setPaused(paused: boolean) {
    this.apply({ kind: "setPaused", paused });
  }
  clearCache() {
    this.apply({ kind: "clearCache" });
  }
  setSettings(patch: Partial<DownloadSettings>) {
    if (patch.offlineMode !== undefined)
      this.apply({ kind: "setOffline", value: patch.offlineMode });
    if (patch.prefetch !== undefined) this.apply({ kind: "setPrefetch", value: patch.prefetch });
    if (patch.cacheBytes !== undefined) this.apply({ kind: "setCache", bytes: patch.cacheBytes });
    if (patch.streamQuality)
      this.apply({ kind: "setQuality", target: "stream", quality: patch.streamQuality });
    if (patch.mobileQuality)
      this.apply({ kind: "setQuality", target: "mobile", quality: patch.mobileQuality });
    if (patch.downloadQuality)
      this.apply({ kind: "setQuality", target: "download", quality: patch.downloadQuality });
    if (patch.wifiOnly !== undefined) this.apply({ kind: "setWifiOnly", value: patch.wifiOnly });
    if (patch.limitBytes !== undefined) this.apply({ kind: "setLimit", bytes: patch.limitBytes });
  }
  async library() {
    const files = await invoke<Track[]>("downloads_library", { account: this.account });
    return new Map(files.map((track) => [track.id, track]));
  }
  playable(key: string) {
    return invoke<Track[]>("downloads_tracks", { account: this.account, key });
  }
}

/** Opens the activity panel; null outside `DownloadsProvider`. */
export const ActivityContext = createContext<(() => void) | null>(null);
export const useOpenDownloads = () => useContext(ActivityContext);

const emptyStore = new DownloadStore("");
const DownloadsContext = createContext<DownloadStore | null>(null);
export const DownloadsStoreProvider = DownloadsContext.Provider;

/** The store; tests can provide their own. */
export function useDownloadStore(): DownloadStore {
  const provided = useContext(DownloadsContext);
  return provided ?? emptyStore;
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
    | { kind: "folder"; folder: { rootId: number; path: string } }
    | { kind: "playlist"; playlist: { id: string } },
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
    case "playlist":
      return `playlist:${item.playlist.id}`;
  }
}

/** A completed parent subscription also covers its descendants. Match whole
 * path components so "Live" never marks "Live recordings" as downloaded. */
export function folderSaved(marks: DownloadMarks, folder: { rootId: number; path: string }) {
  if (marks.done.has("library")) return true;
  const prefix = `folder:${folder.rootId}:`;
  let path = folder.path;
  while (path) {
    if (marks.done.has(prefix + path)) return true;
    const slash = path.lastIndexOf("/");
    path = slash < 0 ? "" : path.slice(0, slash);
  }
  return marks.done.has(prefix);
}
