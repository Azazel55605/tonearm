import { Pause, Play } from "lucide-react";
import { Artwork } from "@tonearm/design";
import { tvArt } from "./library";
import { TvTrace } from "./parts";
import { tvPlayer, useTvProgress, type TvPlayer } from "./player";

/** Only this bar re-renders each second, not the strip around it. */
function StripProgress({ durationMs, live }: { durationMs: number; live: boolean }) {
  const { positionMs } = useTvProgress();
  const ratio = live || !durationMs ? 0 : Math.min(1, positionMs / durationMs);
  return (
    <span className="tv-strip__progress" aria-hidden="true">
      <span style={{ transform: `scaleX(${ratio})` }} />
    </span>
  );
}

/** What is playing, along the bottom of every page except Now Playing. */
export function TvStrip({ playback, onOpen }: { playback: TvPlayer; onOpen: () => void }) {
  const track = playback.current;
  if (!track) return null;
  const playing = playback.state === "playing";
  const live = !!track.provider?.live;
  return (
    <footer className="tv-strip" aria-label="Now playing">
      <button
        type="button"
        id="tv-strip-open"
        className="tv-strip__open"
        data-tv-right="tv-strip-play"
        onClick={onOpen}
        aria-label={`${track.title} by ${track.artist.name}. Open Now Playing`}
      >
        <Artwork
          src={tvArt(track.artworkId, "list")}
          seed={`${track.artist.name} — ${track.album.name}`}
          alt=""
          className="tv-strip__art"
        />
        <span className="tv-strip__text">
          <span className="tv-strip__title">{track.title}</span>
          <span className="tv-strip__artist">{track.artist.name}</span>
        </span>
        <span className="tv-strip__signal">
          <TvTrace signal={playback.signal} />
          <span>{playback.signal.text}</span>
        </span>
        {playback.next && (
          <span className="tv-strip__next">
            Next: {playback.next.title} · {playback.next.artist.name}
          </span>
        )}
      </button>
      <button
        type="button"
        id="tv-strip-play"
        className="tv-icon-button tv-icon-button--solid"
        data-tv-left="tv-strip-open"
        aria-label={playing ? "Pause" : "Play"}
        onClick={() => void tvPlayer.transport(playing ? "pause" : "play")}
      >
        {playing ? <Pause aria-hidden="true" size={22} /> : <Play aria-hidden="true" size={22} />}
      </button>
      {playback.error && <p className="tv-strip__error">{playback.error}</p>}
      <StripProgress durationMs={track.durationMs} live={live} />
    </footer>
  );
}
