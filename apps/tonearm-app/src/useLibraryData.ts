import { createContext, useContext, useEffect, useEffectEvent, useState } from "react";
import { errorText, type FolderListing, type FolderRef } from "./bridge";

/** Short-lived browse results for one signed-in mobile session. */
export class LibraryCache {
  private readonly entries = new Map<string, { value: unknown; time: number }>();
  private readonly pending = new Map<string, Promise<unknown>>();

  peek<T>(key: string) {
    return this.entries.get(key)?.value as T | undefined;
  }

  load<T>(key: string, fetch: () => Promise<T>): Promise<T> {
    const saved = this.entries.get(key);
    if (saved && Date.now() - saved.time < 30_000) return Promise.resolve(saved.value as T);
    const pending = this.pending.get(key);
    if (pending) return pending as Promise<T>;
    const request = fetch()
      .then((value) => {
        this.entries.delete(key);
        this.entries.set(key, { value, time: Date.now() });
        if (this.entries.size > 32) {
          const oldest = this.entries.keys().next();
          if (!oldest.done) this.entries.delete(oldest.value);
        }
        return value;
      })
      .finally(() => this.pending.delete(key));
    this.pending.set(key, request);
    return request;
  }
}

export const BrowseCache = createContext<LibraryCache | null>(null);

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

export function useLibraryData<T>(key: string, load: () => Promise<T>) {
  const cache = useContext(BrowseCache);
  const fetch = useEffectEvent(load);
  const [last, setLast] = useState<{ key: string; data?: T; error?: string }>();
  useEffect(() => {
    let active = true;
    const request = cache ? cache.load(key, fetch) : fetch();
    request.then(
      (data) => {
        if (active) setLast({ key, data });
      },
      (e: unknown) => {
        if (active) setLast({ key, error: errorText(e) });
      },
    );
    return () => {
      active = false;
    };
  }, [cache, key]);
  const current = last?.key === key ? last : undefined;
  return { data: current?.data ?? cache?.peek<T>(key), error: current?.error };
}
