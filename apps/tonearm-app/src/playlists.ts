/**
 * Playlists: kept on the server for the signed-in user, or on this device for
 * device music. Both speak the same requests; only the transport differs.
 */
import { createContext, useContext, useEffect, useSyncExternalStore } from "react";
import { errorText, type SendMethod, type Track } from "./bridge";

export type PlaylistScope = "server" | "device";

export interface PlaylistSummary {
  id: string;
  name: string;
  description: string;
  trackCount: number;
  durationMs: number;
  /** Covers of the first albums in the playlist, at most four, for its mosaic. */
  artworkIds: number[];
  /** Milliseconds since the epoch. */
  updatedAt: number;
}

export interface PlaylistEntry {
  /** Stable per entry: the same track can be in a playlist once only, but IDs survive rescans. */
  entryId: string;
  trackId: number;
  /** Null when the track is no longer in the library. */
  track: Track | null;
}

export interface Playlist extends PlaylistSummary {
  entries: PlaylistEntry[];
}

export interface AddResult {
  playlist: Playlist;
  added: number;
  /** Already in the playlist. */
  skipped: number;
}

export type Send = <T>(method: SendMethod, path: string, body?: unknown) => Promise<T>;

/** The playlist requests, over the server (`api_send`) or the device (`local_send`). */
export function makePlaylistApi(send: Send) {
  const at = (id: string) => `playlists/${encodeURIComponent(id)}`;
  return {
    list: () => send<PlaylistSummary[]>("GET", "playlists"),
    get: (id: string) => send<Playlist>("GET", at(id)),
    create: (name: string, description: string, trackIds: number[]) =>
      send<Playlist>("POST", "playlists", { name, description, trackIds }),
    update: (id: string, patch: { name?: string; description?: string }) =>
      send<Playlist>("PATCH", at(id), patch),
    add: (id: string, trackIds: number[]) =>
      send<AddResult>("POST", `${at(id)}/tracks`, { trackIds }),
    remove: (id: string, entryIds: string[]) =>
      send<Playlist>("POST", `${at(id)}/tracks/remove`, { entryIds }),
    /** The full new order: every entry ID once. */
    reorder: (id: string, entryIds: string[], expectedUpdatedAt: number) =>
      send<Playlist>("PUT", `${at(id)}/order`, { entryIds, expectedUpdatedAt }),
    delete: (id: string) => send<null>("DELETE", at(id)),
  };
}

export type PlaylistApi = ReturnType<typeof makePlaylistApi>;

export interface ScopeState {
  list: PlaylistSummary[] | null;
  error: string | null;
  /** Shown from the copy saved on this device; the server can't be reached. */
  stale: boolean;
}

export interface PlaylistView {
  data: Playlist | null;
  error: string | null;
  stale: boolean;
}

const empty: ScopeState = { list: null, error: null, stale: false };
const notLoaded: PlaylistView = { data: null, error: null, stale: false };

export const summaryOf = (p: Playlist): PlaylistSummary => ({
  id: p.id,
  name: p.name,
  description: p.description,
  trackCount: p.trackCount,
  durationMs: p.durationMs,
  artworkIds: p.artworkIds,
  updatedAt: p.updatedAt,
});

const without = (details: Record<string, Playlist>, drop: (id: string) => boolean) =>
  Object.fromEntries(Object.entries(details).filter(([id]) => !drop(id)));

/** Puts a changed playlist first: lists are ordered by last change. */
function upsert(list: PlaylistSummary[] | null, p: PlaylistSummary) {
  return [p, ...(list ?? []).filter((x) => x.id !== p.id)];
}

interface Saved {
  list: PlaylistSummary[];
  details: Record<string, Playlist>;
}

/**
 * Lists and opened playlists for both scopes. Server playlists are also saved
 * on this device, so they can be shown (read-only) without a connection.
 */
export class PlaylistStore {
  private scopes: Record<PlaylistScope, ScopeState> = { server: empty, device: empty };
  private details = new Map<string, PlaylistView>();
  private listeners = new Set<() => void>();

  constructor(
    private apis: { server: PlaylistApi | null; device: PlaylistApi },
    private storage: Pick<Storage, "getItem" | "setItem"> | null = null,
    private storageKey = "tonearm.playlists",
  ) {}

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  scope = (scope: PlaylistScope) => this.scopes[scope];
  view = (scope: PlaylistScope, id: string) => this.details.get(`${scope}:${id}`) ?? notLoaded;
  available = (scope: PlaylistScope) => scope === "device" || this.apis.server !== null;

  private emit() {
    for (const l of this.listeners) l();
  }
  private api(scope: PlaylistScope) {
    const api = scope === "server" ? this.apis.server : this.apis.device;
    if (!api) throw new Error("Connect to a server to use its playlists.");
    return api;
  }
  private setScope(scope: PlaylistScope, next: Partial<ScopeState>) {
    this.scopes = { ...this.scopes, [scope]: { ...this.scopes[scope], ...next } };
  }
  private setView(scope: PlaylistScope, id: string, next: PlaylistView | null) {
    const key = `${scope}:${id}`;
    if (next) this.details.set(key, next);
    else this.details.delete(key);
  }

  private saved(): Saved {
    try {
      const raw = this.storage?.getItem(this.storageKey);
      if (raw) return JSON.parse(raw) as Saved;
    } catch {
      // A broken copy is treated as none.
    }
    return { list: [], details: {} };
  }
  private save(change: (s: Saved) => void) {
    if (!this.storage) return;
    const s = this.saved();
    change(s);
    try {
      this.storage.setItem(this.storageKey, JSON.stringify(s));
    } catch {
      // Full storage: playlists still work online.
    }
  }

  /** A changed playlist: updates its page, the list, and the saved copy. */
  private changed(scope: PlaylistScope, p: Playlist) {
    this.setView(scope, p.id, { data: p, error: null, stale: false });
    this.setScope(scope, { list: upsert(this.scopes[scope].list, summaryOf(p)) });
    if (scope === "server")
      this.save((s) => {
        s.list = upsert(s.list, summaryOf(p));
        s.details[p.id] = p;
      });
    this.emit();
    return p;
  }

  async refresh(scope: PlaylistScope) {
    if (!this.available(scope)) return;
    try {
      const list = await this.api(scope).list();
      this.setScope(scope, { list, error: null, stale: false });
      if (scope === "server")
        this.save((s) => {
          s.list = list;
          // Forget saved playlists that were deleted elsewhere.
          const keep = new Set(list.map((p) => p.id));
          s.details = without(s.details, (id) => !keep.has(id));
        });
    } catch (e) {
      const saved = scope === "server" ? this.saved().list : [];
      if (saved.length) this.setScope(scope, { list: saved, error: null, stale: true });
      else this.setScope(scope, { error: errorText(e), stale: false });
    }
    this.emit();
  }

  async load(scope: PlaylistScope, id: string) {
    try {
      const p = await this.api(scope).get(id);
      this.setView(scope, id, { data: p, error: null, stale: false });
      if (scope === "server")
        this.save((s) => {
          s.details[id] = p;
        });
    } catch (e) {
      const saved = scope === "server" ? this.saved().details[id] : undefined;
      this.setView(
        scope,
        id,
        saved
          ? { data: saved, error: null, stale: true }
          : { data: this.view(scope, id).data, error: errorText(e), stale: false },
      );
    }
    this.emit();
  }

  async create(scope: PlaylistScope, name: string, description = "", tracks: Track[] = []) {
    const p = await this.api(scope).create(
      name,
      description,
      tracks.map((t) => t.id),
    );
    return this.changed(scope, p);
  }
  async update(scope: PlaylistScope, id: string, patch: { name?: string; description?: string }) {
    return this.changed(scope, await this.api(scope).update(id, patch));
  }
  async add(scope: PlaylistScope, id: string, tracks: Track[]) {
    const r = await this.api(scope).add(
      id,
      tracks.map((t) => t.id),
    );
    this.changed(scope, r.playlist);
    return r;
  }
  async remove(scope: PlaylistScope, id: string, entryIds: string[]) {
    return this.changed(scope, await this.api(scope).remove(id, entryIds));
  }
  /** Moves an entry and shows the new order at once; reverts if the request fails. */
  async move(scope: PlaylistScope, id: string, from: number, to: number) {
    const before = this.view(scope, id).data;
    if (!before) return;
    const entries = before.entries.slice();
    const [moved] = entries.splice(from, 1);
    if (!moved) return;
    entries.splice(to, 0, moved);
    this.setView(scope, id, { ...this.view(scope, id), data: { ...before, entries } });
    this.emit();
    try {
      return this.changed(
        scope,
        await this.api(scope).reorder(
          id,
          entries.map((e) => e.entryId),
          before.updatedAt,
        ),
      );
    } catch (e) {
      this.setView(scope, id, { ...this.view(scope, id), data: before });
      this.emit();
      throw e;
    }
  }
  async delete(scope: PlaylistScope, id: string) {
    await this.api(scope).delete(id);
    this.setView(scope, id, null);
    this.setScope(scope, { list: (this.scopes[scope].list ?? []).filter((p) => p.id !== id) });
    if (scope === "server")
      this.save((s) => {
        s.list = s.list.filter((p) => p.id !== id);
        s.details = without(s.details, (x) => x === id);
      });
    this.emit();
  }
}

/** Tracks of a playlist that can be played: in the library, and on this device when offline. */
export function playableTracks(p: Playlist, canPlay: (t: Track) => boolean = () => true) {
  return p.entries.flatMap((e) => (e.track && canPlay(e.track) ? [e.track] : []));
}

export const playlistCount = (n: number) => `${n.toLocaleString()} ${n === 1 ? "track" : "tracks"}`;

export function playlistLength(ms: number) {
  const minutes = Math.round(ms / 60000);
  if (minutes < 1) return "under a minute";
  if (minutes < 60) return `${minutes} min`;
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return m ? `${h} h ${m} min` : `${h} h`;
}

const PlaylistContext = createContext<PlaylistStore | null>(null);
export const PlaylistProvider = PlaylistContext.Provider;
export const usePlaylistStore = () => useContext(PlaylistContext);

const noop = () => () => {};

/** The playlists of one scope, loaded on first use. */
export function usePlaylists(scope: PlaylistScope): ScopeState {
  const store = usePlaylistStore();
  const state = useSyncExternalStore(store?.subscribe ?? noop, () =>
    store ? store.scope(scope) : empty,
  );
  useEffect(() => {
    void store?.refresh(scope);
  }, [store, scope]);
  return state;
}

/** One playlist with its tracks, loaded when opened. */
export function usePlaylist(scope: PlaylistScope, id: string): PlaylistView {
  const store = usePlaylistStore();
  const view = useSyncExternalStore(store?.subscribe ?? noop, () =>
    store ? store.view(scope, id) : notLoaded,
  );
  useEffect(() => {
    void store?.load(scope, id);
  }, [store, scope, id]);
  return view;
}
