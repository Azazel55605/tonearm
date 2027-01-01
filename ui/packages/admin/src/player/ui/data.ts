/** What the server answered, kept for one login so Back shows a page at once. */
import { useCallback, useEffect, useEffectEvent, useSyncExternalStore } from "react";
import { PlayerError, type Playlist, type PlaylistSummary } from "../client";
import { useApp } from "./app";

export function errorText(e: unknown): string {
  return e instanceof Error && e.message ? e.message : "Something went wrong. Try again.";
}
export const isStatus = (e: unknown, status: number) =>
  e instanceof PlayerError && e.status === status;

interface Entry {
  data?: unknown;
  error?: string;
  /** The server says it isn't there, or isn't yours any more. */
  gone?: boolean;
}
const EMPTY: Entry = {};
const FRESH_MS = 30_000;

export class DataCache {
  private entries = new Map<string, Entry>();
  private loadedAt = new Map<string, number>();
  private running = new Map<string, symbol>();
  private listeners = new Set<() => void>();

  subscribe = (notify: () => void) => {
    this.listeners.add(notify);
    return () => {
      this.listeners.delete(notify);
    };
  };
  entry = (key: string) => this.entries.get(key) ?? EMPTY;
  isLoading = (key: string) => this.running.has(key);
  peek = <T>(key: string) => this.entries.get(key)?.data as T | undefined;
  private put(key: string, entry: Entry) {
    this.entries.set(key, entry);
    this.listeners.forEach((fn) => fn());
  }
  /** Something newer than any answer still on its way. */
  set(key: string, data: unknown) {
    this.running.delete(key);
    this.loadedAt.set(key, Date.now());
    this.put(key, { data });
  }
  drop(key: string) {
    this.running.delete(key);
    this.loadedAt.delete(key);
    this.put(key, EMPTY);
  }
  async load(key: string, fetch: () => Promise<unknown>, force = false) {
    if (!force) {
      if (this.running.has(key)) return;
      if (Date.now() - (this.loadedAt.get(key) ?? -Infinity) < FRESH_MS) return;
    }
    const run = Symbol(key);
    this.running.set(key, run);
    try {
      const data = await fetch();
      if (this.running.get(key) !== run) return;
      this.set(key, data);
    } catch (e) {
      if (this.running.get(key) !== run) return;
      this.running.delete(key);
      // Keep what's on screen when only a refresh failed.
      this.put(
        key,
        isStatus(e, 404)
          ? { error: errorText(e), gone: true }
          : { ...this.entry(key), error: errorText(e) },
      );
    }
  }
}

/** One answer from the server. An answer for another key never shows under this one. */
export function useData<T>(key: string, fetch: () => Promise<T>) {
  const { cache } = useApp();
  const entry = useSyncExternalStore(cache.subscribe, () => cache.entry(key));
  const load = useEffectEvent((force: boolean) => cache.load(key, fetch, force));
  useEffect(() => {
    void load(false);
  }, [key]);
  const reload = () => void cache.load(key, fetch, true);
  return { data: entry.data as T | undefined, error: entry.error, gone: !!entry.gone, reload };
}

interface Paged<T> {
  items: T[];
  /** Rows asked for so far; more than `items` when a row came back twice. */
  read: number;
  total: number;
}
const PAGE = 100;

/** A long list, read a page at a time as it's scrolled. */
export function usePages<T extends { id: number }>(
  key: string,
  fetch: (page: { offset: number; limit: number }) => Promise<{ items: T[]; total: number }>,
) {
  const { cache } = useApp();
  const { data, error, reload } = useData<Paged<T>>(key, async () => {
    // DataCache already reuses fresh pages. When stale, revalidate from the
    // start in one bounded request. The old list stays visible until it lands.
    cache.drop(key + "/more");
    const read = cache.peek<Paged<T>>(key)?.read ?? 0;
    const page = await fetch({ offset: 0, limit: Math.min(500, Math.max(PAGE, read)) });
    return { ...page, read: page.items.length };
  });
  const more = useSyncExternalStore(cache.subscribe, () => cache.entry(key + "/more"));
  const done = !!data && data.read >= data.total;
  const next = useCallback(async () => {
    const now = cache.peek<Paged<T>>(key);
    if (!now || now.read >= now.total || cache.isLoading(key) || cache.isLoading(key + "/more"))
      return;
    await cache.load(
      key + "/more",
      async () => {
        const page = await fetch({ offset: now.read, limit: PAGE });
        if (cache.isLoading(key) || cache.peek(key) !== now) return;
        const known = new Set(now.items.map((item) => item.id));
        const fresh = page.items.filter((item) => !known.has(item.id));
        // An empty page before the end: rows were removed meanwhile.
        const total = page.items.length ? page.total : now.read;
        cache.set(key, {
          items: [...now.items, ...fresh],
          read: now.read + page.items.length,
          total,
        });
        return null;
      },
      // Each page is a new question, however recent the last one was.
      true,
    );
  }, [cache, key, fetch]);
  return { data, error: error ?? undefined, moreError: more.error, done, next, reload };
}

export const playlistKey = (id: string) => `playlist/${id}`;

/** Puts a changed playlist everywhere it's shown. */
export function savePlaylist(cache: DataCache, playlist: Playlist) {
  cache.set(playlistKey(playlist.id), playlist);
  const list = cache.peek<PlaylistSummary[]>("playlists");
  if (!list) return;
  const known = list.some((p) => p.id === playlist.id);
  cache.set(
    "playlists",
    known ? list.map((p) => (p.id === playlist.id ? playlist : p)) : [playlist, ...list],
  );
}
export function forgetPlaylist(cache: DataCache, id: string) {
  const list = cache.peek<PlaylistSummary[]>("playlists");
  if (list)
    cache.set(
      "playlists",
      list.filter((p) => p.id !== id),
    );
  cache.drop(playlistKey(id));
}
