/**
 * Streaming services and radio through the server. Browsing uses opaque
 * provider IDs; the tracks they return carry numeric Tonearm IDs for playback,
 * hearts and history. See docs/providers-app-ui.md and docs/phase-12-providers.md.
 */
import { useCallback, useEffect, useState } from "react";
import { server, type AmbientPreset, type AppProvider, type Track } from "./bridge";

export type { AppProvider } from "./bridge";

export interface ProviderStatus {
  provider: AppProvider | "tidal";
  enabled: boolean;
  configured: boolean;
  linked: boolean;
  access: "off" | "login" | "catalog" | "playback";
  username: string | null;
  quality: "normal" | "high" | "lossless" | "max" | null;
  collections: string[];
  capabilities?: string[];
}

export type ProviderItemKind = "track" | "station" | "album" | "artist" | "playlist" | "category";

export interface ProviderItem {
  provider: AppProvider;
  kind: ProviderItemKind;
  id: string;
  title: string;
  subtitle: string | null;
  artworkId: number | null;
  artwork: string | null;
  publishedAt?: number;
  durationMs: number | null;
  live: boolean;
  stream: string | null;
  /** Null for containers, and for songs and stations that can't be played. */
  track: Track | null;
  /** Stations: the qualities on offer. Internet Archive: the recording's encodings. */
  formats?: string[];
  /** Internet Archive attribution. */
  source?: ArchiveSource;
}

export interface ArchiveSource {
  url: string;
  rights: string | null;
  license: string | null;
}

export interface ProviderPage {
  items: ProviderItem[];
  next: string | null;
}

export interface SearchGroup {
  provider: AppProvider;
  items: ProviderItem[];
  error: string | null;
}

/** A place to browse: a root collection (no id) or a container. */
export interface ProviderPlace {
  provider: AppProvider;
  kind: string;
  id?: string | undefined;
  title: string;
  subtitle?: string | null | undefined;
  /** Internet Archive albums: the preferred encoding, e.g. `flac` or `mp3`. */
  format?: string | undefined;
  /** Internet Archive albums: shown even when no file can be played. */
  source?: ArchiveSource | undefined;
  /** The cover shown on the TV's detail page. */
  artworkId?: number | null | undefined;
}

export const providerName: Record<AppProvider, string> = {
  ytmusic: "YouTube Music",
  tunein: "TuneIn Radio",
  sunshine: "SUNSHINE LIVE",
  orf: "ORF Sound",
  ard: "ARD Sounds",
  archive: "Internet Archive",
  ambient: "Ambient sound",
  podcasts: "Podcasts",
};

const appProviders = new Set<string>(Object.keys(providerName));

/** Only these have per-account settings; the others need no account. */
export const hasAccountSettings = (p: AppProvider) => p === "ytmusic" || p === "tunein";

/** Live radio whose stations can be opened at a chosen quality. */
export const hasQualities = (p: AppProvider) => p === "sunshine" || p === "orf";

/** ARD stations can be limited to their region, as seen from the server. */
export const ARD_NOTICE_URL =
  "https://hilfe.ard.de/ard-sounds/radio-und-livestreams-as/radio-livestreams-auf-drittplattformen/";

/** `mp3-192` → `MP3 192 kbps`; `flac` → `FLAC`. */
export function formatName(format: string) {
  const [codec, rate] = format.split("-");
  return rate ? `${codec?.toUpperCase()} ${rate} kbps` : format.toUpperCase();
}

const collectionNames: Record<string, string> = {
  tracks: "Songs",
  liked: "Liked",
  albums: "Albums",
  artists: "Artists",
  playlists: "Playlists",
  trending: "Trending",
  music: "Music",
  local: "Local",
  talk: "Talk",
  sports: "Sports",
  presets: "Presets",
  stations: "Stations",
  regions: "Regional",
  replay: "Catch-up",
  podcasts: "Podcasts",
  subscriptions: "Subscriptions",
  programmes: "Programmes",
  broadcasters: "Broadcasters",
  audio: "Audio",
  concerts: "Concerts",
  sounds: "Sounds",
  quality: "Quality",
};
export const collectionName = (kind: string) =>
  collectionNames[kind] ?? kind.charAt(0).toUpperCase() + kind.slice(1);

export const kindName: Record<ProviderItemKind, string> = {
  track: "Song",
  station: "Station",
  album: "Album",
  artist: "Artist",
  playlist: "Playlist",
  category: "Category",
};

export const isAppProvider = (p: string): p is AppProvider => appProviders.has(p);

export const isBroadcaster = (p: string | undefined) => p === "orf" || p === "ard";

/** Replays reuse album navigation and the regular queue. */
export function placeLabel(place: ProviderPlace) {
  if (place.kind === "album" && place.provider === "podcasts") return "Podcast";
  if (place.kind === "album" && isBroadcaster(place.provider)) return "Programme";
  if (place.kind === "category" && place.provider === "orf") return "On demand";
  return kindName[place.kind as ProviderItemKind] ?? collectionName(place.kind);
}

/** Turned on by an admin and set up on the server. */
export const providerOn = (s: ProviderStatus) =>
  isAppProvider(s.provider) && s.enabled && s.configured;
/** Playable in the app. A missing `capabilities` means an older server. */
export const providerReady = (s: ProviderStatus) =>
  providerOn(s) && s.access === "playback" && (s.capabilities?.includes("queue") ?? false);

/** Why a service that's turned on can't be used yet. */
export function notReadyText(s: ProviderStatus) {
  const name = providerName[s.provider as AppProvider];
  if (s.access === "login" || (s.provider === "ytmusic" && !s.linked))
    return `Sign in to ${name} in the server admin, with the same Tonearm account, to listen here.`;
  if (!s.capabilities)
    return `This server is too old to play ${name} in the app. Update the server.`;
  return `${name} isn't ready to play on this server yet.`;
}

/** The server limits terms to 256 UTF-8 bytes. */
export function searchTerm(q: string): string {
  let term = q.trim();
  const bytes = new TextEncoder();
  while (bytes.encode(term).length > 256) term = term.slice(0, -1);
  return term;
}

export const providerApi = {
  statuses: () => server.get<ProviderStatus[]>("providers"),
  search: (q: string) =>
    server.get<SearchGroup[]>("providers/search?" + new URLSearchParams({ q: searchTerm(q) })),
  /** Episodes of the podcasts this account subscribes to; asks no other service. */
  searchPodcasts: (q: string, cursor?: string) => {
    const params = new URLSearchParams({ q: searchTerm(q) });
    if (cursor) params.set("cursor", cursor);
    return server.get<ProviderPage>(`providers/podcasts/search?${params}`);
  },
  browse: (provider: AppProvider, kind: string, id?: string, cursor?: string, format?: string) => {
    const params = new URLSearchParams({ kind });
    if (id) params.set("id", id);
    if (cursor) params.set("cursor", cursor);
    if (format) params.set("format", format);
    return server.get<ProviderPage>(`providers/${provider}/browse?${params}`);
  },
  /** What a live station is playing. Reading it doesn't start a stream. */
  live: (provider: AppProvider, id: string) =>
    server.get<LiveInfo>(`providers/${provider}/now-playing/${encodeURIComponent(id)}`),
  /** A server track for a mix, for shared receivers and other players. */
  hostMix: (preset: AmbientPreset) =>
    server.send<ProviderItem>("POST", "providers/ambient/mix", preset),
  saveAccount: (provider: AppProvider, change: { quality?: string; username?: string }) =>
    server.send<null>("PUT", `providers/${provider}/account`, change),
  unlink: (provider: AppProvider) => server.send<null>("DELETE", `providers/${provider}/account`),
};

/** Provider status for the signed-in account; `null` until loaded or without a server. */
export function useProviderStatuses(account: string | null) {
  const [state, setState] = useState<{ account: string; list: ProviderStatus[] } | null>(null);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!account) return;
    let live = true;
    providerApi.statuses().then(
      (list) => {
        if (live) setState({ account, list });
      },
      // Older servers and offline: no streaming services.
      () => {
        if (live) setState({ account, list: [] });
      },
    );
    return () => {
      live = false;
    };
  }, [account, tick]);
  const refresh = useCallback(() => setTick((t) => t + 1), []);
  // A reply for another account never shows.
  const list = state && state.account === account ? state.list : null;
  return { list, refresh };
}

/** A live station's current reading; every value can be null. */
export interface LiveInfo {
  station: string | null;
  streamTitle: string | null;
  artist: string | null;
  title: string | null;
  codec: "MP3" | "AAC" | null;
  bitrateKbps: number | null;
  /** Unix milliseconds. */
  updatedAt: number | null;
}

const LIVE_POLL_MS = 12_000;

/**
 * What the current live station is playing, read every 12 s while the app is
 * visible. A reply for an earlier station or account is dropped.
 */
export function useLiveInfo(track: Track | null, account: string | null) {
  const ref = track?.provider?.live ? track.provider : null;
  const key = ref && account ? JSON.stringify([account, ref.provider, ref.id]) : null;
  const [state, setState] = useState<{ key: string; info: LiveInfo } | null>(null);
  const provider = ref?.provider;
  const id = ref?.id;
  useEffect(() => {
    if (!key || !provider || id === undefined) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const read = () => {
      clearTimeout(timer);
      if (document.hidden) return;
      providerApi
        .live(provider, id)
        .then(
          (info) => {
            if (live) setState({ key, info });
          },
          () => undefined,
        )
        .finally(() => {
          if (live && !document.hidden) timer = setTimeout(read, LIVE_POLL_MS);
        });
    };
    const visible = () => {
      if (!document.hidden) read();
    };
    read();
    document.addEventListener("visibilitychange", visible);
    return () => {
      live = false;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", visible);
    };
  }, [key, provider, id]);
  return state && state.key === key ? state.info : null;
}

/**
 * The title line for a live station: the artist and title when known, then
 * the stream title. The station name stays in the second line.
 */
export function liveLines(stationName: string, info: LiveInfo | null) {
  const title = info?.title?.trim();
  const artist = info?.artist?.trim();
  const stream = info?.streamTitle?.trim();
  const quality =
    info?.codec || info?.bitrateKbps
      ? [info.codec, info.bitrateKbps ? `${info.bitrateKbps} kbps` : null].filter(Boolean).join(" ")
      : null;
  if (title && artist) return { title, artist: `${artist} · ${stationName}`, quality };
  if (title || stream) return { title: (title || stream) as string, artist: stationName, quality };
  return { title: stationName, artist: null, quality };
}

/**
 * Internet Archive attribution for tracks seen while browsing, so Info can
 * show it later. Kept for this session only.
 */
const sources = new Map<number, ArchiveSource>();
export function rememberSources(items: ProviderItem[]) {
  for (const item of items) {
    if (!item.track || !item.source) continue;
    sources.delete(item.track.id);
    sources.set(item.track.id, item.source);
  }
  while (sources.size > 2000) {
    const oldest = sources.keys().next().value;
    if (oldest === undefined) break;
    sources.delete(oldest);
  }
}
export const sourceOf = (trackId: number) => sources.get(trackId);
