import {
  createContext,
  useContext,
  useEffect,
  useEffectEvent,
  useState,
  useSyncExternalStore,
} from "react";
import { errorText, type FolderListing, type FolderRef } from "./bridge";

/** Short-lived browse results for one signed-in session. */
export class LibraryCache {
  private readonly entries = new Map<string, { value: unknown; time: number; revision: number }>();
  private readonly pending = new Map<string, Promise<unknown>>();
  private revision = 0;
  private listeners = new Set<() => void>();
  getRevision = () => this.revision;
  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  refresh(revision: number) {
    if (revision === this.revision) return;
    this.revision = revision;
    this.pending.clear();
    for (const listener of this.listeners) listener();
  }

  peek<T>(key: string) {
    return this.entries.get(key)?.value as T | undefined;
  }

  load<T>(key: string, fetch: () => Promise<T>): Promise<T> {
    const saved = this.entries.get(key);
    const revision = this.revision;
    if (saved?.revision === revision && Date.now() - saved.time < 30_000)
      return Promise.resolve(saved.value as T);
    const pending = this.pending.get(key);
    if (pending) return pending as Promise<T>;
    const request = fetch()
      .then((value) => {
        if (revision !== this.revision) return value;
        this.entries.delete(key);
        this.entries.set(key, { value, time: Date.now(), revision });
        if (this.entries.size > 32) {
          const oldest = this.entries.keys().next();
          if (!oldest.done) this.entries.delete(oldest.value);
        }
        return value;
      })
      .finally(() => {
        if (revision === this.revision) this.pending.delete(key);
      });
    this.pending.set(key, request);
    return request;
  }
}

export const BrowseCache = createContext<LibraryCache | null>(null);
const noCache = () => () => {};
const zero = () => 0;
export function useBrowseRevision() {
  const cache = useContext(BrowseCache);
  return useSyncExternalStore(cache?.subscribe ?? noCache, cache?.getRevision ?? zero);
}

export function folderKey(at: { rootId: number; path: string } | null) {
  return at ? `folder/${at.rootId}/${at.path}` : "folders";
}

/** Show the path immediately, including while a newly tapped folder is loading. */
export function parentFolders(at: FolderRef | null, cache: LibraryCache | null): FolderRef[] {
  if (!at?.path) return [];
  const saved = cache?.peek<FolderListing>(folderKey(at));
  if (saved) return saved.parents;
  const root =
    cache?.peek<FolderListing>("folders")?.folders.find((f) => f.rootId === at.rootId) ??
    cache?.peek<FolderListing>(folderKey({ rootId: at.rootId, path: "" }))?.folder;
  const parts = at.path.split("/");
  return [
    { rootId: at.rootId, path: "", name: root?.name ?? "Library folder" },
    ...parts
      .slice(0, -1)
      .map((name, i) => ({ rootId: at.rootId, path: parts.slice(0, i + 1).join("/"), name })),
  ];
}

export function useLibraryData<T>(key: string, load: () => Promise<T>, group = key) {
  const cache = useContext(BrowseCache);
  const revision = useBrowseRevision();
  const fetch = useEffectEvent(load);
  const [last, setLast] = useState<{
    cache: LibraryCache | null;
    group: string;
    data?: T;
    error?: string;
  }>();
  useEffect(() => {
    let active = true;
    const request = cache ? cache.load(key, fetch) : fetch();
    request.then(
      (data) => {
        if (active) setLast({ cache, group, data });
      },
      (e: unknown) => {
        if (active) setLast({ cache, group, error: errorText(e) });
      },
    );
    return () => {
      active = false;
    };
  }, [cache, key, group, revision]);
  const current = last?.cache === cache && last.group === group ? last : undefined;
  return { data: cache?.peek<T>(key) ?? current?.data, error: current?.error };
}

/**
 * Counts changes to a library from the first revision heard. What loaded while the revision was
 * still unknown is that revision, so hearing it is no reason to load everything again.
 */
export function useRevision(revision: number | undefined) {
  const [first, setFirst] = useState(revision);
  if (first === undefined && revision !== undefined) setFirst(revision);
  return revision === undefined ? 0 : revision - (first ?? revision);
}
