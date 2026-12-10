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
 * Downloaded folders are shown as top-level folders of their own: their parent
 * folders aren't downloaded, so breadcrumbs shouldn't offer them. These root
 * IDs only mean something to the offline source.
 */
const OFFLINE_ROOT = 1_000_000_000;

function folderOf(e: DownloadEntry, i: number, tracks: Track[]): Folder | null {
  if (!e.key.startsWith("folder:")) return null;
  return {
    rootId: OFFLINE_ROOT + i,
    path: "",
    name: e.title,
    trackCount: tracks.length,
    artworkId: e.artworkId,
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
    folders: { folder: Folder; tracks: Track[] }[];
  }> | null = null;
  const index = () =>
    (data ??= load().then(({ entries, tracks }) => {
      const byId = new Map<number, Track>();
      for (const e of entries) for (const t of tracks.get(e.key) ?? []) byId.set(t.id, t);
      const all = [...byId.values()];
      // Albums in the order they were downloaded; tracks may come from several entries.
      const albumTracks = new Map<number, Track[]>();
      for (const t of all) albumTracks.set(t.album.id, [...(albumTracks.get(t.album.id) ?? []), t]);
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
      const folderEntries = entries
        .filter((e) => e.key.startsWith("folder:"))
        .sort((a, b) => a.key.localeCompare(b.key));
      const folders = folderEntries.flatMap((e, i) => {
        const list = tracks.get(e.key) ?? [];
        const folder = folderOf(e, i, list);
        return folder && list.length ? [{ folder, tracks: list }] : [];
      });
      return {
        all,
        albums,
        albumTracks,
        artists: [...artists.values()].sort((a, b) => a.name.localeCompare(b.name)),
        folders,
      };
    }));
  const find = async (at: FolderRef) => {
    const hit = (await index()).folders.find(
      (f) => f.folder.rootId === at.rootId && f.folder.path === at.path,
    );
    if (!hit) throw new Error("This folder isn't downloaded.");
    return hit;
  };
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
    folderTracks: async (at) => (await find(at)).tracks,
    trackFolder: () => Promise.reject(new Error(NEEDS_SERVER)),
    random: async (limit = 300) => shuffle((await index()).all).slice(0, limit),
    lyrics: () => Promise.reject(new Error(NEEDS_SERVER)),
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
          folders: d.folders.map((f) => f.folder),
          tracks: [],
        } satisfies FolderListing;
      const hit = await find(at);
      return {
        folder: hit.folder,
        parents: [],
        folders: [],
        tracks: [...hit.tracks].sort(byDiscAndTrack),
      } satisfies FolderListing;
    },
  };
}

const SourceContext = createContext<LibrarySource>(serverSource);
export const SourceProvider = SourceContext.Provider;

/** The library the screens are showing. */
export const useLibrarySource = () => useContext(SourceContext);
