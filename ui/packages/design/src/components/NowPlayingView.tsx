import { useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { ChevronDown, ListMusic, Info, MicVocal } from "lucide-react";
import type { ArtPalette } from "../art/palette";
import { artStyle } from "../art/palette";
import type { Lyrics, TrackDetailsData } from "../types/player";
import type { SignalPath } from "../types/signalPath";
import { cx } from "../util";
import { useSwipe } from "../useSwipe";
import { ImmersiveBackdrop } from "./Ambient";
import { Artwork } from "./Artwork";
import { IconButton } from "./Button";
import { Dialog } from "./Dialog";
import { Glass } from "./Glass";
import { LyricsView } from "./Lyrics";
import { SeekBar, SignalButton, Transport, type NowPlayingTrack } from "./Player";
import { SignalPathPanel } from "./SignalPath";
import { Tabs } from "./Tabs";
import { TrackDetails } from "./Details";

export type NowPlayingTab = "lyrics" | "queue" | "details" | "signal";

interface Shared {
  track: NowPlayingTrack;
  palette?: ArtPalette | null | undefined;
  playing: boolean;
  position: number;
  signalPath: SignalPath;
  lyrics: Lyrics | null;
  details: TrackDetailsData;
  /** The queue view, rendered by the caller (it owns the queue state). */
  queue: ReactNode;
  onSeek: (sec: number) => void;
  onClose: () => void;
  /** view-transition-name for the cover, matching the player bar or mini player. */
  artTransitionName?: string | undefined;
}

function Titles({ track, size }: { track: NowPlayingTrack; size: "lg" | "md" }) {
  return (
    <div className="ta-np-titles" data-size={size}>
      <h1 className="ta-display">{track.title}</h1>
      <p className="ta-np-titles__artist">
        {track.artist} · {track.album}
      </p>
    </div>
  );
}

export type NowPlayingViewProps = Shared & {
  tab: NowPlayingTab;
  onTabChange: (tab: NowPlayingTab) => void;
};

/**
 * Desktop: the dedicated current-track view. Fills the content area above the
 * player bar, which keeps the transport controls.
 */
export function NowPlayingView(props: NowPlayingViewProps) {
  const {
    track,
    palette,
    playing,
    position,
    signalPath,
    lyrics,
    details,
    queue,
    onSeek,
    onClose,
    tab,
    onTabChange,
  } = props;
  return (
    <section
      className={cx("ta-np-view", "ta-art")}
      style={artStyle(palette ?? null)}
      aria-label="Now playing"
    >
      <ImmersiveBackdrop src={track.artUrl} playing={playing} />
      <header className="ta-np-view__bar">
        <IconButton
          label="Close now playing"
          icon={<ChevronDown size={22} />}
          variant="glass"
          onClick={onClose}
        />
      </header>
      <div className="ta-np-view__stage">
        <Artwork
          src={track.artUrl}
          seed={`${track.artist} — ${track.album}`}
          alt={`Cover of ${track.album}`}
          glow
          className="ta-np-view__art"
          transitionName={props.artTransitionName}
        />
        <Titles track={track} size="lg" />
      </div>
      <Glass level="regular" className="ta-np-view__panel">
        <Tabs
          label="Track information"
          value={tab}
          onChange={onTabChange}
          tabs={[
            {
              id: "lyrics",
              label: "Lyrics",
              content: (
                <LyricsView
                  lyrics={lyrics}
                  positionMs={position * 1000}
                  onSeek={(ms) => onSeek(ms / 1000)}
                />
              ),
            },
            { id: "queue", label: "Queue", content: queue },
            {
              id: "details",
              label: "Details",
              content: <TrackDetails details={details} signalPath={signalPath} />,
            },
            {
              id: "signal",
              label: "Signal path",
              content: <SignalPathPanel path={signalPath} hideLabel />,
            },
          ]}
        />
      </Glass>
    </section>
  );
}

export type MobileNowPlayingProps = Shared & {
  open?: boolean;
  queueIndex?: number;
  seeking?: boolean;
  buffered?: number | undefined;
  onSwipePrevious?: () => void;
  onPlayPause: () => void;
  onPrevious?: () => void;
  onNext?: () => void;
};

/**
 * Mobile: full-screen Now Playing. Swipe down on the top area (or use the
 * close button) to dismiss. Lyrics take the place of the cover; queue and
 * details open as sheets.
 */
export function MobileNowPlaying(props: MobileNowPlayingProps) {
  const open = props.open ?? true;
  const [present, setPresent] = useState(open);
  const [pull, setPull] = useState(0);
  const section = useRef<HTMLElement>(null);
  if (open && !present) setPresent(true);
  useLayoutEffect(() => {
    if (!props.open) return;
    const previous = document.activeElement;
    section.current
      ?.querySelector<HTMLButtonElement>(".ta-np-mobile__grab")
      ?.focus({ preventScroll: true });
    return () => {
      if (previous instanceof HTMLElement && previous.isConnected)
        previous.focus({ preventScroll: true });
    };
  }, [props.open]);
  return (
    <section
      ref={section}
      className="ta-np-mobile ta-art"
      aria-label="Now playing"
      aria-hidden={!open}
      inert={!open}
      data-open={open}
      data-dragging={(open && pull > 0) || undefined}
      style={{ ...artStyle(props.palette ?? null), "--player-pull": `${pull}px` } as CSSProperties}
      onTransitionEnd={(e) => {
        if (!open && e.target === e.currentTarget && e.propertyName === "transform")
          setPresent(false);
      }}
    >
      {(present || open) && <MobilePlayerContent {...props} onPull={setPull} />}
    </section>
  );
}

function MobilePlayerContent(props: MobileNowPlayingProps & { onPull: (dy: number) => void }) {
  const { track, playing, position, signalPath, lyrics, details, queue, onSeek, onClose, onPull } =
    props;
  const [showLyrics, setShowLyrics] = useState(false);
  const [sheet, setSheet] = useState<"queue" | "details" | "signal" | null>(null);
  const [slide, setSlide] = useState(0);
  const [requested, setRequested] = useState(1);
  const key = JSON.stringify([
    props.queueIndex,
    track.id ?? [track.title, track.artist, track.album],
  ]);
  const [change, setChange] = useState({
    key,
    track,
    index: props.queueIndex,
    previous: null as NowPlayingTrack | null,
    direction: 1,
  });
  if (change.key !== key) {
    const movement = (props.queueIndex ?? 0) - (change.index ?? 0);
    setChange({
      key,
      track,
      index: props.queueIndex,
      previous: change.track,
      direction: Math.sign(movement) || requested,
    });
  }
  const skip = (direction: number, action?: () => void) => {
    setRequested(direction);
    action?.();
  };
  const dismiss = useSwipe({ down: onClose, onPull });
  const cover = useSwipe({
    down: onClose,
    onPull,
    onSlide: setSlide,
    left: props.onNext ? () => skip(1, props.onNext) : undefined,
    right:
      props.onPrevious || props.onSwipePrevious
        ? () => skip(-1, props.onSwipePrevious ?? props.onPrevious)
        : undefined,
  });
  const motion = {
    "--track-enter-x": change.direction > 0 ? "35%" : "-35%",
    "--track-exit-x": change.direction > 0 ? "-35%" : "35%",
    "--track-drag": `${slide * 0.35}px`,
  } as CSSProperties;
  const artwork = (t: NowPlayingTrack, old: boolean) => (
    <Artwork
      src={t.artUrl}
      seed={`${t.artist} — ${t.album}`}
      alt={old ? "" : `Cover of ${t.album}`}
      glow
      className="ta-np-mobile__art"
      transitionName={showLyrics || old ? undefined : props.artTransitionName}
    />
  );

  return (
    <>
      <ImmersiveBackdrop src={track.artUrl} playing={playing} />
      <button
        type="button"
        aria-label="Close now playing"
        onClick={onClose}
        className="ta-np-mobile__grab"
        {...dismiss}
      >
        <span className="ta-np-mobile__grabber" aria-hidden="true" />
      </button>
      <div
        className="ta-np-mobile__main"
        data-cover={!showLyrics || undefined}
        {...(!showLyrics ? cover : {})}
      >
        <div
          className="ta-np-mobile__cover"
          inert={showLyrics}
          aria-hidden={showLyrics}
          style={motion}
        >
          <div className="ta-track-swap" key={key} data-changing={!!change.previous || undefined}>
            {change.previous && (
              <div className="ta-track-swap__old" aria-hidden="true">
                {artwork(change.previous, true)}
              </div>
            )}
            <div className="ta-track-swap__new">{artwork(track, false)}</div>
          </div>
        </div>
        <Glass
          level="thin"
          className="ta-np-mobile__lyrics"
          inert={!showLyrics}
          aria-hidden={!showLyrics}
        >
          <LyricsView
            lyrics={lyrics}
            positionMs={position * 1000}
            onSeek={(ms) => onSeek(ms / 1000)}
          />
        </Glass>
      </div>
      <div className="ta-np-mobile__title" {...dismiss} style={motion}>
        <div className="ta-track-swap" key={key} data-changing={!!change.previous || undefined}>
          {change.previous && (
            <div className="ta-track-swap__old" aria-hidden="true">
              <Titles track={change.previous} size="md" />
            </div>
          )}
          <div
            className="ta-track-swap__new"
            onAnimationEnd={(e) => {
              if (e.target === e.currentTarget && e.animationName === "ta-track-in")
                setChange((c) => (c.key === key ? { ...c, previous: null } : c));
            }}
          >
            <Titles track={track} size="md" />
          </div>
        </div>
      </div>
      <Glass level="thin" className="ta-np-mobile__controls">
        <SeekBar
          key={track.id ?? `${track.title}/${track.album}`}
          position={position}
          duration={track.durationSec}
          onSeek={onSeek}
          scrubOnRelease
          seeking={props.seeking}
          buffered={props.buffered}
        />
        <Transport
          playing={playing}
          onPlayPause={props.onPlayPause}
          onPrevious={props.onPrevious ? () => skip(-1, props.onPrevious) : undefined}
          onNext={props.onNext ? () => skip(1, props.onNext) : undefined}
          size="lg"
        />
        <div className="ta-np-mobile__signal">
          <SignalButton path={signalPath} onOpen={() => setSheet("signal")} />
        </div>
        <div className="ta-np-mobile__actions">
          <IconButton
            label="Lyrics"
            icon={<MicVocal size={20} />}
            pressed={showLyrics}
            onClick={() => setShowLyrics((v) => !v)}
          />
          <IconButton
            label="Queue"
            icon={<ListMusic size={20} />}
            onClick={() => setSheet("queue")}
          />
          <IconButton
            label="Details"
            icon={<Info size={20} />}
            onClick={() => setSheet("details")}
          />
        </div>
      </Glass>
      <Dialog
        open={sheet === "queue"}
        onClose={() => setSheet(null)}
        title="Queue"
        variant="sheet"
        swipeToClose
      >
        {queue}
      </Dialog>
      <Dialog
        open={sheet === "details"}
        onClose={() => setSheet(null)}
        title="Details"
        variant="sheet"
        swipeToClose
      >
        <TrackDetails details={details} signalPath={signalPath} />
      </Dialog>
      <Dialog
        open={sheet === "signal"}
        onClose={() => setSheet(null)}
        title="Signal path"
        variant="sheet"
        swipeToClose
      >
        <SignalPathPanel path={signalPath} hideLabel />
      </Dialog>
    </>
  );
}
