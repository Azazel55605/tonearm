/** Discover → Explore: where the library's artists come from, and which of its tracks sound alike. */
import { useCallback } from "react";
import {
  MusicMapPage,
  MusicUniversePage,
  Segmented,
  type ArtistPoint,
  type MapQuery,
  type UniverseQuery,
} from "@tonearm/design";
import type { PersonRef } from "./AlbumCredits";
import { artUrl, type Track } from "./bridge";
import { cast } from "./castBridge";
import type { DiscoveryApi } from "./mix";

/** The server hydrates this many tracks at a time. */
const BATCH = 200;

/** The tracks behind these IDs, in order. Ones that are gone are left out. */
export async function tracksOf(ids: number[]): Promise<Track[]> {
  const parts: Promise<Track[]>[] = [];
  for (let i = 0; i < ids.length; i += BATCH) parts.push(cast.tracks(ids.slice(i, i + BATCH)));
  const tracks = (await Promise.all(parts)).flat();
  if (!tracks.length) throw new Error("These tracks aren’t in the library any more.");
  return tracks;
}

/** An artist's tracks in album order. */
export async function artistTracks(api: DiscoveryApi, artist: ArtistPoint): Promise<Track[]> {
  const { trackIds } = await api.map({ artistId: artist.artistId });
  return tracksOf(trackIds?.length ? trackIds : [artist.trackId]);
}

export const analysisHint = (device: boolean) =>
  device
    ? "Turn on “Analyse music for Discover” under Settings, Music on this device. Tracks appear here as they’re analysed."
    : "The server analyses the library after a scan. Tracks appear here as they’re done.";

export type ExploreKind = "map" | "universe";
const KINDS = [
  { value: "map" as const, label: "Map" },
  { value: "universe" as const, label: "Universe" },
];

export function ExploreView({
  api,
  device,
  kind,
  narrow,
  onKind,
  onPlay,
  onArtist,
  onPerson,
}: {
  /** Null while the server can't be reached. */
  api: DiscoveryApi | null;
  /** This device's library, where the listener places artists themselves. */
  device: boolean;
  kind: ExploreKind;
  narrow: boolean;
  onKind: (kind: ExploreKind) => void;
  onPlay: (tracks: Track[], start: number) => void;
  onArtist: (id: number, name: string) => void;
  onPerson: (person: PersonRef) => void;
}) {
  // Rejects while offline, so the page shows why and offers another try.
  const map = useCallback(
    (query: MapQuery) =>
      api ? api.map(query) : Promise.reject(new Error("Connect to the server to explore it.")),
    [api],
  );
  const universe = useCallback(
    (query: UniverseQuery) =>
      api ? api.universe(query) : Promise.reject(new Error("Connect to the server to explore it.")),
    [api],
  );
  const art = useCallback((id: number | null) => artUrl(id, 256), []);
  return (
    <div className="app-explore">
      <Segmented label="Explore" options={KINDS} value={kind} onChange={onKind} />
      {kind === "map" ? (
        <MusicMapPage
          load={map}
          art={art}
          narrow={narrow}
          onPlay={async (artist) => {
            if (api) onPlay(await artistTracks(api, artist), 0);
          }}
          onArtist={(a) => onArtist(a.artistId, a.artist)}
          onCredits={(a) =>
            a.personId &&
            onPerson({ source: device ? "device" : "server", id: a.personId, name: a.artist })
          }
          onOrigin={device && api ? api.setOrigin : undefined}
          note={
            device
              ? undefined
              : "An administrator can add places under Folders & scans → Artist origins."
          }
        />
      ) : (
        <MusicUniversePage
          load={universe}
          art={art}
          narrow={narrow}
          onPlay={async (ids) => onPlay(await tracksOf(ids), 0)}
          onArtist={(n) => onArtist(n.artistId, n.artist)}
          analysisHint={analysisHint(device)}
        />
      )}
    </div>
  );
}
