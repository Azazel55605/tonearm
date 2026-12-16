/**
 * YouTube Music and TuneIn through the server. Browsing uses opaque provider
 * IDs; the tracks they return carry numeric Tonearm IDs for playback, hearts
 * and history. See docs/providers-app-ui.md.
 */
import { useCallback, useEffect, useState } from "react";
import { server, type AppProvider, type Track } from "./bridge";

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
  durationMs: number | null;
  live: boolean;
  stream: string | null;
  /** Null for containers, and for songs and stations that can't be played. */
  track: Track | null;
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
}

export const providerName: Record<AppProvider, string> = {
  ytmusic: "YouTube Music",
  tunein: "TuneIn Radio",
};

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

export const isAppProvider = (p: string): p is AppProvider => p === "ytmusic" || p === "tunein";

/** Turned on by an admin and set up on the server. */
export const providerOn = (s: ProviderStatus) =>
  isAppProvider(s.provider) && s.enabled && s.configured;
/** Playable in the app. A missing `capabilities` means an older server. */
export const providerReady = (s: ProviderStatus) =>
  providerOn(s) && s.access === "playback" && (s.capabilities?.includes("queue") ?? false);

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
  browse: (provider: AppProvider, kind: string, id?: string, cursor?: string) => {
    const params = new URLSearchParams({ kind });
    if (id) params.set("id", id);
    if (cursor) params.set("cursor", cursor);
    return server.get<ProviderPage>(`providers/${provider}/browse?${params}`);
  },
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
