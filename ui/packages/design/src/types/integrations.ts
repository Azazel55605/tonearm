/** Shared account settings. Times are Unix milliseconds. Secrets are write-only. */
export interface PodcastSubscription {
  id: string;
  title: string;
  author: string | null;
  artworkId: number | null;
  episodes: number;
  refreshed: number;
  nextRefresh: number;
  failed: boolean;
}

export type ListenBrainzStatus =
  | { linked: false; sharing: false; pending: 0; generation: null }
  | {
      linked: true;
      username: string;
      sharing: boolean;
      /** Changes on revocation. An installation must opt in again. */
      generation: string | null;
      since: number | null;
      pending: number;
      lastSent: number | null;
      retryAt: number | null;
      error: "relink" | "retry" | "skipped" | null;
    };

export interface IntegrationStatus {
  listenBrainz: ListenBrainzStatus;
  podcasts: { enabled: boolean; feeds: PodcastSubscription[] };
  discogs: { linked: boolean; canManage: boolean };
}

export interface ListenBrainzDiscovery<Track> {
  /** Exact recording ID matches in recommendation order. */
  tracks: Track[];
  recommended: number;
  recent: { title: string; artist: string; album: string | null; startedAt: number }[];
  recentUnavailable: boolean;
}

export interface DiscogsCandidate {
  id: number;
  url: string;
  title: string;
  year: string | null;
  country: string | null;
  labels: string[];
  formats: string[];
  catalogueNumber: string | null;
}

export interface DiscogsCredit {
  name: string;
  role: string | null;
  tracks: string | null;
}

export interface DiscogsRelease {
  id: number;
  url: string;
  title: string;
  year: number | null;
  country: string | null;
  released: string | null;
  artists: DiscogsCredit[];
  credits: DiscogsCredit[];
  genres: string[];
  styles: string[];
  labels: { name: string | null; catalogueNumber: string | null }[];
  formats: { name: string | null; quantity: string | null; descriptions: string[] }[];
  tracks: {
    title: string | null;
    position: string | null;
    duration: string | null;
    artists: DiscogsCredit[];
    credits: DiscogsCredit[];
  }[];
}

/** Account calls shared by the app and server admin. */
export function musicIntegrations<Track>(post: <T>(body: Record<string, unknown>) => Promise<T>) {
  return {
    status: () => post<IntegrationStatus>({ type: "status" }),
    listenBrainzLink: (token: string) =>
      post<IntegrationStatus>({ type: "listenBrainzLink", token }),
    listenBrainzSharing: (enabled: boolean) =>
      post<IntegrationStatus>({ type: "listenBrainzSharing", enabled }),
    listenBrainzRetry: () => post<IntegrationStatus>({ type: "listenBrainzRetry" }),
    listenBrainzUnlink: () => post<IntegrationStatus>({ type: "listenBrainzUnlink" }),
    listenBrainzDiscover: () =>
      post<ListenBrainzDiscovery<Track>>({ type: "listenBrainzDiscover" }),
    podcastAdd: (url: string) => post<IntegrationStatus>({ type: "podcastAdd", url }),
    podcastReplace: (id: string, url: string) =>
      post<IntegrationStatus>({ type: "podcastReplace", id, url }),
    podcastRefresh: (id: string) => post<IntegrationStatus>({ type: "podcastRefresh", id }),
    podcastRemove: (id: string) => post<IntegrationStatus>({ type: "podcastRemove", id }),
    discogsRelease: (albumId: number) =>
      post<{ release: DiscogsRelease | null }>({ type: "discogsRelease", albumId }),
  };
}
