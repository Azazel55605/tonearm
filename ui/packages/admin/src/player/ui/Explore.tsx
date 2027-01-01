/** The music map and the music universe of the library this browser is signed in to. */
import { useCallback } from "react";
import {
  MusicMapPage,
  MusicUniversePage,
  Segmented,
  type MapQuery,
  type UniverseQuery,
} from "@tonearm/design";
import { useApp, useCompact } from "./app";
import { LibraryHead } from "./Library";

const views = [
  { value: "map", label: "Map" },
  { value: "universe", label: "Universe" },
] as const;

export function Explore({ view }: { view: "map" | "universe" }) {
  const { nav, play, player } = useApp();
  const compact = useCompact();
  const { api } = player;
  const map = useCallback((query: MapQuery) => api.library.musicMap(query), [api]);
  const universe = useCallback((query: UniverseQuery) => api.library.universe(query), [api]);
  const art = useCallback((id: number | null) => api.art(id, 256), [api]);
  return (
    <>
      <LibraryHead section="explore" />
      <div className="player-explore">
        <Segmented
          label="Explore"
          options={views}
          value={view}
          onChange={(next) => nav.replace({ page: "explore", view: next })}
        />
        {view === "map" ? (
          <MusicMapPage
            load={map}
            art={art}
            narrow={compact}
            onPlay={async (artist) => {
              const [all, { trackIds }] = await Promise.all([
                api.library.artistTracks(artist.artistId),
                api.library.musicMap({ artistId: artist.artistId }),
              ]);
              // Only what the map counts: no missing files or excluded folders.
              const found = new Map(all.map((t) => [t.id, t]));
              const tracks = (trackIds ?? []).flatMap((id) => found.get(id) ?? []);
              play(tracks.length ? tracks : [await api.library.track(artist.trackId)]);
            }}
            onArtist={(a) => nav.go({ page: "artist", id: a.artistId })}
            note="An administrator can add places under Folders & scans → Artist origins."
          />
        ) : (
          <MusicUniversePage
            load={universe}
            art={art}
            narrow={compact}
            onPlay={async (ids) => play(await Promise.all(ids.map((id) => api.library.track(id))))}
            onArtist={(n) => nav.go({ page: "artist", id: n.artistId })}
            analysisHint="The server analyses the library after a scan. Tracks appear here as they’re done."
          />
        )}
      </div>
    </>
  );
}
