/** Signed-in browser API. No admin client, bearer token or kiosk key is used. */
import type { TabReport, Poll } from "./connect";
import type {
  MapQuery,
  MusicMap,
  UniverseQuery,
  MusicUniverse,
  Lyrics,
  Protocol,
  ReceiverStatus,
  SignalPath,
} from "@tonearm/design";
import type {
  Album,
  Artist,
  ArtistDetail,
  FolderListing,
  LibraryStats,
  Page,
  Track as LibraryTrack,
} from "../api";

const ROOT = "/api/v1/player";
type Fetch = typeof fetch;
export interface Session {
  user: { id: number; username: string; displayName: string | null };
  /** Public identifier for rejecting requests from a tab whose login changed. */
  context: string;
  audio: { flac: boolean; mp3: boolean };
}
export type Format = "original" | "flac" | "mp3";
export interface Track extends Omit<LibraryTrack, "path" | "format"> {
  startMs: number;
  endMs: number | null;
  albumArtist: Track["artist"];
  composer: string | null;
  folder: { rootId: number; rootName: string; path: string };
  fileSize: number;
  fileDigest?: string;
  year: number | null;
  genre: string | null;
  hasLyrics: boolean;
  format: LibraryTrack["format"] & { bitrateKbps: number | null };
}
export type { Album, Artist };
export type AlbumDetail = Album & { tracks: Track[] };
export interface PlaylistSummary {
  id: string;
  name: string;
  description: string;
  trackCount: number;
  durationMs: number;
  artworkIds: number[];
  updatedAt: number;
  role: "owner" | "editor" | "viewer";
  ownerName: string;
  memberCount: number;
}
export interface Playlist extends PlaylistSummary {
  entries: { entryId: string; trackId: number; track: Track | null }[];
}
export interface Member {
  userId: number;
  username: string;
  name: string;
  role: PlaylistSummary["role"];
}
export type Remote = { kind: "connect"; id: string } | { kind: "receiver"; id: number };
export interface Outputs {
  players: {
    id: string;
    name: string;
    mine: boolean;
    here: boolean;
    state: RemoteState["state"];
    current: number | null;
    output: string;
  }[];
  receivers: {
    id: number;
    name: string;
    protocol: Protocol;
    status: ReceiverStatus;
    active: boolean;
  }[];
}
export type Repeat = "off" | "one" | "all";
export interface RemoteState {
  sessionId: string;
  revision: number;
  queue: number[];
  index: number;
  positionMs: number;
  state: "playing" | "paused" | "stopped";
  volume: number | null;
  muted?: boolean;
  shuffle: boolean;
  repeat: Repeat;
  error: string | null;
  connect?: { output: string; signalPath?: SignalPath | null };
}
export type Command =
  | { type: "play" | "pause" | "stop" | "previous" | "next" | "clearUpcoming" }
  | { type: "load"; ids: number[]; index: number }
  | { type: "insert"; ids: number[]; next: boolean }
  | { type: "jump" | "remove"; index: number }
  | { type: "move"; from: number; to: number }
  | { type: "seek"; positionMs: number }
  | { type: "shuffle"; enabled: boolean }
  | { type: "repeat"; mode: Repeat }
  | { type: "volume"; level: number }
  | { type: "mute"; muted: boolean };

export class PlayerError extends Error {
  constructor(
    public status: number,
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

async function request<T>(
  send: Fetch,
  context: string,
  path: string,
  method = "GET",
  body?: unknown,
  options: Pick<RequestInit, "signal" | "keepalive"> = {},
): Promise<T> {
  const headers: Record<string, string> = { "X-Tonearm-Player": context };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const res = await send(ROOT + path, {
    ...options,
    method,
    headers,
    credentials: "same-origin",
    cache: "no-store",
    redirect: "error",
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  }).catch((e: unknown) => {
    // Browsers word a lost connection for developers ("Failed to fetch").
    if (e instanceof TypeError)
      throw new TypeError("Can't reach the server. Check the connection and try again.", {
        cause: e,
      });
    throw e;
  });
  if (!res.ok) {
    const failure = await res.json().catch(() => null);
    throw new PlayerError(
      res.status,
      failure?.error?.code ?? "request",
      failure?.error?.message ?? `The server answered with status ${res.status}.`,
    );
  }
  return res.status === 204 ? (null as T) : res.json();
}

export const signIn = (username: string, password: string, send: Fetch = fetch) =>
  request<Session>(send, "1", "/login", "POST", { username, password });
export async function restoreSession(send: Fetch = fetch) {
  try {
    return await request<Session>(send, "1", "/session");
  } catch (e) {
    if (e instanceof PlayerError && e.status === 401) return null;
    throw e;
  }
}

function query(data: Record<string, string | number | boolean | undefined>) {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(data)) if (v !== undefined) q.set(k, String(v));
  return q.size ? "?" + q.toString() : "";
}
const list = (id: string) => "/playlists/" + encodeURIComponent(id);
const remote = (t: Remote) =>
  t.kind === "connect"
    ? "/connect/players/" + encodeURIComponent(t.id)
    : `/cast/devices/${t.id}/session`;
type Paging = { offset?: number; limit?: number };
export function playerApi(session: Session, onExpired: () => void, send: Fetch = fetch) {
  const { context } = session;
  const tab = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
  const endpoint = "/connect/tabs/" + tab;
  async function call<T>(
    path: string,
    method = "GET",
    body?: unknown,
    options?: Pick<RequestInit, "signal" | "keepalive">,
  ): Promise<T> {
    try {
      return await request<T>(send, context, path, method, body, options);
    } catch (e) {
      if (e instanceof PlayerError && e.status === 401) onExpired();
      throw e;
    }
  }
  return {
    session,
    logout: () => call<null>("/logout", "POST"),
    art: (id: number | undefined | null, size = 256) =>
      id == null ? undefined : ROOT + "/artwork/" + id + query({ size, context }),
    audio: (id: number, format: Format) =>
      ROOT + `/tracks/${id}/audio` + query({ format, context }),
    library: {
      stats: () => call<LibraryStats>("/library/stats"),
      musicMap: (query: MapQuery = {}) => call<MusicMap>("/discovery/map", "POST", query),
      universe: (query: UniverseQuery = {}) =>
        call<MusicUniverse>("/discovery/universe", "POST", query),
      albums: (
        options: Paging & { artistId?: number; sort?: "title" | "artist" | "year" | "added" } = {},
      ) => call<Page<Album>>("/albums" + query(options)),
      album: (id: number) => call<AlbumDetail>("/albums/" + id),
      artists: (page: Paging = {}) => call<Page<Artist>>("/artists" + query(page)),
      artist: (id: number) => call<ArtistDetail>("/artists/" + id),
      artistTracks: (id: number) => call<Track[]>(`/artists/${id}/tracks`),
      tracks: (page: Paging = {}) => call<Page<Track>>("/tracks" + query(page)),
      track: (id: number) => call<Track>("/tracks/" + id),
      lyrics: (id: number) => call<Lyrics & { synced: boolean }>(`/tracks/${id}/lyrics`),
      folders: (root?: number, path?: string) =>
        call<Omit<FolderListing, "tracks"> & { tracks: Track[] }>(
          "/library/folders" + query({ root, path }),
        ),
      folderTracks: (root: number, path = "", offset = 0, playback = true) =>
        call<Track[]>(
          "/library/folders/tracks" +
            query({ root, path, offset, playback: playback || undefined }),
        ),
      search: (q: string, limit = 20) =>
        call<{ artists: Artist[]; albums: Album[]; tracks: Track[] }>(
          "/search" + query({ q, limit }),
        ),
    },
    playlists: {
      list: () => call<PlaylistSummary[]>("/playlists"),
      get: (id: string) => call<Playlist>(list(id)),
      create: (name: string, description = "", trackIds: number[] = []) =>
        call<Playlist>("/playlists", "POST", { name, description, trackIds }),
      edit: (p: PlaylistSummary, patch: { name?: string; description?: string }) =>
        call<Playlist>(list(p.id), "PATCH", { ...patch, expectedUpdatedAt: p.updatedAt }),
      add: (p: PlaylistSummary, trackIds: number[]) =>
        call<{ playlist: Playlist; added: number; skipped: number }>(
          list(p.id) + "/tracks",
          "POST",
          { trackIds, expectedUpdatedAt: p.updatedAt },
        ),
      remove: (p: PlaylistSummary, entryIds: string[]) =>
        call<Playlist>(list(p.id) + "/tracks/remove", "POST", {
          entryIds,
          expectedUpdatedAt: p.updatedAt,
        }),
      reorder: (p: PlaylistSummary, entryIds: string[]) =>
        call<Playlist>(list(p.id) + "/order", "PUT", { entryIds, expectedUpdatedAt: p.updatedAt }),
      delete: (id: string) => call<null>(list(id), "DELETE"),
      members: (id: string) => call<Member[]>(list(id) + "/members"),
      share: (id: string, username: string, role: "viewer" | "editor") =>
        call<Member[]>(list(id) + "/members", "PUT", { username, role }),
      unshare: (id: string, user: number) => call<null>(list(id) + "/members/" + user, "DELETE"),
    },
    tab: {
      id: tab,
      report: (body: TabReport, signal: AbortSignal) =>
        call<Poll>(endpoint, "POST", body, { signal }),
      withdraw: () => call<null>(endpoint, "DELETE", undefined, { keepalive: true }),
    },
    outputs: {
      list: async () => {
        const data = await call<Outputs>("/outputs" + query({ tab }));
        return { ...data, players: data.players.filter((p) => !p.here) };
      },
      state: (target: Remote) => call<RemoteState>(remote(target)),
      command: (target: Remote, previous: RemoteState, command: Command, pauseHistory = false) => {
        const { sessionId, revision } = previous;
        const control = { sessionId, revision, command, pauseHistory };
        return call<RemoteState>(remote(target), "POST", control);
      },
      /** Up to 200 IDs. A deleted or inaccessible track is absent. */
      tracks: (ids: number[]) =>
        ids.length
          ? call<Track[]>("/cast/queue/tracks" + query({ ids: ids.join(",") }))
          : Promise.resolve([]),
    },
    report: (body: {
      device: string;
      trackId: number;
      positionMs: number;
      state: RemoteState["state"];
      signalPath: string;
      format: Format;
    }) =>
      call<{ command: "pause" | "stop" | null }>("/playback", "POST", {
        ...body,
        app: "Tonearm Web",
        output: "Browser audio",
      }),
  };
}
export type PlayerApi = ReturnType<typeof playerApi>;
