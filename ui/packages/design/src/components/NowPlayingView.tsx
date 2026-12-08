import { useState, type CSSProperties, type ReactNode } from "react";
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
  const { track, palette, playing, position, signalPath, lyrics, details, queue, onSeek, onClose } =
    props;
  const [showLyrics, setShowLyrics] = useState(false);
  const [sheet, setSheet] = useState<"queue" | "details" | "signal" | null>(null);
  const [pull, setPull] = useState(0);
  const dismiss = useSwipe({ down: onClose, onPull: setPull });
  const cover = useSwipe({
    down: onClose,
    onPull: setPull,
    left: props.onNext,
    right: props.onSwipePrevious ?? props.onPrevious,
  });

  const style = {
    ...artStyle(palette ?? null),
    transform: pull ? `translateY(${pull}px)` : undefined,
    transition: pull ? "none" : undefined,
  } as CSSProperties;

  return (
    <section className="ta-np-mobile ta-art" style={style} aria-label="Now playing">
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
        <div className="ta-np-mobile__cover" inert={showLyrics} aria-hidden={showLyrics}>
          <Artwork
            key={track.artUrl ?? track.album}
            src={track.artUrl}
            seed={`${track.artist} — ${track.album}`}
            alt={`Cover of ${track.album}`}
            glow
            className="ta-np-mobile__art"
            transitionName={showLyrics ? undefined : props.artTransitionName}
          />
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
      <div className="ta-np-mobile__title" {...dismiss}>
        <Titles track={track} size="md" />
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
          onPrevious={props.onPrevious}
          onNext={props.onNext}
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
      <Dialog open={sheet === "queue"} onClose={() => setSheet(null)} title="Queue" variant="sheet">
        {queue}
      </Dialog>
      <Dialog
        open={sheet === "details"}
        onClose={() => setSheet(null)}
        title="Details"
        variant="sheet"
      >
        <TrackDetails details={details} signalPath={signalPath} />
      </Dialog>
      <Dialog
        open={sheet === "signal"}
        onClose={() => setSheet(null)}
        title="Signal path"
        variant="sheet"
      >
        <SignalPathPanel path={signalPath} hideLabel />
      </Dialog>
    </section>
  );
}
