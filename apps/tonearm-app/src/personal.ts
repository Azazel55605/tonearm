/** Personal library tools. Keep these clients scoped to the visible library. */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { deviceSend, server, type Track } from "./bridge";
import { makePlaylistApi, type PlaylistScope, type Send } from "./playlists";

export type Subject = { kind: "track" | "album"; id: number };
export type TagTarget = Subject | { kind: "playlist"; id: string };
export type Label = { id: string; name: string };
export type PersonalTag = Label & { on: boolean };
export type Folder = Label & { playlists: string[] };
export type PersonalNote = {
  mine: boolean;
  author: string;
  published: boolean;
  text: string;
  updatedAt: number;
};
export type Chapter = { title: string; positionMs: number };
export type Bookmark = Label & { positionMs: number };
export type Passage = { id: string; a: number; b: number };
export type LyricMatch = { line: string; index: number; positionMs: number | null };
export type Hit = { track: Track; lyric: LyricMatch | null };
export type Version = {
  version: number;
  author: string | null;
  name: string;
  description: string;
  trackCount: number;
  operation: "create" | "baseline" | "edit" | "add" | "remove" | "reorder" | "sharing" | "restore";
};
export interface VersionPreview {
  version: number;
  updatedAt: number;
  name: string;
  description: string;
  entries: {
    entryId: string;
    trackId: number | null;
    title: string | null;
    artist: string | null;
  }[];
}
export type PlaylistFormat = "m3u" | "m3u8" | "xspf";
export type Exported = { name: string; text: string; skipped: number };
export interface ImportEntry {
  path: string;
  startMs: number | null;
  candidates: number[];
  more: boolean;
  status: "matched" | "missing" | "duplicate" | "ambiguous";
}
export type Review = { entries: ImportEntry[] };
export type Digest = {
  first: number;
  last: number;
  trackCount: number;
  unread: number;
  addedAt: number;
};
export interface Inbox {
  sources: { id: number; name: string }[];
  roots: number[] | null;
  entries: Digest[];
  unread: number;
  next: number | null;
  readThrough: number;
}

/** Explicit null skips a row. An omitted choice accepts only unambiguous matches. */
export function reviewedIds(review: Review, choices: ReadonlyMap<number, number | null>) {
  const ids = new Set<number>();
  review.entries.forEach((entry, index) => {
    const id = choices.has(index)
      ? choices.get(index)
      : entry.status === "duplicate"
        ? null
        : entry.status === "matched"
          ? entry.candidates[0]
          : undefined;
    if (id === undefined) throw new Error("Choose a track or skip each unresolved entry.");
    if (id !== null) ids.add(id);
  });
  if (!ids.size) throw new Error("Choose at least one track.");
  return [...ids];
}

export function personal(
  scope: PlaylistScope,
  send: Send = scope === "device" ? deviceSend : server.send,
) {
  const call = <T>(type: string, body: object = {}) =>
    send<T>("POST", "personal", { type, ...body });
  const write = (type: string, body: object) => call<null>(type, body);
  return {
    folders: () => call<Folder[]>("folders"),
    saveFolder: (name: string, id?: string) => call<Label>("saveFolder", { name, id }),
    deleteFolder: (id: string) => write("deleteFolder", { id }),
    movePlaylist: (playlist: string, folder: string | null) =>
      write("movePlaylist", { playlist, folder }),
    history: (playlist: string, before?: number) =>
      call<{ updatedAt: number; canRestore: boolean; versions: Version[]; next: number | null }>(
        "playlistHistory",
        { playlist, before },
      ),
    version: (playlist: string, version: number) =>
      call<VersionPreview>("playlistVersion", { playlist, version }),
    restore: (playlist: string, preview: VersionPreview) =>
      call<{ updatedAt: number }>("restorePlaylist", {
        playlist,
        version: preview.version,
        expectedUpdatedAt: preview.updatedAt,
      }),
    review: (format: PlaylistFormat, text: string) =>
      call<Review>("reviewImport", { format, text }),
    importPlaylist: (name: string, review: Review, choices: ReadonlyMap<number, number | null>) =>
      makePlaylistApi(send).create(name, "", reviewedIds(review, choices)),
    exportPlaylist: (playlist: string, format: PlaylistFormat) =>
      call<Exported>("exportPlaylist", { playlist, format }),
    tagged: (tag: string) =>
      call<{ tracks: number[]; albums: number[]; playlists: string[] }>("tagged", { tag }),
    tags: (item?: TagTarget) => call<PersonalTag[]>("tags", { item }),
    saveTag: (name: string, id?: string) => call<Label>("saveTag", { name, id }),
    deleteTag: (id: string) => write("deleteTag", { id }),
    mergeTags: (from: string, into: string) => write("mergeTags", { from, into }),
    tagItem: (item: TagTarget, tag: string, on: boolean) => write("tagItem", { item, tag, on }),
    notes: (item: Subject) => call<PersonalNote[]>("notes", { item }),
    saveNote: (item: Subject, text: string, published = false) =>
      write("saveNote", { item, text, published }),
    bookmarks: (track: number) => call<Bookmark[]>("bookmarks", { track }),
    saveBookmark: (track: number, positionMs: number, name: string, id?: string) =>
      call<Bookmark>("saveBookmark", { track, positionMs, name, id }),
    deleteBookmark: (id: string) => write("deleteBookmark", { id }),
    search: (query: string, offset = 0, limit = 50) =>
      call<{ items: Hit[]; next: number | null }>("search", { query, offset, limit }),
    inbox: (before?: number) => call<Inbox>("inbox", { before }),
    inboxTracks: ({ first, last }: Digest, offset = 0) =>
      call<{ tracks: Track[]; next: number | null }>("inboxTracks", { first, last, offset }),
    setSources: (roots: number[] | null) => write("setSources", { roots }),
    markRead: (through: number) => write("markRead", { through }),
    /** Omit enabled to read this installation's opt-in. */
    alerts: (enabled?: boolean) =>
      invoke<boolean>("library_alerts", { device: scope === "device", enabled }),
  };
}

export function chapters(track: number) {
  const path = `tracks/${track}/chapters`;
  return track < 0 ? invoke<Chapter[]>("local_get", { path }) : server.get<Chapter[]>(path);
}
export const passage = {
  get: () => invoke<Passage | null>("passage_get"),
  set: (track: number, range: [number, number] | null) =>
    invoke<undefined>("passage_set", { track, range }),
  listen: (receive: (value: Passage | null) => void) =>
    listen<Passage | null>("passage", (e) => receive(e.payload)),
};

function formatOf(name: string): PlaylistFormat {
  const extension = name.toLowerCase().split(".").pop();
  if (extension === "xspf" || extension === "m3u8" || extension === "m3u") return extension;
  throw new Error("Choose an M3U, M3U8 or XSPF playlist.");
}

export const playlistFiles = {
  /** Desktop file input with accept=".m3u,.m3u8,.xspf". */
  async read(file: File) {
    if (file.size > 1_500_000) throw new Error("Choose a playlist smaller than 1.5 MB.");
    const format = formatOf(file.name);
    const bytes = await file.arrayBuffer();
    let text: string;
    try {
      text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    } catch {
      if (format !== "m3u") throw new Error("Choose a UTF-8 playlist.");
      text = new TextDecoder("windows-1252").decode(bytes);
    }
    return { name: file.name, text, format };
  },
  async openAndroid() {
    const file = await invoke<{ name?: string; text?: string }>("playlist_open");
    return file.name && file.text !== undefined
      ? { name: file.name, text: file.text, format: formatOf(file.name) }
      : null;
  },
  save: (format: PlaylistFormat, { name, text }: Exported) =>
    invoke<string | null>("playlist_export", { name, format, text }),
};
