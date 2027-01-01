import type {
  ArtistReference,
  OriginEdit,
  OriginLookup,
  OriginPreview,
  MapQuery,
  MusicMap,
  CreditedPerson,
  PersonDetails,
  SendspinDirectory,
  SendspinAction,
  KioskCode,
  StreamSession,
  Protocol,
  Receiver,
  SavedReceiver,
  CastDisplay,
  CastTransition,
  Crossfade,
  Normalization,
  PlaybackSample,
  RoomAction,
  LightingStatus,
  FoundLight,
  GoveeLight,
} from "@tonearm/design";
import { integrationsApi } from "./integrations";
import { musicCardsApi } from "./musicCards";
import { managementApi, type FolderSettings } from "./management";
/** Typed client for the Tonearm server API (`/api/v1`). The browser sends the
 * session cookie set at login, so no token handling is needed here. */

export type Role = "admin" | "user";
export type Scope = "read" | "stream" | "scan" | "admin";

export interface PersonMatch extends PersonDetails {
  enabled: boolean;
  candidates: ArtistReference[];
}
export type PersonDecision =
  { action: "lookup" | "reset" | "ignore" } | { action: "select"; artistId: string };
export interface PeoplePage {
  items: (CreditedPerson & { trackCount: number })[];
  total: number;
  offset: number;
  limit: number;
}

export interface OriginStatus {
  musicBrainz: boolean;
  afterScans: boolean;
  generation: number;
  state: "idle" | "running" | "done" | "stopped";
  total: number;
  pending: number;
  placed: number;
  review: number;
  failed: number;
  skipped: number;
  retryAt: number;
  message: string | null;
}

export type OriginAction =
  { action: "start" | "stop" } | { action: "afterScans"; enabled: boolean };

export interface OnlineSources {
  musicBrainz: boolean;
  coverArt: boolean;
  lrclib: boolean;
}

export type AcoustidMode = "missing" | "manual";
export interface AcoustidOptions {
  enabled: boolean;
  mode: AcoustidMode;
  applicationKey?: string;
  userKey?: string;
  forgetKeys?: boolean;
}

export interface RecordingMatch {
  trackId: number;
  title: string;
  artist: string;
  album: string;
  durationMs: number;
  taggedId: string | null;
  hasFingerprint: boolean;
  taggedRecording: string | null;
  enabled: boolean;
  status:
    | "unindexed"
    | "queued"
    | "pending"
    | "matched"
    | "selected"
    | "missing"
    | "retry"
    | "ignored"
    | "review"
    | "failed";
  source: "taggedId" | "taggedFingerprint" | "generated" | null;
  recordingId: string | null;
  candidates: {
    recordingId: string;
    acoustidId: string;
    title: string;
    artist: string;
    score: number;
    duration: number | null;
  }[];
}

export interface AcoustidSummary {
  enabled: boolean;
  mode: AcoustidMode;
  hasApplicationKey: boolean;
  hasUserKey: boolean;
  message: string | null;
  tagged: number;
  fingerprints: number;
  unindexed: number;
  pending: number;
  matched: number;
  missing: number;
  failed: number;
  reviewCount: number;
  review: RecordingMatch[];
}

export type RecordingDecision =
  { action: "lookup" | "ignore" } | { action: "select"; recordingId: string };

export interface AlbumMatch {
  albumId: number;
  artist: string;
  title: string;
  status: "pending" | "matched" | "selected" | "review" | "ignored" | "missing" | "retry";
  releaseId: string | null;
  coverSource: string | null;
  candidates: {
    id: string;
    title: string;
    artist: string;
    date: string | null;
    country: string | null;
    format: string | null;
    note: string | null;
    tracks: number | null;
  }[];
}
export type MatchAction = { action: "select"; releaseId: string } | { action: "retry" | "ignore" };
export interface EnrichmentSummary {
  settings: OnlineSources;
  pending: number;
  matched: number;
  covers: number;
  lyrics: number;
  reviewCount: number;
  review: AlbumMatch[];
}

export type Provider =
  "tunein" | "tidal" | "ytmusic" | "sunshine" | "orf" | "ard" | "archive" | "ambient" | "podcasts";
export type TidalQuality = "high" | "lossless" | "max";
export type YouTubeQuality = "normal" | "high";
export interface ProviderStatus {
  provider: Provider;
  enabled: boolean;
  configured: boolean;
  access: "off" | "login" | "catalog" | "playback";
  linked: boolean;
  username: string | null;
  quality: TidalQuality | YouTubeQuality | null;
  collections: string[];
  capabilities?: string[];
}
export interface DeviceLogin {
  loginId: string;
  userCode: string;
  verificationUri: string;
  verificationUriComplete: string | null;
  expiresAt: number;
  interval: number;
}
export interface ProviderItem {
  provider: Provider;
  kind: "station" | "category" | "track" | "artist" | "album" | "playlist";
  id: string;
  title: string;
  subtitle: string | null;
  publishedAt?: number;
  durationMs: number | null;
  artwork: string | null;
  live: boolean;
  stream: string | null;
  /** Stations: the qualities on offer. Internet Archive: the recording's encodings. */
  formats?: string[];
  /** Internet Archive attribution. */
  source?: { url: string; rights: string | null; license: string | null };
}
export type ProviderQuery =
  { q: string; cursor?: string } | { kind: string; id?: string; cursor?: string; format?: string };
export interface ProviderPage {
  items: ProviderItem[];
  next: string | null;
}

interface CastSession {
  transition?: CastTransition;
  loadId?: number;
  repeat: "off" | "all" | "one";
  sessionId: string;
  revision: number;
  state: string;
  queue: number[];
}
export interface User {
  id: number;
  username: string;
  /** Shown instead of the username when set. */
  displayName: string | null;
  role: Role;
  createdAt: number;
}

/** A user as the admin list shows them. */
export interface UserSummary extends User {
  lastSeenAt: number | null;
  sessions: number;
  tokens: number;
}

export interface Me extends User {
  scopes: Scope[];
}

export interface Page<T> {
  items: T[];
  total: number;
  offset: number;
  limit: number;
}

export interface Artwork {
  id: number;
  width: number;
  height: number;
  dominant: string | null;
  vibrant: string | null;
  url: string;
}

export interface Album {
  id: number;
  title: string;
  artist: { id: number; name: string };
  year: number | null;
  trackCount: number;
  durationMs: number;
  format: {
    codec: string;
    sampleRate: number | null;
    bitDepth: number | null;
    lossless: boolean;
  } | null;
  artwork: Artwork | null;
  addedAt: number;
}

export interface LibraryStats {
  artists: number;
  albums: number;
  tracks: number;
  durationMs: number;
  sizeBytes: number;
  filesWithErrors: number;
}

export interface LibraryExclude {
  id: number;
  rootId: number;
  path: string;
  createdAt: number;
}

export interface LibraryRoot {
  id: number;
  path: string;
  available: boolean;
  trackCount: number;
  createdAt: number;
  excludes: LibraryExclude[];
}

export interface Track {
  id: number;
  title: string;
  artist: { id: number; name: string };
  album: { id: number; name: string };
  trackNumber: number | null;
  discNumber: number | null;
  durationMs: number;
  format: {
    codec: string;
    sampleRate: number | null;
    bitDepth: number | null;
    channels: number | null;
    lossless: boolean;
  };
  fileName: string;
  artworkId?: number | null;
  /** Only shown to admins. */
  path: string | null;
}

export interface FolderRef {
  rootId: number;
  path: string;
  name: string;
}

export interface Folder extends FolderRef {
  /** Only configured folders have these. */
  settings?: FolderSettings;
  trackCount: number;
  /** A cover from the music inside. */
  artworkId: number | null;
}

export interface Artist {
  id: number;
  name: string;
  albumCount: number;
  trackCount: number;
  artworkId: number | null;
}

/** An album with its tracks; the server sends the album's fields at the top level. */
export interface AlbumDetail extends Album {
  tracks: Track[];
}

export interface ArtistDetail extends Artist {
  albums: Album[];
}

/** A listener, as the server's Now streaming list reports it. */
export type StreamSessionDto = StreamSession & { signalPath: string | null };

export interface FolderListing {
  folder: Folder | null;
  parents: FolderRef[];
  folders: Folder[];
  tracks: Track[];
}

export interface ServerDirListing {
  path: string;
  parent: string | null;
  dirs: { name: string; path: string }[];
  truncated: boolean;
}

export type ScanStatus = "running" | "completed" | "failed" | "cancelled";

export interface ScanJob {
  id: number;
  status: ScanStatus;
  fullRescan: boolean;
  startedAt: number;
  finishedAt: number | null;
  filesFound: number;
  filesDone: number;
  added: number;
  updated: number;
  removed: number;
  errors: number;
  message: string | null;
}

export interface ScanProgress {
  jobId: number;
  status: ScanStatus;
  phase: "walking" | "reading" | "cleaning" | "done";
  filesFound: number;
  filesToRead: number;
  filesDone: number;
  added: number;
  updated: number;
  removed: number;
  errors: number;
  message: string | null;
}

export interface ApiToken {
  id: number;
  name: string;
  scopes: Scope[];
  createdAt: number;
  lastUsedAt: number | null;
  expiresAt: number | null;
}

export interface CreatedApiToken extends ApiToken {
  secret: string;
}

/** An error the server explained. `message` is written for people. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

type Fetch = typeof fetch;

export function createApi(fetchImpl: Fetch = (...a) => fetch(...a)) {
  async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
    let res: Response;
    try {
      res = await fetchImpl(`/api/v1${path}`, {
        method,
        credentials: "same-origin",
        headers: body === undefined ? {} : { "content-type": "application/json" },
        body: body === undefined ? null : JSON.stringify(body),
      });
    } catch {
      throw new ApiError(0, "network", "Can't reach the server. Check that it is running.");
    }
    if (res.status === 204) return undefined as T;
    const text = await res.text();
    let json: unknown = null;
    try {
      json = text ? JSON.parse(text) : null;
    } catch {
      // Not JSON; handled below.
    }
    if (!res.ok) {
      const err = (json as { error?: { code?: string; message?: string } } | null)?.error;
      throw new ApiError(
        res.status,
        err?.code ?? "unknown",
        err?.message ?? `The server answered with status ${res.status}.`,
      );
    }
    return json as T;
  }

  return {
    ...managementApi(request),
    musicMap: (query: MapQuery = {}) => request<MusicMap>("POST", "/discovery/map", query),
    originStatus: () => request<OriginStatus>("GET", "/discovery/origin/placement"),
    controlOrigins: (action: OriginAction) =>
      request<OriginStatus>("POST", "/discovery/origin/placement", action),
    lookupOrigin: (query: OriginLookup) =>
      request<OriginPreview>("POST", "/discovery/origin/lookup", query),
    setOrigin: (edit: OriginEdit) => request<undefined>("PUT", "/discovery/origin", edit),
    ...integrationsApi(request),
    ...musicCardsApi(request),
    providers: () => request<ProviderStatus[]>("GET", "/providers"),
    enableProvider: (id: Provider, enabled: boolean) =>
      request<undefined>("PUT", `/providers/${id}`, { enabled }),
    providerAccount: (
      id: Provider,
      data: { username: string } | { quality: TidalQuality | YouTubeQuality },
    ) => request<undefined>("PUT", `/providers/${id}/account`, data),
    linkYouTube: (data: { cookie: string } | { importAndRemove: true }) =>
      request<undefined>("POST", "/providers/ytmusic/login", data),
    async testYouTube(signal: AbortSignal) {
      // Check real media bytes for Kevin MacLeod's CC BY test track.
      const res = await fetchImpl("/api/v1/providers/ytmusic/stream/NPdgPZ0u3zQ", {
        method: "GET",
        credentials: "same-origin",
        headers: { Range: "bytes=0-4095" },
        signal,
      });
      if (!res.ok) {
        const detail = (await res.json().catch(() => null)) as {
          error?: { message?: string };
        } | null;
        throw new ApiError(
          res.status,
          "playback",
          detail?.error?.message ?? "Playback test failed.",
        );
      }
      if (res.status !== 206 || res.headers.get("content-type") !== "audio/mp4") {
        await res.body?.cancel();
        throw new ApiError(
          res.status,
          "format",
          "YouTube Music didn't return a seekable AAC stream.",
        );
      }
      const bytes = new Uint8Array(await res.arrayBuffer());
      if (bytes.length < 12 || String.fromCharCode(...bytes.slice(4, 8)) !== "ftyp") {
        throw new ApiError(res.status, "format", "Couldn't read the YouTube Music audio.");
      }
      return {
        kbps: Number(res.headers.get("x-tonearm-bitrate")),
        rate: Number(res.headers.get("x-tonearm-sample-rate")),
      };
    },
    disconnectProvider: (id: Provider) => request<undefined>("DELETE", `/providers/${id}/account`),
    startTidal: () => request<DeviceLogin>("POST", "/providers/tidal/login"),
    tidalLogin: () =>
      request<{ linked: boolean; pending: DeviceLogin | null }>("GET", "/providers/tidal/login"),
    cancelTidal: (loginId: string) =>
      request<undefined>("DELETE", `/providers/tidal/login/${encodeURIComponent(loginId)}`),
    pollTidal: () =>
      request<{ linked: boolean; retryAfter: number }>("POST", "/providers/tidal/login/poll"),
    providerItems: (id: Provider, query: ProviderQuery) =>
      request<ProviderPage>(
        "GET",
        `/providers/${id}/${"q" in query ? "search" : "browse"}?${new URLSearchParams(query)}`,
      ),
    updateRoom: (id: number, action: RoomAction) =>
      request<SavedReceiver>("POST", `/cast/devices/${id}/room`, action),
    checkCast: (id: number) => request<SavedReceiver>("POST", `/cast/devices/${id}/check`, {}),
    castSearch: (q: string) =>
      request<{
        tracks: { id: number; title: string; artist: { name: string } }[];
        albums?: Album[];
      }>("GET", `/search?q=${encodeURIComponent(q)}`),
    castSession: (id: number) => request<CastSession>("GET", `/cast/devices/${id}/session`),
    castTest: async (id: number, session: CastSession, track?: number) => {
      if (track !== undefined && session.repeat !== "off") {
        session = await request<CastSession>("POST", `/cast/devices/${id}/session`, {
          sessionId: session.sessionId,
          revision: session.revision,
          command: { type: "repeat", mode: "off" },
        });
      }
      return request<CastSession>("POST", `/cast/devices/${id}/session`, {
        sessionId: session.sessionId,
        revision: session.revision,
        pauseHistory: true,
        command: track === undefined ? { type: "stop" } : { type: "load", ids: [track], index: 0 },
      });
    },
    castDevices: () => request<SavedReceiver[]>("GET", "/cast/devices"),
    sendspin: {
      list: () => request<SendspinDirectory>("GET", "/sendspin"),
      code: () => request<KioskCode>("POST", "/sendspin", { type: "code" }),
      change: (action: SendspinAction) =>
        request<Record<string, never>>("POST", "/sendspin", action),
      group: (id: string) =>
        request<{ volume: number; muted: boolean; revision: number; sessionId: string }>(
          "GET",
          "/connect/players/" + encodeURIComponent(id),
        ),
      control: (
        id: string,
        sessionId: string,
        command: { type: "volume"; level: number } | { type: "mute"; muted: boolean },
      ) =>
        request<{ volume: number; muted: boolean }>(
          "POST",
          "/connect/players/" + encodeURIComponent(id),
          { sessionId, action: { type: "transport", control: { command } } },
        ),
    },
    lighting: {
      get: () => request<LightingStatus>("GET", "/lighting"),
      save: (lights: GoveeLight[]) => request<LightingStatus>("PUT", "/lighting", lights),
      discover: () => request<FoundLight[]>("POST", "/lighting/discover"),
    },
    scanCast: () => request<Receiver[]>("POST", "/cast/discover", {}),
    addCastDevice: (protocol: Protocol, address: string, name?: string) =>
      request<SavedReceiver>("POST", "/cast/devices", { protocol, address, name }),
    setCastDisplay: (id: number, display: CastDisplay) =>
      request<SavedReceiver>("PUT", `/cast/devices/${id}/display`, display),
    castCrossfade: (id: number) => request<Crossfade>("GET", `/cast/devices/${id}/crossfade`),
    setCastCrossfade: (id: number, settings: Crossfade) =>
      request<Crossfade>("PUT", `/cast/devices/${id}/crossfade`, settings),
    castNormalization: (id: number) =>
      request<Normalization>("GET", `/cast/devices/${id}/normalization`),
    setCastNormalization: (id: number, settings: Normalization) =>
      request<Normalization>("PUT", `/cast/devices/${id}/normalization`, settings),
    removeCastDevice: (id: number) => request<undefined>("DELETE", `/cast/devices/${id}`),
    setupStatus: () => request<{ needed: boolean }>("GET", "/setup"),
    setup: (username: string, password: string) =>
      request<{ token: string; user: Me }>("POST", "/setup", { username, password }),
    login: (username: string, password: string) =>
      request<{ token: string; user: Me }>("POST", "/auth/login", { username, password }),
    logout: () => request<undefined>("POST", "/auth/logout"),
    me: () => request<Me>("GET", "/auth/me"),
    changePassword: (currentPassword: string, newPassword: string) =>
      request<undefined>("PUT", "/auth/password", { currentPassword, newPassword }),
    tokens: () => request<ApiToken[]>("GET", "/auth/tokens"),
    createToken: (name: string, scopes: Scope[], expiresInDays?: number) =>
      request<CreatedApiToken>("POST", "/auth/tokens", { name, scopes, expiresInDays }),
    deleteToken: (id: number) => request<undefined>("DELETE", `/auth/tokens/${id}`),

    users: () => request<UserSummary[]>("GET", "/users"),
    signOutUser: (id: number) => request<undefined>("POST", `/users/${id}/sign-out`),
    createUser: (username: string, password: string, role: Role) =>
      request<User>("POST", "/users", { username, password, role }),
    updateUser: (
      id: number,
      change: { role?: Role; password?: string; username?: string; displayName?: string },
    ) => request<User>("PATCH", `/users/${id}`, change),
    deleteUser: (id: number) => request<undefined>("DELETE", `/users/${id}`),

    enrichment: () => request<EnrichmentSummary>("GET", "/library/enrichment"),
    acoustid: () => request<AcoustidSummary>("GET", "/library/acoustid"),
    setAcoustid: (options: AcoustidOptions) =>
      request<AcoustidSummary>("PUT", "/library/acoustid", options),
    recording: (id: number) => request<RecordingMatch>("GET", `/tracks/${id}/acoustid`),
    setRecording: (id: number, decision: RecordingDecision) =>
      request<RecordingMatch>("PUT", `/tracks/${id}/acoustid`, decision),
    setEnrichment: (settings: OnlineSources) =>
      request<EnrichmentSummary>("PUT", "/library/enrichment", settings),
    people: ({
      q = "",
      review = false,
      offset = 0,
      limit = 100,
    }: { q?: string; review?: boolean; offset?: number; limit?: number } = {}) => {
      const query = new URLSearchParams({
        q,
        review: String(review),
        offset: String(offset),
        limit: String(limit),
      });
      return request<PeoplePage>("GET", `/library/people?${query}`);
    },
    personMatch: (id: string) =>
      request<PersonMatch>("GET", `/people/${encodeURIComponent(id)}/match`),
    setPersonMatch: (id: string, decision: PersonDecision) =>
      request<PersonMatch>("PUT", `/people/${encodeURIComponent(id)}/match`, decision),
    albumMatch: (id: number) => request<AlbumMatch>("GET", `/albums/${id}/enrichment`),
    setAlbumMatch: (id: number, decision: MatchAction) =>
      request<AlbumMatch>("PUT", `/albums/${id}/enrichment`, decision),
    stats: () => request<LibraryStats>("GET", "/library/stats"),
    roots: () => request<LibraryRoot[]>("GET", "/library/roots"),
    addRoot: (path: string) => request<LibraryRoot>("POST", "/library/roots", { path }),
    deleteRoot: (id: number) => request<undefined>("DELETE", `/library/roots/${id}`),
    addExclude: (rootId: number, path: string) =>
      request<LibraryExclude>("POST", `/library/roots/${rootId}/excludes`, { path }),
    deleteExclude: (id: number) => request<undefined>("DELETE", `/library/excludes/${id}`),
    folders: (at?: { rootId: number; path: string }) =>
      request<FolderListing>(
        "GET",
        at
          ? `/library/folders?${new URLSearchParams({ root: String(at.rootId), path: at.path }).toString()}`
          : "/library/folders",
      ),
    serverFolders: (path?: string) =>
      request<ServerDirListing>(
        "GET",
        path ? `/server/folders?${new URLSearchParams({ path }).toString()}` : "/server/folders",
      ),
    albums: (sort: "title" | "artist" | "year" | "added", offset = 0, limit = 100) =>
      request<Page<Album>>("GET", `/albums?sort=${sort}&offset=${offset}&limit=${limit}`),
    artists: (offset = 0, limit = 500) =>
      request<Page<Artist>>("GET", `/artists?offset=${offset}&limit=${limit}`),
    artist: (id: number) => request<ArtistDetail>("GET", `/artists/${id}`),
    album: (id: number) => request<AlbumDetail>("GET", `/albums/${id}`),
    streams: () => request<StreamSessionDto[]>("GET", "/streams"),
    /** The newest measurements of every session; filter by `sample.session`. */
    diagnostics: () => request<PlaybackSample[]>("GET", "/diagnostics"),
    markDiagnostics: (session: string) =>
      request<PlaybackSample>("POST", "/diagnostics/mark", { session }),
    streamCommand: (id: string, command: "pause" | "stop") =>
      request<undefined>("POST", `/streams/${encodeURIComponent(id)}/command`, { command }),

    scans: () => request<ScanJob[]>("GET", "/scans"),
    /** Everything, or one folder and what is below it. */
    startScan: (full = false, at?: { rootId: number; path: string }) =>
      request<ScanJob>("POST", "/scans", { full, ...(at && { root: at.rootId, path: at.path }) }),
    scan: (id: number) => request<ScanJob>("GET", `/scans/${id}`),
    cancelScan: () => request<undefined>("POST", "/scans/cancel"),
  };
}

export type Api = ReturnType<typeof createApi>;

/** Cover URL for an artwork id, through the session cookie. */
export function artworkUrl(id: number | null | undefined, size = 256): string | undefined {
  return id == null ? undefined : `/api/v1/artwork/${id}?size=${size}`;
}
export const api = createApi();

/** Follows scan progress over a WebSocket, reconnecting while open. */
export function watchScans(onProgress: (p: ScanProgress) => void): () => void {
  let socket: WebSocket | null = null;
  let closed = false;
  let retry: ReturnType<typeof setTimeout> | undefined;
  const connect = () => {
    const proto = location.protocol === "https:" ? "wss" : "ws";
    socket = new WebSocket(`${proto}://${location.host}/api/v1/scans/events`);
    socket.onmessage = (e) => {
      try {
        onProgress(JSON.parse(String(e.data)) as ScanProgress);
      } catch {
        // Ignore messages this version can't read.
      }
    };
    socket.onclose = () => {
      if (!closed) retry = setTimeout(connect, 3000);
    };
  };
  connect();
  return () => {
    closed = true;
    clearTimeout(retry);
    socket?.close();
  };
}

export function formatBytes(n: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = n;
  let i = 0;
  while (v >= 1000 && i < units.length - 1) {
    v /= 1000;
    i++;
  }
  return `${v.toFixed(v < 10 && i > 0 ? 1 : 0)} ${units[i]}`;
}

export function formatHours(ms: number): string {
  const h = ms / 3_600_000;
  if (ms < 60_000) return "under a minute";
  if (h < 1) return `${Math.round(ms / 60_000)} min`;
  return `${h < 10 ? h.toFixed(1) : Math.round(h)} h`;
}

export function formatDate(unixSeconds: number): string {
  return new Date(unixSeconds * 1000).toLocaleString(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

/** `24/96` for hi-res integer formats, otherwise the codec. */
export function trackFormat(t: Track): string {
  const f = t.format;
  if (f.bitDepth && f.sampleRate) return `${f.bitDepth}/${Math.round(f.sampleRate / 100) / 10}`;
  return f.codec.toUpperCase();
}

/** Total length in words: "42 min", or "under a minute". */
export function formatLength(ms: number): string {
  const minutes = Math.round(ms / 60000);
  return minutes < 1 ? "under a minute" : `${minutes} min`;
}

/**
 * What to show for a failure. The server's explanations and our own checks are written for
 * people; anything else is a fault in this page, so it goes to the console instead.
 */
export function errorMessage(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof ApiError || (e instanceof Error && e.constructor === Error)) return e.message;
  console.error(e);
  return "Something went wrong. Try again.";
}

/** The system's reason without its error number, e.g. "Permission denied". */
export const plainReason = (text: string) => text.replace(/\s*\(os error \d+\)/g, "");
