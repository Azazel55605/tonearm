/** TV rails use the existing paged APIs. Only open a collection on selection,
 * never on focus. Rust keeps the full list and returns one page at a time. */
import { invoke } from "@tauri-apps/api/core";
import {
  artUrl,
  trackArt,
  server,
  type Album,
  type Artist,
  type Folder,
  type Page,
  type SearchResults,
  type ServerInfo,
  type Track,
} from "../bridge";
import type { PlaysPage } from "../listening";
import type { PlaylistScope } from "../playlists";
import { tunerStore } from "../tunerStore";
import { ownQueue } from "./player";

export type TvCollection =
  | { kind: "album" | "artist"; id: number }
  | { kind: "playlist" | "mix"; id: string }
  | { kind: "folder"; rootId?: number; path?: string }
  | { kind: "favourites" }
  | { kind: "downloads"; account: string };

export const tvDownloads = (session: ServerInfo) => ({
  kind: "downloads" as const,
  account: JSON.stringify([session.url, session.username]),
});

export const setTvOffline = (session: ServerInfo, value: boolean) =>
  invoke<undefined>("downloads_action", {
    account: tvDownloads(session).account,
    action: { kind: "setOffline", value },
  });

export interface TvPage {
  handle: number;
  offset: number;
  limit: number;
  folderCount: number;
  trackCount: number;
  unavailable: number;
  folderSettings?: Folder["settings"] | null;
  folders: Folder[];
  tracks: Track[];
}

const pageSize = (limit: number) => Math.min(32, Math.max(1, Math.trunc(limit) || 12));

export function tvLibrary(scope: PlaylistScope) {
  function get<T>(path: string) {
    return scope === "device" ? invoke<T>("local_get", { path }) : server.get<T>(path);
  }

  return {
    albums: (
      sort: "added" | "title" | "artist" | "year" = "added",
      offset = 0,
      limit = 12,
      artistId?: number,
    ) =>
      get<Page<Album>>(
        `albums?sort=${sort}&offset=${offset}&limit=${pageSize(limit)}` +
          (artistId == null ? "" : `&artistId=${artistId}`),
      ),
    artists: (offset = 0, limit = 12) =>
      get<Page<Artist>>(`artists?offset=${offset}&limit=${pageSize(limit)}`),
    recent: (before?: number, limit = 12) =>
      get<PlaysPage>(
        `plays?limit=${pageSize(limit)}` + (before == null ? "" : `&before=${before}`),
      ),
    search: (text: string, limit = 8) =>
      get<SearchResults>(`search?q=${encodeURIComponent(text.trim())}&limit=${pageSize(limit)}`),
    open: (collection: TvCollection, offset = 0, limit = 12) =>
      invoke<TvPage>("tv_open", { scope, collection, offset, limit: pageSize(limit) }),
  };
}

/** A handle survives page changes, but a new open, sign-out or reload invalidates it. */
export const tvCollection = {
  page: (handle: number, offset: number, limit = 12) =>
    invoke<TvPage>("tv_page", { handle, offset, limit: pageSize(limit) }),
  close: (handle: number) => invoke<undefined>("tv_close", { handle }),
  play: (handle: number, index = 0) => {
    tunerStore.forget();
    return invoke<undefined>("tv_play", { handle, index, action: "play" });
  },
  folder: (handle: number, action: "play" | "next" | "end") => {
    const run = () => invoke<undefined>("tv_play", { handle, index: 0, action, folder: true });
    if (action !== "play") return ownQueue(run);
    tunerStore.forget();
    return run();
  },
  enqueue: (handle: number, action: "next" | "end") =>
    ownQueue(() => invoke<undefined>("tv_play", { handle, index: 0, action })),
  /** Translate a zero-based index in page.tracks to the collection's playable index. */
  trackIndex: (page: TvPage, row: number) => Math.max(0, page.offset - page.folderCount) + row,
};

const artworkSizes = { list: 96, tile: 256, cover: 768 } as const;

export function tvArt(id: number | null | undefined, usage: keyof typeof artworkSizes = "tile") {
  return artUrl(id, artworkSizes[usage]);
}

export function tvTrackArt(track: Track | null | undefined, usage: keyof typeof artworkSizes) {
  return track ? trackArt(track, artworkSizes[usage]) : undefined;
}
