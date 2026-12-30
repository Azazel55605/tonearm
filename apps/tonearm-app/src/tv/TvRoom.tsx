import { useEffect, useRef, useState } from "react";
import { AudioLines, BookOpen, Disc3, Minimize } from "lucide-react";
import {
  Artwork,
  LiveBar,
  Transport,
  Visualizer,
  artStyle,
  formatDuration,
  useArtPalette,
  useReactiveGlow,
} from "@tonearm/design";
import { engineVisualizer, errorText, type Track } from "../bridge";
import { useFollow } from "../tunerStore";
import { readerAlbumOf } from "../reader";
import { useTv } from "./context";
import { tvTrackArt } from "./library";
import { TvTrace } from "./parts";
import { TvReader } from "./TvReader";
import { tvPlayer, useTvProgress } from "./player";

/** Quiet time before the controls fade and only the music's picture is left. */
export const ROOM_CONTROLS_HIDE_MS = 6000;

/** A hairline of progress: the only part of the room that changes every second. */
function RoomProgress({ track }: { track: Track }) {
  const { positionMs } = useTvProgress();
  const duration = Math.max(0, track.durationMs);
  const fraction = duration ? Math.min(1, positionMs / duration) : 0;
  return (
    <div className="tv-room__progress">
      <span>{formatDuration(Math.round(positionMs / 1000))}</span>
      <span className="tv-room__line" aria-hidden="true">
        <span style={{ transform: `scaleX(${fraction})` }} />
      </span>
      <span>{formatDuration(Math.round(duration / 1000))}</span>
    </div>
  );
}

/**
 * The listening room: the cover, lit by its own colours and breathing with the music, over a
 * slowly drifting backdrop. The controls fade after a few quiet seconds; while they're hidden
 * the first press only brings them back, so nothing changes by accident. Back leaves.
 */
export function TvRoom({ onBack }: { onBack: () => void }) {
  const { playback, say } = useTv();
  const root = useRef<HTMLDivElement>(null);
  const [view, setView] = useState<"cover" | "visualizer">("cover");
  const [shown, setShown] = useState(true);
  // Counts presses, so each one restarts the fade timer.
  const [presses, setPresses] = useState(0);
  const shownRef = useRef(shown);
  const track = playback?.current;
  // Belongs to the album it was opened for, and closes when another one plays.
  const [reading, setReading] = useState<number | null>(null);
  const album = readerAlbumOf(track);
  if (reading !== null && reading !== album?.id) setReading(null);
  const follow = useFollow(track?.id, playback?.state === "stopped", say);
  const palette = useArtPalette(tvTrackArt(track, "list"));
  useReactiveGlow(root, view === "cover" ? engineVisualizer : undefined, 30);

  useEffect(() => {
    shownRef.current = shown;
    if (!shown) return;
    const timer = setTimeout(() => setShown(false), ROOM_CONTROLS_HIDE_MS);
    return () => clearTimeout(timer);
  }, [shown, presses]);

  // Remote keys arrive through this hook on the device and in the demo alike.
  useEffect(() => {
    const original = window.__tonearmTVKey;
    if (!original) return;
    const wrapped: typeof original = (key) => {
      setPresses((n) => n + 1);
      if (!shownRef.current) {
        shownRef.current = true;
        setShown(true);
        return false;
      }
      return original(key);
    };
    window.__tonearmTVKey = wrapped;
    return () => {
      if (window.__tonearmTVKey === wrapped) window.__tonearmTVKey = original;
    };
  }, []);

  // Start on play/pause.
  useEffect(() => {
    root.current?.querySelector<HTMLElement>('.ta-transport [data-variant="primary"]')?.focus();
  }, []);

  // Leave when the queue ends.
  useEffect(() => {
    if (playback && !playback.current) onBack();
  }, [playback, onBack]);

  if (!playback || !track) return null;
  const playing = playback.state === "playing";
  const live = !!track.provider?.live;
  const act = (action: Promise<unknown>) => action.catch((e: unknown) => say(errorText(e)));
  const cover = tvTrackArt(track, "cover");

  return (
    <div
      className="tv-room"
      ref={root}
      data-view={view}
      data-controls={shown ? "shown" : "hidden"}
      style={artStyle(palette)}
    >
      {/* The TV keeps transparency low, which hides the design system's immersive backdrop;
          this one is cheaper: a blurred cover drawn once and two colour lights that drift
          by transform alone. */}
      <div className="tv-room__backdrop" data-playing={playing || undefined} aria-hidden="true">
        <img src={tvTrackArt(track, "tile")} alt="" />
        <span data-light="a" />
        <span data-light="b" />
      </div>
      <div className="tv-room__stage">
        {view === "cover" ? (
          <Artwork
            src={cover}
            seed={`${track.artist.name} — ${track.album.name}`}
            alt=""
            glow
            className="tv-room__art"
          />
        ) : (
          <div className="tv-room__visualizer">
            <Visualizer source={engineVisualizer ?? null} pickers="menu" fps={30} active lowPower />
          </div>
        )}
      </div>
      <section className="tv-room__info" aria-labelledby="tv-room-title">
        <h1 id="tv-room-title" className="tv-room__title">
          {track.title}
        </h1>
        <p className="tv-room__artist">
          {track.artist.name} · {track.album.name}
        </p>
        <p className="tv-room__signal">
          <TvTrace signal={playback.signal} />
          <span>{playback.signal.text}</span>
        </p>
      </section>
      <div className="tv-room__controls">
        {follow?.live ? <LiveBar detail={follow.name} /> : !live && <RoomProgress track={track} />}
        <div className="tv-room__buttons">
          <button
            type="button"
            id="tv-room-view"
            className="tv-icon-button"
            aria-label={view === "cover" ? "Show visualizer" : "Show cover"}
            onClick={() => setView(view === "cover" ? "visualizer" : "cover")}
          >
            {view === "cover" ? (
              <AudioLines aria-hidden="true" size={22} />
            ) : (
              <Disc3 aria-hidden="true" size={22} />
            )}
          </button>
          <Transport
            size="lg"
            playing={playing}
            live={live}
            follow={follow}
            onPlayPause={() => void act(tvPlayer.transport(playing ? "pause" : "play"))}
            onStop={() => void act(tvPlayer.transport("stop"))}
            onPrevious={() => void act(tvPlayer.transport("previous"))}
            onNext={() => void act(tvPlayer.transport("next"))}
          />
          {album && (
            <button
              type="button"
              id="tv-room-reader"
              className="tv-icon-button"
              aria-label="Artwork and booklet"
              onClick={() => setReading(album.id)}
            >
              <BookOpen aria-hidden="true" size={22} />
            </button>
          )}
          <button
            type="button"
            id="tv-room-exit"
            className="tv-icon-button"
            aria-label="Exit listening room"
            onClick={onBack}
          >
            <Minimize aria-hidden="true" size={22} />
          </button>
        </div>
      </div>
      {album && reading === album.id && (
        <TvReader key={album.id} album={album} onClose={() => setReading(null)} />
      )}
    </div>
  );
}
