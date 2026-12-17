import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
  type RefObject,
} from "react";
import { AudioLines, ChevronDown, ListMusic, Info, MicVocal } from "lucide-react";
import type { ArtPalette } from "../art/palette";
import { artStyle } from "../art/palette";
import type { Lyrics, TrackDetailsData } from "../types/player";
import type { SignalPath } from "../types/signalPath";
import { cx } from "../util";
import { useSwipe } from "../useSwipe";
import { useMaterials } from "../materials";
import { useCoverTilt } from "../tilt";
import { ImmersiveBackdrop } from "./Ambient";
import { Artwork, generatedCover } from "./Artwork";
import { IconButton } from "./Button";
import { Dialog } from "./Dialog";
import { FavouriteButton, type FavouriteState } from "./Favourite";
import { Glass } from "./Glass";
import { LyricsView } from "./Lyrics";
import {
  LiveBar,
  SeekBar,
  SignalButton,
  Transport,
  type NowPlayingTrack,
  type RepeatMode,
} from "./Player";
import { SignalPathPanel } from "./SignalPath";
import { Tabs } from "./Tabs";
import { TrackDetails } from "./Details";
import type { VisualizerSource } from "../visualizer/types";
import { Visualizer } from "../visualizer/Visualizer";
import { useReactiveGlow } from "../visualizer/glow";

export type NowPlayingTab = "lyrics" | "queue" | "details" | "signal" | "visualizer";

interface Shared {
  track: NowPlayingTrack;
  /** The heart for the current track. */
  favourite?: FavouriteState | undefined;
  /** The sleep timer button, when the app has one. */
  sleepTimer?: ReactNode;
  /** Listening room and detached visualizer buttons when available. */
  viewActions?: ReactNode;
  /** Phones: a receiver's volume button, shown beside the Signal Path. */
  volume?: ReactNode;
  /** Stops a live station; falls back to pausing. */
  onStop?: (() => void) | undefined;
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
  /**
   * Frames for the visualizer and the reactive cover glow. `null` while the music plays
   * elsewhere (casting); leave it out where there is no local engine.
   */
  visualizer?: VisualizerSource | null | undefined;
}

function Titles({
  track,
  size,
  favourite,
}: {
  track: NowPlayingTrack;
  size: "lg" | "md";
  favourite?: FavouriteState | undefined;
}) {
  return (
    <div className="ta-np-titles" data-size={size}>
      <div className="ta-np-titles__row">
        <h1 className="ta-display">{track.title}</h1>
        {favourite && <FavouriteButton {...favourite} />}
      </div>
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
  const view = useRef<HTMLElement>(null);
  useCoverTilt(view, "pointer");
  useReactiveGlow(view, props.visualizer);
  const hasVisualizer = props.visualizer !== undefined;
  return (
    <section
      ref={view}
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
        <div className="ta-np-view__actions">
          {props.viewActions}
          {props.sleepTimer}
        </div>
      </header>
      <div className="ta-np-view__stage">
        {/* Sized from the space left beside the panel, so the cover and title
            always fit the window together. */}
        <div className="ta-np-view__cover">
          <Artwork
            src={track.artUrl}
            seed={`${track.artist} — ${track.album}`}
            alt={`Cover of ${track.album}`}
            glow
            className="ta-np-view__art ta-tilt"
            transitionName={props.artTransitionName}
          />
        </div>
        <Titles track={track} size="lg" favourite={props.favourite} />
      </div>
      <Glass level="regular" className="ta-np-view__panel">
        <Tabs
          label="Track information"
          value={
            (!hasVisualizer && tab === "visualizer") || (track.live && tab === "lyrics")
              ? "queue"
              : tab
          }
          onChange={onTabChange}
          tabs={[
            // A live station has no lyrics.
            ...(track.live
              ? []
              : [
                  {
                    id: "lyrics" as const,
                    label: "Lyrics",
                    content: (
                      <LyricsView
                        lyrics={lyrics}
                        positionMs={position * 1000}
                        onSeek={(ms) => onSeek(ms / 1000)}
                      />
                    ),
                  },
                ]),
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
            ...(hasVisualizer
              ? [
                  {
                    id: "visualizer" as const,
                    label: "Visualizer",
                    content: (
                      <Visualizer
                        source={props.visualizer ?? null}
                        pickers="inline"
                        active={tab === "visualizer"}
                      />
                    ),
                  },
                ]
              : []),
          ]}
        />
      </Glass>
    </section>
  );
}

export type MobileNowPlayingProps = Shared & {
  /**
   * The screen underneath. It sits out of focus while the player covers it and
   * sharpens as the player is pulled or sent away. Give it the class `ta-np-behind`.
   */
  behind?: RefObject<HTMLElement | null> | undefined;
  open?: boolean;
  queueIndex?: number;
  previousTrack?: NowPlayingTrack | null | undefined;
  nextTrack?: NowPlayingTrack | null | undefined;
  seeking?: boolean;
  buffered?: number | undefined;
  onSwipePrevious?: () => void;
  onPlayPause: () => void;
  onPrevious?: () => void;
  onNext?: () => void;
  shuffle?: boolean | undefined;
  onShuffle?: (() => void) | undefined;
  repeat?: RepeatMode | undefined;
  onRepeat?: (() => void) | undefined;
};

/** Comfortably longer than the slowest transition (motion.duration.slow). */
const SETTLE_MS = 600;

/**
 * Mobile: full-screen Now Playing. Swipe down on the top area (or use the
 * close button) to dismiss. Lyrics take the place of the cover; queue and
 * details open as sheets.
 */
export function MobileNowPlaying(props: MobileNowPlayingProps) {
  const open = props.open ?? true;
  const [present, setPresent] = useState(open);
  const section = useRef<HTMLElement>(null);
  const focus = useRef<HTMLDivElement>(null);
  const settle = useRef<ReturnType<typeof setTimeout>>(undefined);
  const wasOpen = useRef(open);
  const { behind } = props;
  if (open && !present) setPresent(true);
  // The blur is only drawn while something moves, never behind a settled player.
  const move = (pull: number | null) => {
    clearTimeout(settle.current);
    const height = section.current?.clientHeight ?? 0;
    for (const el of [section.current, focus.current, behind?.current]) {
      if (!el) continue;
      el.toggleAttribute("data-moving", true);
      el.toggleAttribute("data-dragging", pull !== null);
      if (pull === null) el.style.removeProperty("--player-progress");
      else
        el.style.setProperty(
          "--player-progress",
          (height ? Math.min(1, pull / (height * 0.6)) : 0).toFixed(3),
        );
    }
    section.current?.style.setProperty("--player-pull", `${pull ?? 0}px`);
    if (pull === null)
      settle.current = setTimeout(() => {
        for (const el of [section.current, focus.current, behind?.current])
          el?.removeAttribute("data-moving");
      }, SETTLE_MS);
  };
  const changed = useEffectEvent(() => {
    behind?.current?.toggleAttribute("data-covered", open);
    if (wasOpen.current === open) return;
    wasOpen.current = open;
    move(null);
  });
  useLayoutEffect(() => {
    changed();
  }, [open]);
  // On the first render the screen behind may only be attached after the layout effect.
  useEffect(() => {
    behind?.current?.toggleAttribute("data-covered", open);
  }, [behind, open]);
  useEffect(() => () => clearTimeout(settle.current), []);
  useReactiveGlow(section, open ? props.visualizer : undefined, 30);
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
  const player = (
    <section
      ref={section}
      className="ta-np-mobile ta-art"
      aria-label="Now playing"
      aria-hidden={!open}
      inert={!open}
      data-open={open}
      style={artStyle(props.palette ?? null)}
      onTransitionEnd={(e) => {
        if (!open && e.target === e.currentTarget && e.propertyName === "transform")
          setPresent(false);
      }}
    >
      {(present || open) && (
        <MobilePlayerContent
          {...props}
          onPull={(dy) => {
            if (dy > 0) move(dy);
            else if (section.current?.hasAttribute("data-dragging")) move(null);
          }}
        />
      )}
    </section>
  );
  if (!behind) return player;
  return (
    <>
      <div ref={focus} className="ta-np-focus" data-open={open} aria-hidden="true" />
      {player}
    </>
  );
}

function MobilePlayerContent(props: MobileNowPlayingProps & { onPull: (dy: number) => void }) {
  const { track, playing, position, signalPath, lyrics, details, queue, onSeek, onClose, onPull } =
    props;
  const [face, setFace] = useState<"cover" | "lyrics" | "visualizer">("cover");
  // A live station has no lyrics: the cover shows instead.
  const showLyrics = face === "lyrics" && !track.live;
  const showVisualizer = face === "visualizer";
  const showCover = face === "cover" || (face === "lyrics" && !!track.live);
  const toggle = (next: "lyrics" | "visualizer") => setFace((f) => (f === next ? "cover" : next));
  const [sheet, setSheet] = useState<"queue" | "details" | "signal" | null>(null);
  const coverStrip = useRef<HTMLDivElement>(null);
  const coverBox = useRef<HTMLDivElement>(null);
  const { motionTilt, glow } = useMaterials();
  useCoverTilt(coverBox, motionTilt && showCover ? "motion" : "off");
  const titleStrip = useRef<HTMLDivElement>(null);
  const trackKey = (t: NowPlayingTrack, slot: number) =>
    JSON.stringify([
      props.queueIndex === undefined ? undefined : props.queueIndex + slot,
      t.id ?? [t.title, t.artist, t.album],
    ]);
  const key = trackKey(track, 0);
  const [pending, setPending] = useState<{ from: string; direction: number } | null>(null);
  const offset = pending?.from === key ? pending.direction : 0;
  useEffect(() => {
    if (!offset) return;
    // If playback rejects a skip or the queue changes, settle on the real track.
    const timer = setTimeout(() => setPending(null), 1500);
    return () => clearTimeout(timer);
  }, [offset, key]);

  const slots = [{ key, track, slot: 0 }];
  if (props.previousTrack)
    slots.unshift({ key: trackKey(props.previousTrack, -1), track: props.previousTrack, slot: -1 });
  if (props.nextTrack)
    slots.push({ key: trackKey(props.nextTrack, 1), track: props.nextTrack, slot: 1 });
  // Media controls and queue jumps can select a track outside the three rendered slots.
  const [last, setLast] = useState({
    key,
    track,
    index: props.queueIndex,
    outgoing: null as (typeof slots)[number] | null,
  });
  if (key !== last.key) {
    const direction = Math.sign((props.queueIndex ?? 0) - (last.index ?? 0)) || 1;
    setLast({
      key,
      track,
      index: props.queueIndex,
      outgoing: slots.some((s) => s.key === last.key)
        ? null
        : {
            key: last.key,
            track: last.track,
            slot: -direction,
          },
    });
    if (pending) setPending(null);
  }
  if (last.outgoing) slots.push(last.outgoing);

  const drag = (dx: number, width: number) => {
    const percent = width ? Math.max(-100, Math.min(100, (100 * dx) / width)) : 0;
    for (const strip of [coverStrip.current, titleStrip.current]) {
      strip?.toggleAttribute("data-dragging", width > 0);
      strip?.style.setProperty("--track-drag", `${percent}%`);
    }
  };
  const skip = (direction: number, action?: () => void) => {
    if (offset || !action) return;
    if (direction > 0 ? props.nextTrack : props.previousTrack) setPending({ from: key, direction });
    action();
  };
  const dismiss = useSwipe({ down: onClose, onPull });
  const cover = useSwipe({
    scope: key,
    down: onClose,
    onPull,
    onSlide: drag,
    left:
      !offset && props.nextTrack !== null && props.onNext ? () => skip(1, props.onNext) : undefined,
    right:
      !offset && props.previousTrack !== null && (props.onSwipePrevious || props.onPrevious)
        ? () => skip(-1, props.onSwipePrevious ?? props.onPrevious)
        : undefined,
  });
  const strip = (art: boolean) =>
    slots.map((s) => (
      <div
        key={s.key}
        className="ta-track-slot"
        aria-hidden={s.slot !== 0}
        data-arriving={(s.slot === 0 && !!last.outgoing) || undefined}
        style={
          {
            "--track-slot": s.slot - offset,
            "--track-from": last.outgoing ? -last.outgoing.slot : 0,
          } as CSSProperties
        }
        onAnimationEnd={
          s.slot === 0 && last.outgoing && !art
            ? (e) => {
                if (e.target === e.currentTarget)
                  setLast((state) => (state.key === key ? { ...state, outgoing: null } : state));
              }
            : undefined
        }
      >
        {art ? (
          <Artwork
            src={s.track.artUrl}
            seed={`${s.track.artist} — ${s.track.album}`}
            alt={s.slot === 0 ? `Cover of ${s.track.album}` : ""}
            className={cx("ta-np-mobile__art", s.slot === 0 && "ta-tilt")}
            loading="eager"
            transitionName={s.slot === 0 && showCover ? props.artTransitionName : undefined}
          />
        ) : (
          <Titles
            track={s.track}
            size="md"
            favourite={s.slot === 0 ? props.favourite : undefined}
          />
        )}
      </div>
    ));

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
        data-cover={showCover || undefined}
        data-face={face}
        {...(showCover ? cover : {})}
      >
        <div
          ref={coverBox}
          className="ta-np-mobile__cover"
          inert={!showCover}
          aria-hidden={!showCover}
        >
          {glow !== "off" && props.visualizer !== undefined && (
            <img
              className="ta-np-mobile__glow"
              src={track.artUrl ?? generatedCover(`${track.artist} — ${track.album}`)}
              alt=""
              aria-hidden="true"
            />
          )}
          <div className="ta-track-strip" ref={coverStrip}>
            {strip(true)}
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
        {props.visualizer !== undefined && (
          <Glass
            level="thin"
            className="ta-np-mobile__visualizer"
            inert={!showVisualizer}
            aria-hidden={!showVisualizer}
          >
            <Visualizer
              source={props.visualizer}
              pickers="menu"
              fps={30}
              active={showVisualizer && props.open !== false}
            />
          </Glass>
        )}
      </div>
      <div className="ta-np-mobile__title" {...cover}>
        <div className="ta-track-strip" ref={titleStrip}>
          {strip(false)}
        </div>
      </div>
      <Glass level="thin" className="ta-np-mobile__controls">
        {track.live ? (
          <LiveBar />
        ) : (
          <SeekBar
            key={track.id ?? `${track.title}/${track.album}`}
            position={position}
            duration={track.durationSec}
            waveform={details.analysis?.status === "ready" ? details.analysis.waveform : undefined}
            onSeek={onSeek}
            scrubOnRelease
            seeking={props.seeking}
            buffered={props.buffered}
          />
        )}
        <Transport
          live={track.live}
          onStop={props.onStop}
          playing={playing}
          onPlayPause={props.onPlayPause}
          onPrevious={props.onPrevious}
          onNext={props.onNext}
          shuffle={props.shuffle}
          onShuffle={props.onShuffle}
          repeat={props.repeat}
          onRepeat={props.onRepeat}
          size="lg"
        />
        <div className="ta-np-mobile__signal">
          <SignalButton path={signalPath} onOpen={() => setSheet("signal")} />
          {props.volume}
        </div>
        <div className="ta-np-mobile__actions">
          {!track.live && (
            <IconButton
              label="Lyrics"
              icon={<MicVocal size={20} />}
              pressed={showLyrics}
              onClick={() => toggle("lyrics")}
            />
          )}
          {props.visualizer !== undefined && (
            <IconButton
              label="Visualizer"
              icon={<AudioLines size={20} />}
              pressed={showVisualizer}
              onClick={() => toggle("visualizer")}
            />
          )}
          <IconButton
            label="Queue"
            icon={<ListMusic size={20} />}
            onClick={() => setSheet("queue")}
          />
          {props.viewActions}
          {props.sleepTimer}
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
        {sheet === "queue" && queue}
      </Dialog>
      <Dialog
        open={sheet === "details"}
        onClose={() => setSheet(null)}
        title="Details"
        variant="sheet"
        swipeToClose
      >
        {sheet === "details" && <TrackDetails details={details} signalPath={signalPath} />}
      </Dialog>
      <Dialog
        open={sheet === "signal"}
        onClose={() => setSheet(null)}
        title="Signal path"
        variant="sheet"
        swipeToClose
      >
        {sheet === "signal" && <SignalPathPanel path={signalPath} hideLabel />}
      </Dialog>
    </>
  );
}
