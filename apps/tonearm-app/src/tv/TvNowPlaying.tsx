import { useEffect, useRef, useState } from "react";
import { AudioLines, Expand, ListMusic, MicVocal, Radio as RadioIcon } from "lucide-react";
import {
  Artwork,
  LiveBar,
  LyricsView,
  Transport,
  artStyle,
  formatDuration,
  useArtPalette,
  useReactiveGlow,
  type RepeatMode,
} from "@tonearm/design";
import {
  deviceLibrary,
  engineVisualizer,
  errorText,
  library,
  onDevice,
  type Lyrics,
  type Track,
} from "../bridge";
import { useFollow } from "../tunerStore";
import { useTv } from "./context";
import { TvVisualizer } from "./TvVisualizer";
import { tvTrackArt } from "./library";
import { TvTrace } from "./parts";
import { TvRadioControls } from "./TvRadio";
import { TvScenesButton } from "./TvScenes";
import { tvPlayer, useTvProgress } from "./player";

type Panel = "cover" | "lyrics" | "visualizer";
const SEEK_STEP_SECONDS = 10;
const nextRepeat: Record<RepeatMode, RepeatMode> = { off: "all", all: "one", one: "off" };

/** The only part of the page that updates every second. */
function Progress({ track }: { track: Track }) {
  const { positionMs } = useTvProgress();
  const duration = Math.max(0, Math.round(track.durationMs / 1000));
  const position = Math.min(duration, Math.round(positionMs / 1000));
  const fill = duration ? (100 * position) / duration : 0;
  return (
    <div className="tv-seek">
      <span className="tv-seek__time">{formatDuration(position)}</span>
      <span className="ta-seek__control tv-seek__control">
        <input
          type="range"
          id="tv-now-seek"
          aria-label="Seek"
          aria-valuetext={`${formatDuration(position)} of ${formatDuration(duration)}`}
          min={0}
          max={duration}
          step={SEEK_STEP_SECONDS}
          value={position}
          disabled={!duration}
          onChange={(e) => void tvPlayer.seek(Number(e.target.value) * 1000)}
        />
        <span className="tv-seek__rail" aria-hidden="true">
          <span style={{ inlineSize: `${fill}%` }} />
        </span>
      </span>
      <span className="tv-seek__time">{formatDuration(duration)}</span>
    </div>
  );
}

/** Lyrics load only while this panel is shown, and only follow the clock while visible. */
function LyricsPanel({ track }: { track: Track }) {
  const { positionMs } = useTvProgress();
  const [lyrics, setLyrics] = useState<{ id: number; value: Lyrics | null; error?: string }>();
  useEffect(() => {
    if (track.provider) return;
    let live = true;
    (onDevice(track.id) ? deviceLibrary : library).lyrics(track.id).then(
      (value) => live && setLyrics({ id: track.id, value }),
      (e: unknown) => live && setLyrics({ id: track.id, value: null, error: errorText(e) }),
    );
    return () => {
      live = false;
    };
  }, [track.id, track.provider]);
  // Streamed tracks have no library lyrics.
  const current = track.provider ? { value: null } : lyrics?.id === track.id ? lyrics : undefined;
  if (!current) return <p className="tv-now__placeholder">Loading lyrics…</p>;
  if (!current.value?.lines.length) {
    return <p className="tv-now__placeholder">No lyrics for this track.</p>;
  }
  return <LyricsView lyrics={current.value} positionMs={positionMs} className="tv-now__lyrics" />;
}

export function TvNowPlaying({ onBack }: { onBack: () => void }) {
  const { playback, push, say } = useTv();
  const [panel, setPanel] = useState<Panel>("cover");
  const root = useRef<HTMLDivElement>(null);
  const track = playback?.current;
  // The cover's colours tint the glow, the drifting light and the visualizer. A small copy
  // is enough to pick them.
  const palette = useArtPalette(tvTrackArt(track, "list"));
  // The glow moves with the music only while the cover is shown.
  useReactiveGlow(root, panel === "cover" ? engineVisualizer : undefined, 30);

  // A scheduled station: only play, pause and Leave until a private pause.
  const follow = useFollow(track?.id, playback?.state === "stopped", say);

  // Start on play/pause, the control people reach for most.
  useEffect(() => {
    root.current?.querySelector<HTMLElement>('.ta-transport [data-variant="primary"]')?.focus();
  }, []);

  // Leave when the queue ends rather than showing an empty page.
  useEffect(() => {
    if (playback && !playback.current) onBack();
  }, [playback, onBack]);

  if (!playback || !track) return null;
  const playing = playback.state === "playing";
  const isScene = Boolean(track.ambient ?? track.provider?.ambient);
  const live = !!track.provider?.live;
  const act = (action: Promise<unknown>) => action.catch((e: unknown) => say(errorText(e)));
  const seed = `${track.artist.name} — ${track.album.name}`;

  return (
    <div className="tv-now" ref={root} data-panel={panel} style={artStyle(palette)}>
      <img className="tv-now__backdrop" src={tvTrackArt(track, "tile")} alt="" aria-hidden="true" />
      <div className="tv-now__stage">
        {(panel === "cover" || (isScene && panel === "lyrics")) && (
          <Artwork
            src={tvTrackArt(track, "cover")}
            seed={seed}
            alt=""
            glow
            className="tv-now__art"
          />
        )}
        {!isScene && panel === "lyrics" && <LyricsPanel track={track} />}
        {panel === "visualizer" && (
          <div className="tv-now__visualizer">
            <TvVisualizer track={track} playing={playing} />
          </div>
        )}
      </div>
      <section className="tv-now__info" aria-labelledby="tv-now-title">
        <p className="tv-now__label">
          {!follow?.live && playback.total > 1
            ? `Track ${playback.index + 1} of ${playback.total}`
            : "Now playing"}
        </p>
        <h1 id="tv-now-title" className="tv-now__title">
          {track.title}
        </h1>
        <p className="tv-now__artist">
          {track.artist.name} · {track.album.name}
        </p>
        <p className="tv-now__signal">
          <TvTrace signal={playback.signal} />
          <span>{playback.signal.text}</span>
          {playback.output && <span className="tv-now__output">{playback.output}</span>}
        </p>
        {follow?.live ? <LiveBar detail={follow.name} /> : !live && <Progress track={track} />}
        <div className="tv-now__playback">
          <Transport
            size="lg"
            playing={playing}
            live={live}
            follow={follow}
            onPlayPause={() => void act(tvPlayer.transport(playing ? "pause" : "play"))}
            onStop={() => void act(tvPlayer.transport("stop"))}
            onPrevious={() => void act(tvPlayer.transport("previous"))}
            onNext={() => void act(tvPlayer.transport("next"))}
            shuffle={playback.shuffle}
            onShuffle={() => void act(tvPlayer.modes({ shuffle: !playback.shuffle }))}
            repeat={playback.repeat}
            onRepeat={() => void act(tvPlayer.modes({ repeat: nextRepeat[playback.repeat] }))}
          />
          <button
            type="button"
            id="tv-now-room"
            className="tv-icon-button"
            aria-label="Open listening room"
            onClick={() => push({ name: "room" })}
          >
            <Expand aria-hidden="true" size={22} />
          </button>
        </div>
        <div className="tv-now__views">
          {follow && (
            <button
              type="button"
              id="tv-now-station"
              className="tv-pill"
              onClick={follow.live ? follow.onLeave : follow.onRejoin}
            >
              <RadioIcon aria-hidden="true" size={20} />
              {follow.live ? `Leave ${follow.name}` : "Rejoin live"}
            </button>
          )}
          {!isScene && (
            <button
              type="button"
              className="tv-pill"
              aria-pressed={panel === "lyrics"}
              onClick={() => setPanel(panel === "lyrics" ? "cover" : "lyrics")}
            >
              <MicVocal aria-hidden="true" size={20} />
              Lyrics
            </button>
          )}
          <button
            type="button"
            className="tv-pill"
            aria-pressed={panel === "visualizer"}
            onClick={() => setPanel(panel === "visualizer" ? "cover" : "visualizer")}
          >
            <AudioLines aria-hidden="true" size={20} />
            Visualizer
          </button>
          <button type="button" className="tv-pill" onClick={() => push({ name: "queue" })}>
            <ListMusic aria-hidden="true" size={20} />
            Queue
          </button>
          <TvScenesButton />
        </div>
        {playback.radio && <TvRadioControls />}
        {playback.next && (
          <p className="tv-now__next">
            <span>Up next</span> {playback.next.title} · {playback.next.artist.name}
          </p>
        )}
        {playback.error && (
          <p className="tv-error" role="alert">
            {playback.error}
          </p>
        )}
        {playback.skippedOffline > 0 && (
          <p className="tv-hint">
            Skipped {playback.skippedOffline} {playback.skippedOffline === 1 ? "track" : "tracks"}{" "}
            that need the server.
          </p>
        )}
      </section>
    </div>
  );
}
