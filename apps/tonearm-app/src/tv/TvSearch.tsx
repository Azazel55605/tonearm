import { useState, type FormEvent } from "react";
import { Search } from "lucide-react";
import { errorText, type SearchResults } from "../bridge";
import { tvTextField } from "../tvRemote";
import { useTrackMenu, useTv } from "./context";
import { tvLibrary } from "./library";
import { tvId } from "./nav";
import { TvError, TvRow, TvTile, TvTrackRow } from "./parts";
import { tvPlayer } from "./player";

// The last search stays for the session so Back from a result returns to it.
let last: { query: string; results: SearchResults | null } = { query: "", results: null };

/** Forget the last search, e.g. on sign-out. */
export function resetTvSearch() {
  last = { query: "", results: null };
}

export function TvSearch() {
  const { scope, push, say } = useTv();
  const [query, setQuery] = useState(last.query);
  const [results, setResults] = useState<SearchResults | null>(last.results);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [menu, openMenu] = useTrackMenu();

  const run = (text: string) => {
    setQuery(text);
    if (!text.trim()) return;
    setBusy(true);
    setError(null);
    tvLibrary(scope)
      .search(text, 8)
      .then(
        (found) => {
          last = { query: text, results: found };
          setResults(found);
        },
        (e: unknown) => setError(errorText(e)),
      )
      .finally(() => setBusy(false));
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    run(query);
  };

  const nothing =
    results && !results.artists.length && !results.albums.length && !results.tracks.length;

  return (
    <div className="tv-page tv-scroll tv-search">
      <form className="tv-search__form" role="search" onSubmit={submit}>
        <Search aria-hidden="true" size={24} />
        <input
          type="search"
          id="tv-search-field"
          className="tv-search__field"
          aria-label="Search"
          placeholder="Search artists, albums and tracks"
          value={query}
          data-tv-default={!results || undefined}
          onChange={(e) => setQuery(e.target.value)}
          {...tvTextField("search", query, run)}
        />
      </form>
      {busy && <p className="tv-hint">Searching…</p>}
      {error && <TvError message={error} retry={() => run(query)} />}
      {nothing && <p className="tv-empty">Nothing found for “{last.query}”.</p>}
      {results && !!results.artists.length && (
        <TvRow title="Artists" id="tv-search-artists">
          {results.artists.map((artist) => (
            <TvTile
              key={artist.id}
              id={tvId("search-artist", artist.id)}
              round
              title={artist.name}
              artworkId={artist.artworkId}
              onSelect={() =>
                push({
                  name: "collection",
                  collection: { kind: "artist", id: artist.id },
                  header: { title: artist.name, artworkId: artist.artworkId },
                })
              }
            />
          ))}
        </TvRow>
      )}
      {results && !!results.albums.length && (
        <TvRow title="Albums" id="tv-search-albums">
          {results.albums.map((album) => (
            <TvTile
              key={album.id}
              id={tvId("search-album", album.id)}
              title={album.title}
              subtitle={album.artist.name}
              artworkId={album.artwork?.id}
              onSelect={() =>
                push({
                  name: "collection",
                  collection: { kind: "album", id: album.id },
                  header: {
                    title: album.title,
                    subtitle: album.artist.name,
                    artworkId: album.artwork?.id,
                  },
                })
              }
            />
          ))}
        </TvRow>
      )}
      {results && !!results.tracks.length && (
        <section className="tv-row" aria-labelledby="tv-search-tracks-title">
          <h2 id="tv-search-tracks-title" className="tv-row__title">
            Tracks
          </h2>
          <div className="tv-track-list">
            {results.tracks.map((track, i) => (
              <TvTrackRow
                key={track.id}
                id={tvId("search-track", track.id)}
                track={track}
                cover
                onPlay={() =>
                  tvPlayer.play(results.tracks, i).catch((e: unknown) => say(errorText(e)))
                }
                onMore={() => openMenu([track], track.title)}
              />
            ))}
          </div>
        </section>
      )}
      {menu}
    </div>
  );
}
