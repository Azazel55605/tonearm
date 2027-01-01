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
  /** Server playlists shared with others. Missing: an older server or a device playlist, yours. */
  role?: PlaylistRole;
  ownerName?: string;
  /** People it's shared with, not counting the owner. */
  memberCount?: number;
}

export type PlaylistRole = "owner" | "editor" | "viewer";

/** Viewers open, play and download; editors also change tracks and the name; owners share and delete. */
export const roleOf = (p: Pick<PlaylistSummary, "role">): PlaylistRole => p.role ?? "owner";
export const canEdit = (p: Pick<PlaylistSummary, "role">) => roleOf(p) !== "viewer";
export const canManage = (p: Pick<PlaylistSummary, "role">) => roleOf(p) === "owner";

export interface PlaylistMember {
  userId: number;
  /** The account name, for changes. */
  username: string;
  /** For display. */
  name: string;
  role: PlaylistRole;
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
    update: (
      id: string,
      patch: { name?: string; description?: string; expectedUpdatedAt?: number },
    ) => send<Playlist>("PATCH", at(id), patch),
    add: (id: string, trackIds: number[], expectedUpdatedAt?: number) =>
      send<AddResult>("POST", `${at(id)}/tracks`, { trackIds, expectedUpdatedAt }),
    remove: (id: string, entryIds: string[], expectedUpdatedAt?: number) =>
      send<Playlist>("POST", `${at(id)}/tracks/remove`, { entryIds, expectedUpdatedAt }),
    /** The full new order: every entry ID once. */
    reorder: (id: string, entryIds: string[], expectedUpdatedAt: number) =>
      send<Playlist>("PUT", `${at(id)}/order`, { entryIds, expectedUpdatedAt }),
    delete: (id: string) => send<null>("DELETE", at(id)),
    /** Owner first, then the people it's shared with. Owners only. */
    members: (id: string) => send<PlaylistMember[]>("GET", `${at(id)}/members`),
    /** Shares it, or changes someone's role; returns everyone. */
    share: (id: string, username: string, role: "viewer" | "editor") =>
      send<PlaylistMember[]>("PUT", `${at(id)}/members`, { username, role }),
    /** Removes someone, or yourself to leave. */
    unshare: (id: string, userId: number) => send<null>("DELETE", `${at(id)}/members/${userId}`),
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
  /** Deleted, or no longer shared with you: the page goes back to the list. */
  gone?: boolean;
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
  ...(p.role ? { role: p.role } : {}),
  ...(p.ownerName !== undefined ? { ownerName: p.ownerName } : {}),
  ...(p.memberCount !== undefined ? { memberCount: p.memberCount } : {}),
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

  private opening = new Map<PlaylistScope, Promise<void>>();
  /** For views as they open: several at once share one request. After a change, use `refresh`. */
  ensure(scope: PlaylistScope) {
    const running = this.opening.get(scope);
    if (running) return running;
    const request = this.refresh(scope).finally(() => this.opening.delete(scope));
    this.opening.set(scope, request);
    return request;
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
      if (await this.vanished(scope, id)) return;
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

  /**
   * Whether a playlist that failed to load is gone for this account: deleted, or no longer
   * shared. Only a list the server actually sent counts; offline, the saved copy stays.
   */
  private async vanished(scope: PlaylistScope, id: string) {
    try {
      const list = await this.api(scope).list();
      if (list.some((p) => p.id === id)) return false;
      this.forget(scope, id, list);
      this.setView(scope, id, { data: null, error: null, stale: false, gone: true });
      this.emit();
      return true;
    } catch {
      return false;
    }
  }

  private forget(scope: PlaylistScope, id: string, list?: PlaylistSummary[]) {
    this.setView(scope, id, null);
    this.setScope(scope, {
      list: list ?? (this.scopes[scope].list ?? []).filter((p) => p.id !== id),
    });
    if (scope === "server")
      this.save((s) => {
        s.list = list ?? s.list.filter((p) => p.id !== id);
        s.details = without(s.details, (x) => x === id);
      });
  }

  /** An edit failed: shows the server's copy before the next one, never a replay of ours. */
  private async afterFailure(scope: PlaylistScope, id: string, e: unknown): Promise<never> {
    await this.load(scope, id);
    void this.refresh(scope);
    throw e;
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
    try {
      const expectedUpdatedAt = this.view(scope, id).data?.updatedAt;
      return this.changed(
        scope,
        await this.api(scope).update(
          id,
          expectedUpdatedAt === undefined ? patch : { ...patch, expectedUpdatedAt },
        ),
      );
    } catch (e) {
      return this.afterFailure(scope, id, e);
    }
  }
  async add(scope: PlaylistScope, id: string, tracks: Track[]) {
    try {
      const r = await this.api(scope).add(
        id,
        tracks.map((t) => t.id),
        this.view(scope, id).data?.updatedAt,
      );
      this.changed(scope, r.playlist);
      return r;
    } catch (e) {
      return this.afterFailure(scope, id, e);
    }
  }
  async remove(scope: PlaylistScope, id: string, entryIds: string[]) {
    try {
      return this.changed(
        scope,
        await this.api(scope).remove(id, entryIds, this.view(scope, id).data?.updatedAt),
      );
    } catch (e) {
      return this.afterFailure(scope, id, e);
    }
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
      // Someone else may have changed it: show their order before another move.
      this.setView(scope, id, { ...this.view(scope, id), data: before });
      this.emit();
      return this.afterFailure(scope, id, e);
    }
  }
  async delete(scope: PlaylistScope, id: string) {
    await this.api(scope).delete(id);
    this.forget(scope, id);
    this.emit();
  }

  /** The people a server playlist is shared with. Owners only. */
  members(id: string) {
    return this.api("server").members(id);
  }
  /** Shares it, or changes a role; the list and page show the new count. */
  async share(id: string, username: string, role: "viewer" | "editor") {
    const members = await this.api("server").share(id, username, role);
    await this.afterMembers(id);
    return members;
  }
  async unshare(id: string, userId: number) {
    await this.api("server").unshare(id, userId);
    await this.afterMembers(id);
  }
  /** Stops seeing a playlist someone shared with you. */
  async leave(id: string, myId: number) {
    await this.api("server").unshare(id, myId);
    this.forget("server", id);
    this.emit();
    void this.refresh("server");
  }
  private async afterMembers(id: string) {
    await Promise.all([this.refresh("server"), this.load("server", id)]);
  }
}

/** Tracks of a playlist that can be played: in the library, and on this device when offline. */
export function playableTracks(p: Playlist, canPlay: (t: Track) => boolean = () => true) {
  return p.entries.flatMap((e) => (e.track && canPlay(e.track) ? [e.track] : []));
}

/** How a server playlist is shared, in a few words, or "" for a private one. */
export function sharingText(p: Pick<PlaylistSummary, "role" | "ownerName" | "memberCount">) {
  const role = roleOf(p);
  if (role === "owner") {
    const n = p.memberCount ?? 0;
    return n ? `Shared with ${n.toLocaleString()} ${n === 1 ? "person" : "people"}` : "";
  }
  const by = p.ownerName ? `Shared by ${p.ownerName}` : "Shared with you";
  return `${by} · ${role === "editor" ? "You can edit" : "View only"}`;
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
    void store?.ensure(scope);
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
