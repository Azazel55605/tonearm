/** You → Discover: ListenBrainz's recommendations that are in the server library. */
import { useEffect, useRef, useState } from "react";
import { Play, Sparkles } from "lucide-react";
import { Artwork, Button, TrackList, TrackRow, type ListenBrainzDiscovery } from "@tonearm/design";
import { errorText, trackArt, type Track } from "./bridge";
import { integrations } from "./integrations";
import { useItemMenu } from "./ItemMenu";
import { ago } from "./listening";
import { useSnapshot } from "./useSnapshot";

const FIRST = 6;

/** Asks ListenBrainz only when told to. Hidden until an account is linked in Settings. */
export function ListenBrainzPicks({
  onPlay,
}: {
  onPlay: (tracks: Track[], start: number) => void;
}) {
  const { data: status } = useSnapshot(integrations.status);
  const [found, setFound] = useState<ListenBrainzDiscovery<Track> | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [all, setAll] = useState(false);
  const menu = useItemMenu();
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  if (!status?.listenBrainz.linked) return null;
  const load = () => {
    setBusy(true);
    setError(null);
    integrations
      .listenBrainzDiscover()
      .then(
        (r) => live.current && setFound(r),
        (e: unknown) => live.current && setError(errorText(e)),
      )
      .finally(() => live.current && setBusy(false));
  };
  const tracks = found?.tracks ?? [];
  return (
    <section className="app-discover__section" aria-labelledby="brainz-title" aria-busy={busy}>
      <h2 id="brainz-title" className="ta-title">
        From ListenBrainz
      </h2>
      <p className="ta-secondary">
        {!found
          ? `Recommendations for ${status.listenBrainz.username} that are in your server library.`
          : tracks.length
            ? `${tracks.length} of ${found.recommended} recommendations are in your library.`
            : found.recommended > 0
              ? `None of the ${found.recommended} recommendations are in your library. Only recordings with a matching MusicBrainz ID can be found.`
              : "ListenBrainz has no recommendations for you yet. They appear after it has seen enough of your listening."}
      </p>
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
      <div className="app-discover__buttons">
        {tracks.length > 0 && (
          <Button icon={<Play size={16} />} onClick={() => onPlay(tracks, 0)}>
            Play recommendations
          </Button>
        )}
        <Button
          {...(found ? { variant: "ghost" as const } : {})}
          icon={<Sparkles size={16} />}
          disabled={busy}
          onClick={load}
        >
          {busy ? "Asking ListenBrainz…" : found ? "Check again" : "Get recommendations"}
        </Button>
      </div>
      {tracks.length > 0 && (
        <div className="app-picks">
          <TrackList label="ListenBrainz recommendations">
            {(all ? tracks : tracks.slice(0, FIRST)).map((track, i) => (
              <TrackRow
                key={track.id}
                artwork={
                  <Artwork
                    src={trackArt(track, 96)}
                    seed={`${track.artist.name} — ${track.album.name}`}
                    alt=""
                    size={40}
                    loading="lazy"
                  />
                }
                title={track.title}
                artist={track.artist.name}
                durationSec={track.durationMs / 1000}
                onPlay={() => onPlay(tracks, i)}
                onMenu={
                  menu
                    ? (at) => menu.open({ kind: "track", track, list: tracks, index: i }, at)
                    : undefined
                }
              />
            ))}
          </TrackList>
        </div>
      )}
      {tracks.length > FIRST && (
        <Button variant="ghost" onClick={() => setAll(!all)} aria-expanded={all}>
          {all ? "Show fewer" : `Show all ${tracks.length}`}
        </Button>
      )}
      {found?.recentUnavailable && (
        <p className="ta-secondary">Your recent listens couldn’t be loaded.</p>
      )}
      {!!found?.recent.length && (
        <details className="app-brainz-recent">
          <summary>Recent listens on ListenBrainz</summary>
          <ul role="list">
            {found.recent.map((r, i) => (
              <li key={i}>
                <span>
                  {r.title}
                  <span className="ta-secondary"> · {r.artist}</span>
                </span>
                <span className="ta-secondary">{ago(r.startedAt)}</span>
              </li>
            ))}
          </ul>
        </details>
      )}
    </section>
  );
}
