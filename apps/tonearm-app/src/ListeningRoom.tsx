import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AudioLines, BookOpen, Expand, Minimize, PanelsTopLeft, Disc3 } from "lucide-react";
import {
  Artwork,
  Glass,
  IconButton,
  ImmersiveBackdrop,
  PositionBar,
  Transport,
  generatedCover,
  Visualizer,
  VolumeControl,
  useReactiveGlow,
  type NowPlayingTrack,
  type StationFollow,
  type VisualizerSource,
} from "@tonearm/design";
import type { Player } from "./usePlayer";
import { inTauri } from "./bridge";
import type { CoverLayer } from "./ambientArt";
import { MovingCover } from "./MovingCover";
import { useMediaQuery } from "./useMediaQuery";
import type { VolumeModel } from "./useVolume";

/** Return to the original native mode even if the room closed while the
 * platform was still entering fullscreen. Android handles this with its bars. */
export function useFullscreen(enabled: boolean) {
  useEffect(() => {
    if (!enabled || !inTauri()) return;
    const win = getCurrentWindow();
    let closed = false;
    const changed = win
      .isFullscreen()
      .then(async (wasFull) => {
        if (closed || wasFull) return false;
        await win.setFullscreen(true);
        return true;
      })
      .catch(() => false);
    return () => {
      closed = true;
      void changed.then((did) => (did ? win.setFullscreen(false) : undefined)).catch(() => {});
    };
  }, [enabled]);
}

export function useListeningRoom(desktop: boolean) {
  const landscape = useMediaQuery("(orientation: landscape)");
  const available = desktop || landscape;
  const [room, setRoom] = useState(false);
  // Leave immersive mode on rotation. Turning back to landscape needs a fresh tap.
  if (room && !available) setRoom(false);
  return { room, setRoom, available };
}

/** The narrow layout uses the same plain buttons as the rest of its action row. */
export function ViewActions({
  desktop,
  narrow,
  open,
  detach,
}: {
  desktop: boolean;
  narrow: boolean;
  open: () => void;
  detach: () => void;
}) {
  const variant = narrow ? "ghost" : "glass";
  return (
    <>
      {desktop && !narrow && (
        <IconButton
          variant={variant}
          label="Open detached visualizer"
          icon={<PanelsTopLeft size={20} />}
          onClick={detach}
        />
      )}
      <IconButton
        variant={variant}
        label="Open listening room"
        icon={<Expand size={20} />}
        onClick={open}
      />
    </>
  );
}

export function ListeningRoom({
  p,
  track,
  position,
  source,
  waveform,
  desktop,
  narrow,
  volume,
  movingCover,
  follow,
  onReader,
  close,
}: {
  p: Player;
  track: NowPlayingTrack;
  position: number;
  source: VisualizerSource | null | undefined;
  waveform: number[] | undefined;
  desktop: boolean;
  narrow: boolean;
  volume?: VolumeModel | null;
  /** The scheduled station this player follows, or can rejoin. */
  follow?: StationFollow | null;
  /** A moving cover for ambient sound; only the room shows one. */
  /** An ambient cover's layers, moving over its still version. */
  movingCover?: CoverLayer[] | undefined;
  /** Opens the album's artwork and booklet over the room. */
  onReader?: (() => void) | undefined;
  close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [show, setShow] = useState(false);
  useFullscreen(desktop);
  useReactiveGlow(dialog, show ? undefined : source, narrow ? 30 : 60);
  useLayoutEffect(() => {
    const d = dialog.current;
    d?.showModal();
    // Focus the room, not its first action, so Space still controls playback.
    d?.focus();
    return () => {
      d?.close();
    };
  }, []);
  return (
    <dialog
      ref={dialog}
      className="app-room ta-art"
      aria-label="Listening room"
      tabIndex={-1}
      onClose={(e) => {
        if (!e.currentTarget.open) close();
      }}
    >
      <ImmersiveBackdrop src={track.artUrl} playing={p.playing} />
      <header>
        <span className="ta-label">Listening room</span>
        {source !== undefined && (
          <IconButton
            variant="glass"
            label={show ? "Show cover" : "Show visualizer"}
            icon={show ? <Disc3 size={20} /> : <AudioLines size={20} />}
            onClick={() => setShow(!show)}
          />
        )}
        {onReader && (
          <IconButton
            variant="glass"
            label="Artwork and booklet"
            icon={<BookOpen size={20} />}
            onClick={onReader}
          />
        )}
        <IconButton
          variant="glass"
          label="Exit listening room"
          icon={<Minimize size={20} />}
          onClick={close}
        />
      </header>
      <div className="app-room__stage">
        {show && source !== undefined ? (
          <Visualizer
            key={track.id}
            source={source}
            pickers={narrow ? "menu" : "inline"}
            fps={narrow ? 30 : 60}
            clock={{
              positionMs: position * 1000,
              durationMs: track.live ? 0 : track.durationSec * 1000,
              playing: p.playing,
            }}
            cover={track.artUrl ?? generatedCover(`${track.artist} — ${track.album}`)}
          />
        ) : (
          <Artwork
            src={track.artUrl}
            seed={`${track.artist} — ${track.album}`}
            alt={`Cover of ${track.album}`}
            glow
            className="app-room__art"
          >
            {movingCover && <MovingCover layers={movingCover} />}
          </Artwork>
        )}
      </div>
      <Glass className="app-room__transport">
        <h1 className="ta-headline">{track.title}</h1>
        <p className="ta-secondary">{[track.artist, track.album].filter(Boolean).join(" · ")}</p>
        <PositionBar
          key={track.id}
          live={track.live}
          follow={follow}
          waveform={waveform}
          position={position}
          duration={track.durationSec}
          onSeek={p.seek}
          buffered={p.bufferedMs === null ? undefined : p.bufferedMs / 1000}
          seeking={p.seekTargetMs !== null}
        />
        <Transport
          live={track.live}
          follow={follow}
          onStop={p.stop}
          playing={p.playing}
          onPlayPause={p.playPause}
          onPrevious={p.previous}
          onNext={p.next}
          shuffle={p.shuffle}
          onShuffle={p.toggleShuffle}
          repeat={p.repeat}
          onRepeat={p.cycleRepeat}
          size={narrow ? "md" : "lg"}
        />
        {volume && (
          <VolumeControl
            className="app-room__volume"
            level={volume.level}
            onLevel={volume.onLevel}
            muted={volume.muted}
            onMuted={volume.onMuted}
            label={volume.label}
            disabled={volume.disabled}
            showValue
          />
        )}
      </Glass>
    </dialog>
  );
}
