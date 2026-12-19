/** Where the library screens read from: the server, its downloads, or this device. */
import { createContext, useContext } from "react";
import {
  library,
  type Album,
  type AlbumDetail,
  type Artist,
  type ArtistDetail,
  type Folder,
  type FolderListing,
  type FolderRef,
  type LibraryApi,
  type Page,
  type Track,
} from "./bridge";
import type { DownloadEntry } from "./downloads";

/**
 * `server`: the server's library. `offline`: what was downloaded from it, while
 * it can't be reached. `device`: folders indexed on this device.
 */
export type SourceKind = "server" | "offline" | "device";

export interface LibrarySource extends LibraryApi {
  kind: SourceKind;
}

export const NEEDS_SERVER = "Needs the server";

export const serverSource: LibrarySource = { kind: "server", ...library };

const byDiscAndTrack = (a: Track, b: Track) =>
  (a.discNumber ?? 0) - (b.discNumber ?? 0) ||
  (a.trackNumber ?? 0) - (b.trackNumber ?? 0) ||
  a.title.localeCompare(b.title);

const page = <T>(items: T[], offset: number, limit: number): Page<T> => ({
  items: items.slice(offset, offset + limit),
  total: items.length,
  offset,
  limit,
});

function albumOf(tracks: Track[]): Album {
  const first = tracks[0];
  if (!first) throw new Error("An album needs tracks.");
  const years = tracks.map((t) => t.year).filter((y): y is number => y !== null);
  return {
    id: first.album.id,
    title: first.album.name,
    artist: first.albumArtist,
    year: years.length ? Math.max(...years) : null,
    trackCount: tracks.length,
    durationMs: tracks.reduce((sum, t) => sum + t.durationMs, 0),
    format: {
      codec: first.format.codec,
      sampleRate: first.format.sampleRate,
      bitDepth: first.format.bitDepth,
      lossless: first.format.lossless,
    },
    artwork:
      first.artworkId === null ? null : { id: first.artworkId, dominant: null, vibrant: null },
  };
}

function shuffle<T>(items: T[]): T[] {
  const out = [...items];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [out[i], out[j]] = [out[j] as T, out[i] as T];
  }
  return out;
}

/** What the offline library is built from: downloaded entries and their stored tracks. */
export interface OfflineData {
  /** Entries with at least one stored track, newest first. */
  entries: DownloadEntry[];
  /** Stored tracks with their full details, by entry key. */
  tracks: Map<string, Track[]>;
}

/**
 * Folders downloaded before the server said where each track is are shown as
 * top-level folders of their own, with every track inside. These root IDs only
 * mean something to the offline source.
 */
const OFFLINE_ROOT = 1_000_000_000;

function olderFolder(e: DownloadEntry, i: number, tracks: Track[]): Folder {
  return {
    rootId: OFFLINE_ROOT + i,
    path: "",
    name: e.title,
    trackCount: tracks.length,
    artworkId: e.artworkId,
  };
}

/** A downloaded track that knows its folder. */
type Placed = Track & { folder: NonNullable<Track["folder"]> };

const isPlaced = (t: Track): t is Placed => t.folder != null;

/** The path below `parent` that `path` is in: "" for the folder itself, null outside it. */
function below(path: string, parent: string): string | null {
  if (parent === "") return path;
  if (path === parent) return "";
  return path.startsWith(`${parent}/`) ? path.slice(parent.length + 1) : null;
}

/** Folder order as the server sorts it: by folder path with its trailing slash, byte by byte. */
function byFolder(a: Placed, b: Placed): number {
  const x = `${a.folder.path}/`;
  const y = `${b.folder.path}/`;
  return x < y ? -1 : x > y ? 1 : 0;
}

const byName = (a: Folder, b: Folder) =>
  a.name.toLocaleLowerCase().localeCompare(b.name.toLocaleLowerCase());

/** The library folder tree, rebuilt from where downloaded tracks are. */
function placedListing(placed: Placed[], at: FolderRef): FolderListing | null {
  const here = placed.filter(
    (t) => t.folder.rootId === at.rootId && below(t.folder.path, at.path) !== null,
  );
  const first = here[0];
  if (!first) return null;
  const rootName = first.folder.rootName;
  const parts = at.path === "" ? [] : at.path.split("/");
  const children = new Map<string, Placed[]>();
  const tracks: Track[] = [];
  for (const t of here) {
    const rest = below(t.folder.path, at.path) ?? "";
    if (rest === "") tracks.push(t);
    else {
      const name = rest.split("/")[0] ?? rest;
      const list = children.get(name);
      if (list) list.push(t);
      else children.set(name, [t]);
    }
  }
  const folderOf = (path: string, name: string, list: Placed[]): Folder => ({
    rootId: at.rootId,
    path,
    name,
    trackCount: list.length,
    artworkId: list.find((t) => t.artworkId !== null)?.artworkId ?? null,
  });
  return {
    folder: folderOf(at.path, parts.at(-1) ?? rootName, here),
    parents: parts.length
      ? [
          { rootId: at.rootId, path: "", name: rootName },
          ...parts.slice(0, -1).map((name, i) => ({
            rootId: at.rootId,
            path: parts.slice(0, i + 1).join("/"),
            name,
          })),
        ]
      : [],
    folders: [...children]
      .map(([name, list]) => folderOf(at.path ? `${at.path}/${name}` : name, name, list))
      .sort(byName),
    tracks: tracks.sort(byDiscAndTrack),
  };
}

/**
 * The library as far as downloads go: albums and artists grouped from the
 * stored tracks' details, folders as they were downloaded.
 */
export function offlineSource(load: () => Promise<OfflineData>): LibrarySource {
  let data: Promise<{
    all: Track[];
    albums: Album[];
    albumTracks: Map<number, Track[]>;
    artists: Artist[];
    placed: Placed[];
    roots: Folder[];
    older: { folder: Folder; tracks: Track[] }[];
  }> | null = null;
  const index = () =>
    (data ??= load().then(({ entries, tracks }) => {
      const byId = new Map<number, Track>();
      for (const e of entries)
        for (const t of tracks.get(e.key) ?? []) {
          const previous = byId.get(t.id);
          if (!previous || (!isPlaced(previous) && isPlaced(t))) byId.set(t.id, t);
        }
      const all = [...byId.values()];
      // Albums in the order they were downloaded; tracks may come from several entries.
      const albumTracks = new Map<number, Track[]>();
      for (const t of all) {
        const list = albumTracks.get(t.album.id);
        if (list) list.push(t);
        else albumTracks.set(t.album.id, [t]);
      }
      for (const list of albumTracks.values()) list.sort(byDiscAndTrack);
      const albums = [...albumTracks.values()].map(albumOf);
      const artists = new Map<number, Artist>();
      for (const album of albums) {
        const a = artists.get(album.artist.id) ?? {
          id: album.artist.id,
          name: album.artist.name,
          albumCount: 0,
          trackCount: 0,
          artworkId: album.artwork?.id ?? null,
        };
        a.albumCount += 1;
        a.trackCount += album.trackCount;
        artists.set(a.id, a);
      }
      // Every download with folder details goes where it is in the library.
      const placed = all.filter(isPlaced);
      const rootNames = new Map(placed.map((t) => [t.folder.rootId, t.folder.rootName]));
      const roots = [...rootNames]
        .map(([rootId, name]) => placedListing(placed, { rootId, path: "", name })?.folder)
        .filter((f): f is Folder => !!f)
        .sort(byName);
      // Older folder downloads stay as they were downloaded.
      const older = entries
        .filter((e) => e.key.startsWith("folder:"))
        .sort((a, b) => a.key.localeCompare(b.key))
        .flatMap((e, i) => {
          const list = (tracks.get(e.key) ?? []).filter((t) => !byId.get(t.id)?.folder);
          return list.length ? [{ folder: olderFolder(e, i, list), tracks: list }] : [];
        });
      return {
        all,
        albums,
        albumTracks,
        artists: [...artists.values()].sort((a, b) => a.name.localeCompare(b.name)),
        placed,
        roots,
        older,
      };
    }));
  const notDownloaded = () => new Error("This folder isn't downloaded.");
  const older = async (at: FolderRef) =>
    (await index()).older.find((f) => f.folder.rootId === at.rootId && at.path === "");
  const sorted = (albums: Album[], sort: string) => {
    const list = [...albums];
    if (sort === "title") list.sort((a, b) => a.title.localeCompare(b.title));
    else if (sort === "artist")
      list.sort(
        (a, b) => a.artist.name.localeCompare(b.artist.name) || (a.year ?? 0) - (b.year ?? 0),
      );
    else if (sort === "year") list.sort((a, b) => (b.year ?? 0) - (a.year ?? 0));
    return list;
  };
  const artistAlbums = (albums: Album[], id: number) => albums.filter((a) => a.artist.id === id);
  return {
    kind: "offline",
    albums: async (sort = "added", offset = 0, limit = 200) =>
      page(sorted((await index()).albums, sort), offset, limit),
    album: async (id) => {
      const d = await index();
      const tracks = d.albumTracks.get(id);
      if (!tracks) throw new Error("This album isn't downloaded.");
      return { ...albumOf(tracks), tracks } satisfies AlbumDetail;
    },
    artists: async (offset = 0, limit = 500) => page((await index()).artists, offset, limit),
    artist: async (id) => {
      const d = await index();
      const artist = d.artists.find((a) => a.id === id);
      if (!artist) throw new Error("Nothing by this artist is downloaded.");
      return { ...artist, albums: artistAlbums(d.albums, id) } satisfies ArtistDetail;
    },
    artistTracks: async (id) => {
      const d = await index();
      return artistAlbums(d.albums, id).flatMap((a) => d.albumTracks.get(a.id) ?? []);
    },
    folderTracks: async (at) => {
      const hit = await older(at);
      if (hit) return hit.tracks;
      const list = (await index()).placed.filter(
        (t) => t.folder.rootId === at.rootId && below(t.folder.path, at.path) !== null,
      );
      if (!list.length) throw notDownloaded();
      // Folder by folder, then albums and track order inside each.
      return list.sort(
        (a, b) =>
          byFolder(a, b) || a.album.name.localeCompare(b.album.name) || byDiscAndTrack(a, b),
      );
    },
    trackFolder: async (id) => {
      const folder = (await index()).placed.find((t) => t.id === id)?.folder;
      if (!folder) throw new Error(NEEDS_SERVER);
      return {
        rootId: folder.rootId,
        path: folder.path,
        name: folder.path.split("/").at(-1) || folder.rootName,
      };
    },
    random: async (limit = 300) => shuffle((await index()).all).slice(0, limit),
    lyrics: library.lyrics,
    search: async (q) => {
      const d = await index();
      const needle = q.trim().toLocaleLowerCase();
      const has = (s: string) => s.toLocaleLowerCase().includes(needle);
      return {
        artists: d.artists.filter((a) => has(a.name)),
        albums: d.albums.filter((a) => has(a.title) || has(a.artist.name)),
        tracks: d.all.filter((t) => has(t.title) || has(t.artist.name) || has(t.album.name)),
      };
    },
    folders: async (at) => {
      const d = await index();
      if (!at)
        return {
          folder: null,
          parents: [],
          folders: [...d.roots, ...d.older.map((f) => f.folder)],
          tracks: [],
        } satisfies FolderListing;
      const hit = await older(at);
      if (hit)
        return {
          folder: hit.folder,
          parents: [],
          folders: [],
          tracks: [...hit.tracks].sort(byDiscAndTrack),
        } satisfies FolderListing;
      const listing = placedListing(d.placed, at);
      if (!listing) throw notDownloaded();
      return listing;
    },
  };
}

const SourceContext = createContext<LibrarySource>(serverSource);
export const SourceProvider = SourceContext.Provider;

/** The library the screens are showing. */
export const useLibrarySource = () => useContext(SourceContext);
