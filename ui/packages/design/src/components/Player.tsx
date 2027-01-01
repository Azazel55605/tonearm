import {
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
} from "react";
import {
  Cast,
  Pause,
  PictureInPicture2,
  Play,
  Radio as RadioIcon,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Speaker,
  Square,
} from "lucide-react";
import { formatAudio, overallStatus, STATUS_LABEL, type SignalPath } from "../types/signalPath";
import { cx, formatDuration } from "../util";
import { useReactiveGlow } from "../visualizer/glow";
import type { VisualizerSource } from "../visualizer/types";
import { CoverOrRecord } from "./Turntable";
import { Artwork, generatedCover } from "./Artwork";
import { Button, IconButton } from "./Button";
import { FavouriteButton, type FavouriteState } from "./Favourite";
import { Glass } from "./Glass";
import { LoopRange, type LoopMarkers } from "./Loop";
import { SignalTrace } from "./SignalPath";
import { Slider } from "./Slider";
import { VolumeControl } from "./Volume";

export interface NowPlayingTrack {
  id?: number;
  title: string;
  artist: string;
  album: string;
  artUrl?: string | undefined;
  durationSec: number;
  /** A live radio station: no seeking, no end, no lyrics. */
  live?: boolean | undefined;
  /** Nothing is loaded; the title and artist say so. */
  idle?: boolean | undefined;
}

/** A scheduled station this player follows, or followed until a private pause. */
export interface StationFollow {
  name: string;
  /** Playing along with everyone else: no seeking, skipping, shuffle or repeat. */
  live: boolean;
  /** Stops following and stops the music. */
  onLeave?: (() => void) | undefined;
  /** Catches up with the station; offered while `live` is false. */
  onRejoin?: (() => void) | undefined;
}

export type RepeatMode = "off" | "all" | "one";

export interface TransportProps {
  playing: boolean;
  onPlayPause: () => void;
  onPrevious?: (() => void) | undefined;
  onNext?: (() => void) | undefined;
  size?: "md" | "lg";
  /** Shuffle and repeat buttons appear when their handlers are given. */
  shuffle?: boolean | undefined;
  onShuffle?: (() => void) | undefined;
  repeat?: RepeatMode | undefined;
  /** Cycles off → all → one. */
  onRepeat?: (() => void) | undefined;
  /** A live station: the main button stops instead of pausing. */
  live?: boolean | undefined;
  /** Stops a live station; falls back to `onPlayPause`. */
  onStop?: (() => void) | undefined;
  /** While following a station live, only play and pause are left. */
  follow?: StationFollow | null | undefined;
  /** Nothing can be controlled right now, e.g. an output that hasn't answered yet. */
  disabled?: boolean | undefined;
}

const REPEAT_LABEL: Record<RepeatMode, string> = {
  off: "Repeat: off",
  all: "Repeat: all",
  one: "Repeat: this track",
};

export function Transport({
  playing,
  onPlayPause,
  onPrevious,
  onNext,
  size = "md",
  shuffle = false,
  onShuffle,
  repeat = "off",
  onRepeat,
  live = false,
  onStop,
  follow,
  disabled,
}: TransportProps) {
  const following = !!follow?.live;
  const stop = live && playing;
  const iconSize = size === "lg" ? 26 : 20;
  const small = size === "lg" ? 22 : 17;
  return (
    <div className="ta-transport" data-size={size}>
      {onShuffle && !following && (
        <IconButton
          label={shuffle ? "Shuffle: on" : "Shuffle: off"}
          icon={<Shuffle size={small} />}
          pressed={shuffle}
          disabled={disabled}
          onClick={onShuffle}
          className="ta-transport__mode"
        />
      )}
      {!following && (
        <IconButton
          label="Previous"
          icon={<SkipBack size={iconSize} />}
          disabled={disabled}
          onClick={onPrevious}
        />
      )}
      <IconButton
        label={stop ? "Stop" : playing ? "Pause" : "Play"}
        icon={
          stop ? (
            <Square size={iconSize - 4} fill="currentColor" />
          ) : playing ? (
            <Pause size={iconSize} />
          ) : (
            <Play size={iconSize} />
          )
        }
        variant="primary"
        size="lg"
        disabled={disabled}
        onClick={stop ? (onStop ?? onPlayPause) : onPlayPause}
      />
      {!following && (
        <IconButton
          label="Next"
          icon={<SkipForward size={iconSize} />}
          disabled={disabled}
          onClick={onNext}
        />
      )}
      {onRepeat && !following && (
        <IconButton
          label={REPEAT_LABEL[repeat]}
          icon={repeat === "one" ? <Repeat1 size={small} /> : <Repeat size={small} />}
          pressed={repeat !== "off"}
          disabled={disabled}
          onClick={onRepeat}
          className="ta-transport__mode"
        />
      )}
    </div>
  );
}

/** Three copies of one path (all bars, the buffered part, the played part) let CSS reveal
 * progress without rebuilding hundreds of bars at every playback tick. The range input
 * handles seeking. */
function Waveform({ peaks }: { peaks: number[] }) {
  const shape = useMemo(
    () =>
      peaks
        .map((value, i) => {
          const peak = Math.max(5, Math.sqrt(value / 255) * 48);
          return `M${i + 0.5} ${50 - peak}v${peak * 2}`;
        })
        .join(""),
    [peaks],
  );
  return (
    <span className="ta-waveform" aria-hidden="true">
      <svg viewBox={`0 0 ${peaks.length} 100`} preserveAspectRatio="none">
        <path d={shape} />
        <path d={shape} />
        <path d={shape} />
      </svg>
      <span className="ta-waveform__cursor" />
    </span>
  );
}

export interface SeekBarProps {
  waveform?: number[] | undefined;
  position: number;
  duration: number;
  onSeek: (sec: number) => void;
  seeking?: boolean | undefined;
  buffered?: number | undefined;
  /** The passage marked for looping. */
  loop?: LoopMarkers | null | undefined;
  /** Where chapters begin, in seconds. */
  chapters?: number[] | undefined;
  disabled?: boolean | undefined;
}

/** Half the native thumb: the painted rail and waveform are inset by it, like the thumb's travel. */
const SEEK_INSET = 7;

/** Dragging previews the position and seeks once, on release. The position comes from the pointer,
 * not from the native slider: capturing the pointer stops WebKitGTK's own thumb drag, and the
 * native steps are whole seconds. The range input stays for the keyboard and screen readers. */
export function SeekBar({
  position,
  duration,
  onSeek,
  waveform,
  seeking,
  buffered,
  loop,
  chapters,
  disabled,
}: SeekBarProps) {
  const pointer = useRef<number | null>(null);
  /** The mouse whose release got lost. */
  const lost = useRef<number | null>(null);
  const [preview, setPreview] = useState<number | null>(null);
  const shown = preview ?? position;
  const cancel = () => {
    pointer.current = null;
    setPreview(null);
  };
  const at = (e: MouseEvent<HTMLInputElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const travel = box.width - 2 * SEEK_INSET;
    if (travel <= 0) return position;
    return duration * Math.max(0, Math.min(1, (e.clientX - box.left - SEEK_INSET) / travel));
  };
  const input = (
    <Slider
      label="Seek"
      value={shown}
      max={duration}
      disabled={disabled || duration <= 0}
      onChange={(value) => {
        if (pointer.current === null) onSeek(value);
      }}
      onMouseDown={(e) => {
        // No native thumb drag next to ours: it would miss the release and go on by itself.
        e.preventDefault();
        e.currentTarget.focus({ preventScroll: true });
        // WebKitGTK still counts a lost button as pressed and sends no pointerdown for this one.
        if (lost.current === null || e.button !== 0) return;
        pointer.current = lost.current;
        lost.current = null;
        setPreview(at(e));
      }}
      onPointerDown={(e) => {
        if (!e.isPrimary || e.button !== 0) return;
        pointer.current = e.pointerId;
        lost.current = null;
        e.currentTarget.setPointerCapture?.(e.pointerId);
        setPreview(at(e));
      }}
      onPointerMove={(e) => {
        if (pointer.current !== e.pointerId) return;
        // The release can get lost, such as outside the window. Don't follow a mouse that
        // isn't pressed.
        if (e.pointerType === "mouse" && !(e.buttons & 1)) {
          lost.current = e.pointerId;
          cancel();
        } else setPreview(at(e));
      }}
      onPointerUp={(e) => {
        if (pointer.current !== e.pointerId) return;
        const value = at(e);
        cancel();
        onSeek(value);
      }}
      onPointerCancel={(e) => {
        if (pointer.current === e.pointerId) cancel();
      }}
      onLostPointerCapture={(e) => {
        if (pointer.current === e.pointerId) cancel();
      }}
      valueText={`${formatDuration(shown)} of ${formatDuration(duration)}${buffered === undefined ? "" : `, buffered to about ${formatDuration(Math.min(duration, buffered))}`}`}
    />
  );
  return (
    <div
      className="ta-seek"
      aria-busy={seeking || undefined}
      data-scrubbing={preview !== null || undefined}
      style={
        {
          "--seek-fill": `${duration > 0 ? Math.max(0, Math.min(100, (100 * shown) / duration)) : 0}%`,
          "--buffer-end": `${buffered !== undefined && duration > 0 ? Math.max(0, Math.min(100, (100 * buffered) / duration)) : 0}%`,
        } as CSSProperties
      }
    >
      <span className="ta-data ta-secondary">{formatDuration(shown)}</span>
      <span className="ta-seek__control">
        {input}
        {waveform?.length ? (
          <Waveform peaks={waveform} />
        ) : (
          <span className="ta-seek__rail" aria-hidden="true">
            <span className="ta-seek__thumb" />
          </span>
        )}
        {chapters && duration > 0 && (
          <span className="ta-seek__marks" aria-hidden="true">
            {chapters.map(
              // The start of the track needs no mark.
              (at) =>
                at > 0 &&
                at < duration && (
                  <span key={at} style={{ insetInlineStart: `${(100 * at) / duration}%` }} />
                ),
            )}
          </span>
        )}
        {loop && <LoopRange markers={loop} duration={duration} />}
      </span>
      <span className="ta-data ta-secondary">{formatDuration(duration)}</span>
    </div>
  );
}

/** Format + trace, as a button that opens the full Signal Path. */
export function SignalButton({
  path,
  onOpen,
  run,
  compact = false,
}: {
  path: SignalPath;
  /** What is playing; light runs along the trace when it changes. */
  run?: string | number | undefined;
  onOpen?: (() => void) | undefined;
  /** Trace only; the format stays in the accessible name. */
  compact?: boolean;
}) {
  const lastFormat = [...path.stages]
    .reverse()
    .map((s) => s.input ?? s.output)
    .find((f) => f !== null);
  const fmt = lastFormat ? formatAudio(lastFormat) : "—";
  return (
    <button
      type="button"
      className="ta-signal-button"
      onClick={onOpen}
      aria-haspopup="dialog"
      aria-label={`Signal path: ${STATUS_LABEL[overallStatus(path)]}, ${fmt}. Show details`}
    >
      <SignalTrace path={path} run={run} />
      {!compact && <span className="ta-data">{fmt}</span>}
    </button>
  );
}

/** In place of the seek bar for a live station: it can't seek and has no end. */
export function LiveBar({
  detail,
  className,
}: {
  detail?: string | undefined;
  className?: string;
}) {
  return (
    <div className={cx("ta-live", className)}>
      <span className="ta-live__dot" aria-hidden="true" />
      <span className="ta-label">Live</span>
      {detail && <span className="ta-live__detail ta-secondary">{detail}</span>}
    </div>
  );
}

export interface PositionBarProps extends SeekBarProps {
  /** A live radio stream, which has no position. */
  live?: boolean | undefined;
  follow?: StationFollow | null | undefined;
}

/**
 * Where the music is: the seek bar, or Live for a stream or a followed station. A followed
 * station names itself and offers Leave; after a private pause, Rejoin live.
 */
export function PositionBar({ live, follow, ...seek }: PositionBarProps) {
  if (follow?.live) {
    return (
      <div className="ta-follow">
        <LiveBar detail={follow.name} />
        {follow.onLeave && (
          <Button
            size="sm"
            variant="ghost"
            aria-label={`Leave ${follow.name}`}
            onClick={follow.onLeave}
          >
            Leave
          </Button>
        )}
      </div>
    );
  }
  if (live) return <LiveBar />;
  if (!follow?.onRejoin) return <SeekBar {...seek} />;
  return (
    <div className="ta-follow" data-away="">
      <SeekBar {...seek} />
      <Button
        size="sm"
        icon={<RadioIcon size={14} />}
        title={`Catch up with ${follow.name}`}
        onClick={follow.onRejoin}
      >
        Rejoin live
      </Button>
    </div>
  );
}

export interface PlayerBarProps extends Omit<TransportProps, "size"> {
  waveform?: number[] | undefined;
  buffered?: number | undefined;
  /** The passage marked for looping, drawn on the seek bar. */
  loop?: LoopMarkers | null | undefined;
  /** Where chapters begin, in seconds, marked on the seek bar. */
  chapters?: number[] | undefined;
  track: NowPlayingTrack;
  /** What's happening instead of plain playback, e.g. "Buffering…"; takes the artist's place. */
  status?: string | undefined;
  /** The heart for the current track. */
  favourite?: FavouriteState | undefined;
  position: number;
  onSeek: (sec: number) => void;
  /** Volume, 0–100. Leave out where the output has no adjustable level. */
  volume?: number | undefined;
  onVolume?: ((v: number) => void) | undefined;
  /** Mute state; leave out when the output can't mute. */
  muted?: boolean | undefined;
  onMuted?: ((muted: boolean) => void) | undefined;
  /** Slider name, e.g. "Group volume" for a Sonos group. Defaults to "Volume". */
  volumeLabel?: string | undefined;
  volumeDisabled?: boolean | undefined;
  /** Playing on a receiver: the output name stays visible in narrow windows. */
  casting?: boolean | undefined;
  signalPath: SignalPath;
  onOpenSignalPath?: () => void;
  /** Name of the output device, e.g. "USB DAC" or "Living room (UPnP)". */
  outputName: string;
  /** Makes the output name a button, e.g. to choose another device. */
  onOpenOutput?: (() => void) | undefined;
  className?: string;
  /** Opens the dedicated Now Playing view. */
  onOpenNowPlaying?: () => void;
  /** Desktop: opens the mini player window. */
  onOpenMini?: (() => void) | undefined;
  artTransitionName?: string | undefined;
  /** Lights the bar with a blurred copy of the cover, moved by `visualizer` when given. */
  glow?: boolean | undefined;
  visualizer?: VisualizerSource | null | undefined;
}

/** Desktop player bar: a floating thick-glass slab along the bottom edge. */
export function PlayerBar(props: PlayerBarProps) {
  const { track, position, onSeek, volume, onVolume, signalPath, onOpenSignalPath, outputName } =
    props;
  const glowBox = useRef<HTMLSpanElement>(null);
  useReactiveGlow(glowBox, props.glow ? props.visualizer : undefined, 30);
  return (
    <Glass
      as="footer"
      level="thick"
      className={cx("ta-player-bar", props.className)}
      data-casting={props.casting || undefined}
      aria-label="Player"
    >
      {props.glow && (
        // Clipped to the bar's rounded edge; under the controls, inside the glass.
        <span ref={glowBox} className="ta-player-bar__glow" aria-hidden="true">
          <img src={track.artUrl ?? generatedCover(`${track.artist} — ${track.album}`)} alt="" />
        </span>
      )}
      <button
        type="button"
        className="ta-player-bar__track"
        onClick={props.onOpenNowPlaying}
        disabled={!props.onOpenNowPlaying}
        aria-label={`${track.title} by ${track.artist}. Open now playing`}
      >
        {/* A view transition lifts the named cover out of the bar until it lands, so a copy
            underneath keeps the bar's place filled while Now playing closes. */}
        <span className="ta-player-bar__art">
          <CoverOrRecord idle={track.idle} className="ta-turntable--small">
            <Artwork
              className="ta-player-bar__art-rest"
              src={track.artUrl}
              seed={`${track.artist} — ${track.album}`}
              alt=""
              size={56}
            />
            <Artwork
              src={track.artUrl}
              seed={`${track.artist} — ${track.album}`}
              alt=""
              size={56}
              transitionName={props.artTransitionName}
            />
          </CoverOrRecord>
        </span>
        <span className="ta-player-bar__titles">
          <span className="ta-player-bar__title">{track.title}</span>
          <span className="ta-secondary">{props.status ?? track.artist}</span>
        </span>
      </button>
      <div className="ta-player-bar__center">
        <Transport {...props} live={track.live} />
        <PositionBar
          key={track.id}
          live={track.live}
          follow={props.follow}
          waveform={props.waveform}
          position={position}
          duration={track.durationSec}
          onSeek={onSeek}
          buffered={props.buffered}
          loop={props.loop}
          chapters={props.chapters}
          disabled={props.disabled}
        />
      </div>
      <div className="ta-player-bar__end">
        {props.favourite && <FavouriteButton {...props.favourite} />}
        <SignalButton path={signalPath} onOpen={onOpenSignalPath} run={track.id} />
        {props.onOpenOutput ? (
          <IconButton
            className="ta-player-bar__output-button"
            label={`Output: ${outputName}. Choose another`}
            icon={props.casting ? <Cast size={18} /> : <Speaker size={18} />}
            aria-haspopup="dialog"
            onClick={props.onOpenOutput}
          />
        ) : (
          <span className="ta-player-bar__output ta-secondary" title={outputName}>
            {outputName}
          </span>
        )}
        {props.onOpenMini && (
          <IconButton
            className="ta-player-bar__mini"
            label="Open mini player"
            icon={<PictureInPicture2 size={18} />}
            onClick={props.onOpenMini}
          />
        )}
        {onVolume && volume !== undefined && (
          <VolumeControl
            level={volume}
            onLevel={onVolume}
            muted={props.muted}
            onMuted={props.onMuted}
            label={props.volumeLabel}
            disabled={props.volumeDisabled}
          />
        )}
      </div>
    </Glass>
  );
}

export interface MiniPlayerProps {
  track: NowPlayingTrack;
  /** What's happening instead of plain playback, e.g. "Buffering…"; takes the artist's place. */
  status?: string | undefined;
  disabled?: boolean | undefined;
  playing: boolean;
  position: number;
  onPlayPause: () => void;
  onExpand: () => void;
  signalPath: SignalPath;
  artTransitionName?: string | undefined;
  /** A receiver's volume button, beside play/pause. */
  volume?: ReactNode;
  /** Stops a live station; falls back to `onPlayPause`. */
  onStop?: (() => void) | undefined;
  /** A scheduled station: its name shows with Live, or Rejoin live after a private pause. */
  follow?: StationFollow | null | undefined;
}

/** Mobile mini player, docked above the tab bar. Tapping the track expands Now Playing. */
export function MiniPlayer({
  track,
  status,
  disabled,
  playing,
  position,
  onPlayPause,
  onExpand,
  signalPath,
  artTransitionName,
  volume,
  onStop,
  follow,
}: MiniPlayerProps) {
  const stop = !!track.live && playing;
  const pct = track.durationSec ? (position / track.durationSec) * 100 : 0;
  return (
    <Glass level="thick" className="ta-mini-player" aria-label="Player">
      <button type="button" className="ta-mini-player__expand" onClick={onExpand}>
        <CoverOrRecord idle={track.idle} className="ta-turntable--small">
          <Artwork
            src={track.artUrl}
            seed={`${track.artist} — ${track.album}`}
            alt=""
            size="var(--ta-space-10)"
            transitionName={artTransitionName}
          />
        </CoverOrRecord>
        <span className="ta-mini-player__titles">
          <span className="ta-mini-player__title">{track.title}</span>
          <span className="ta-secondary">
            {status ?? (follow?.live ? `Live · ${follow.name}` : track.artist)}
          </span>
        </span>
        <span className="ta-visually-hidden">Open now playing</span>
      </button>
      <SignalTrace path={signalPath} className="ta-mini-player__trace" run={track.id} />
      {volume}
      {follow?.onRejoin && !follow.live && (
        <IconButton
          label={`Rejoin ${follow.name} live`}
          icon={<RadioIcon size={20} />}
          onClick={follow.onRejoin}
        />
      )}
      <IconButton
        label={stop ? "Stop" : playing ? "Pause" : "Play"}
        icon={
          stop ? (
            <Square size={18} fill="currentColor" />
          ) : playing ? (
            <Pause size={22} />
          ) : (
            <Play size={22} />
          )
        }
        size="lg"
        disabled={disabled}
        onClick={stop ? (onStop ?? onPlayPause) : onPlayPause}
      />
      {!track.live && (
        <span
          className="ta-mini-player__progress"
          style={{ width: `${pct}%` }}
          aria-hidden="true"
        />
      )}
    </Glass>
  );
}

export interface NowPlayingProps extends Omit<TransportProps, "size"> {
  track: NowPlayingTrack;
  position: number;
  onSeek: (sec: number) => void;
  signalPath: SignalPath;
  onOpenSignalPath?: () => void;
}

/**
 * Now Playing. Stacks vertically in narrow containers (phones) and sits
 * side by side in wide ones, using container queries rather than viewport size.
 */
export function NowPlaying(props: NowPlayingProps) {
  const { track, position, onSeek, signalPath, onOpenSignalPath } = props;
  return (
    <section className="ta-now-playing" aria-label="Now playing">
      <div className="ta-now-playing__layout">
        <Artwork
          src={track.artUrl}
          seed={`${track.artist} — ${track.album}`}
          alt={`Cover of ${track.album}`}
          glow
          className="ta-now-playing__art"
        />
        <div className="ta-now-playing__body">
          <div className="ta-now-playing__titles">
            <h1 className="ta-display">{track.title}</h1>
            <p className="ta-now-playing__artist">{track.artist}</p>
            <p className="ta-secondary">{track.album}</p>
          </div>
          <SeekBar position={position} duration={track.durationSec} onSeek={onSeek} />
          <Transport {...props} size="lg" />
          <SignalButton path={signalPath} onOpen={onOpenSignalPath} />
        </div>
      </div>
    </section>
  );
}
