import { useEffect } from "react";
import { Pin, X } from "lucide-react";
import { formatAudio, overallStatus, type SignalPath, type StageStatus } from "../types/signalPath";
import { cx } from "../util";
import { Artwork, generatedCover } from "./Artwork";
import { Button, IconButton } from "./Button";
import { Glass } from "./Glass";
import {
  PositionBar,
  Transport,
  type NowPlayingTrack,
  type RepeatMode,
  type StationFollow,
} from "./Player";
import { StatusBadge } from "./Status";

/** Status plus the format that reaches the output, e.g. "Bit-perfect · 24-bit / 96 kHz". */
export function signalSummary(path: SignalPath): { status: StageStatus; format: string | null } {
  const last = [...path.stages]
    .reverse()
    .map((s) => s.input ?? s.output)
    .find((f) => f !== null);
  return { status: overallStatus(path), format: last ? formatAudio(last) : null };
}

export interface PlayerFlyoutProps {
  /** Null when nothing is queued. */
  track: NowPlayingTrack | null;
  /** Lights the panel with a blurred copy of the cover; `useReactiveGlow` moves it with the music. */
  glow?: boolean;
  playing: boolean;
  /** Seconds. */
  position: number;
  onSeek: (sec: number) => void;
  onPlayPause: () => void;
  onPrevious: () => void;
  onNext: () => void;
  shuffle: boolean;
  onShuffle: () => void;
  repeat: RepeatMode;
  onRepeat: () => void;
  /** The scheduled station the player follows, or can rejoin. */
  follow?: StationFollow | null | undefined;
  signalPath: SignalPath;
  onOpenSignalPath: () => void;
  outputName: string;
  onOpenOutput: () => void;
  /** The track after this one. */
  next?: { title: string; artist: string } | null | undefined;
  /** Pinned: stays open when it loses focus. */
  pinned: boolean;
  onPin: (pinned: boolean) => void;
  onClose: () => void;
  onOpenApp: () => void;
  /** The header moves the window (a floating window the desktop doesn't place). */
  dragRegion?: boolean | undefined;
  className?: string | undefined;
}

/**
 * The mini player: a compact panel shown above the Windows tray, in a screen
 * corner on Wayland, or as a small window. It fills its window, which draws
 * nothing itself. Escape closes it.
 */
export function PlayerFlyout(props: PlayerFlyoutProps) {
  const { track, onClose } = props;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  const signal = signalSummary(props.signalPath);
  const drag = props.dragRegion ? { "data-tauri-drag-region": "" } : {};
  return (
    <Glass
      as="section"
      level="thick"
      flat
      className={cx("ta-flyout", props.className)}
      aria-label="Mini player"
    >
      {props.glow && track && (
        <img
          className="ta-flyout__glow"
          src={track.artUrl ?? generatedCover(`${track.artist} — ${track.album}`)}
          alt=""
          aria-hidden="true"
        />
      )}
      <header className="ta-flyout__head" {...drag}>
        {track ? (
          <button
            type="button"
            className="ta-flyout__track"
            onClick={props.onOpenApp}
            aria-label={`${track.title} by ${track.artist}. Open Tonearm`}
          >
            <Artwork
              src={track.artUrl}
              seed={`${track.artist} — ${track.album}`}
              alt=""
              size={72}
            />
            <span className="ta-flyout__titles">
              <span className="ta-flyout__title">{track.title}</span>
              <span className="ta-secondary">
                {track.album ? `${track.artist} · ${track.album}` : track.artist}
              </span>
            </span>
          </button>
        ) : (
          <span className="ta-flyout__titles ta-flyout__empty">
            <span className="ta-flyout__title">Nothing playing</span>
            <span className="ta-secondary">Choose music in Tonearm.</span>
          </span>
        )}
        <span className="ta-flyout__window">
          <IconButton
            size="sm"
            label="Keep open"
            pressed={props.pinned}
            icon={<Pin size={16} />}
            onClick={() => props.onPin(!props.pinned)}
          />
          <IconButton
            size="sm"
            label="Close mini player"
            icon={<X size={16} />}
            onClick={onClose}
          />
        </span>
      </header>
      {track && (
        <>
          {props.signalPath.stages.length > 0 && (
            <button
              type="button"
              className="ta-flyout__signal"
              onClick={props.onOpenSignalPath}
              aria-haspopup="dialog"
            >
              <StatusBadge status={signal.status} />
              {signal.format && <span className="ta-data ta-secondary">{signal.format}</span>}
              <span className="ta-visually-hidden">. Show signal path</span>
            </button>
          )}
          <PositionBar
            live={track.live}
            follow={props.follow}
            position={props.position}
            duration={track.durationSec}
            onSeek={props.onSeek}
          />
          <Transport
            live={track.live}
            follow={props.follow}
            playing={props.playing}
            onPlayPause={props.onPlayPause}
            onPrevious={props.onPrevious}
            onNext={props.onNext}
            shuffle={props.shuffle}
            onShuffle={props.onShuffle}
            repeat={props.repeat}
            onRepeat={props.onRepeat}
          />
          {props.next && (
            <p className="ta-flyout__next ta-secondary">
              <span className="ta-label">Next</span> {props.next.title} — {props.next.artist}
            </p>
          )}
        </>
      )}
      <footer className="ta-flyout__foot">
        <button
          type="button"
          className="ta-flyout__output ta-secondary"
          onClick={props.onOpenOutput}
          aria-haspopup="dialog"
          aria-label={`Output: ${props.outputName}. Choose another`}
          title={props.outputName}
        >
          {props.outputName}
        </button>
        <Button size="sm" variant={track ? "glass" : "primary"} onClick={props.onOpenApp}>
          Open Tonearm
        </Button>
      </footer>
    </Glass>
  );
}
