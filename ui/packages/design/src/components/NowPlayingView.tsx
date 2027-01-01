import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import {
  AudioLines,
  ChevronDown,
  ListMusic,
  Info,
  MicVocal,
  SlidersHorizontal,
} from "lucide-react";
import type { ArtPalette } from "../art/palette";
import { artStyle } from "../art/palette";
import type { TrackCredit } from "../types/credits";
import type { Lyrics, TrackDetailsData } from "../types/player";
import type { SignalPath } from "../types/signalPath";
import { cx } from "../util";
import { useSwipe } from "../useSwipe";
import { useMaterials } from "../materials";
import { useCoverTilt } from "../tilt";
import { ImmersiveBackdrop } from "./Ambient";
import { Artwork, generatedCover } from "./Artwork";
import { CoverOrRecord } from "./Turntable";
import { IconButton } from "./Button";
import { Dialog } from "./Dialog";
import { FavouriteButton, type FavouriteState } from "./Favourite";
import { Glass } from "./Glass";
import { LoopButtons, type LoopControl } from "./Loop";
import { LyricsView } from "./Lyrics";
import {
  PositionBar,
  SignalButton,
  Transport,
  type NowPlayingTrack,
  type RepeatMode,
  type StationFollow,
} from "./Player";
import { SignalPathPanel } from "./SignalPath";
import { Tabs } from "./Tabs";
import { TrackDetails } from "./Details";
import type { VisualizerSource } from "../visualizer/types";
import { Visualizer } from "../visualizer/Visualizer";
import { useReactiveGlow } from "../visualizer/glow";

export type NowPlayingTab = "lyrics" | "sound" | "queue" | "details" | "signal" | "visualizer";

interface Shared {
  track: NowPlayingTrack;
  /** What's happening instead of plain playback, e.g. "Buffering…"; takes the artist's place. */
  status?: string | undefined;
  /** Under the full Signal Path, e.g. the quality this player asks for. */
  signalExtra?: ReactNode;
  /** The heart for the current track. */
  favourite?: FavouriteState | undefined;
  /** The sleep timer button, when the app has one. */
  sleepTimer?: ReactNode;
  /** Listening room and detached visualizer buttons when available. */
  viewActions?: ReactNode;
  /** The track's menu button, beside its title. */
  trackMenu?: ReactNode;
  /** A and B markers; leave out where a passage can't be repeated. */
  loop?: LoopControl | undefined;
  /** Shown above the details, e.g. your tags and notes for the track. */
  detailsExtra?: ReactNode;
  /** Phones: a receiver's volume button, shown beside the Signal Path. */
  volume?: ReactNode;
  /** Stops a live station; falls back to pausing. */
  onStop?: (() => void) | undefined;
  /** The scheduled station this player follows, or can rejoin. */
  follow?: StationFollow | null | undefined;
  palette?: ArtPalette | null | undefined;
  playing: boolean;
  position: number;
  signalPath: SignalPath;
  lyrics: Lyrics | null;
  /**
   * Generated sound (ambient): its settings take the place of lyrics, as a tab
   * on desktop and a sheet on phones.
   */
  soundSettings?: ReactNode;
  details: TrackDetailsData;
  /** Opens a credited person from the details. */
  onPerson?: ((credit: TrackCredit) => void) | undefined;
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

/** What the record in the visualizer plays along with. */
const clockOf = (track: NowPlayingTrack, position: number, playing: boolean) => ({
  positionMs: position * 1000,
  durationMs: track.live ? 0 : track.durationSec * 1000,
  playing,
});
const coverOf = (track: NowPlayingTrack) =>
  track.artUrl ?? generatedCover(`${track.artist} — ${track.album}`);

function Titles({
  track,
  status,
  size,
  favourite,
  menu,
}: {
  track: NowPlayingTrack;
  status?: string | undefined;
  size: "lg" | "md";
  favourite?: FavouriteState | undefined;
  menu?: ReactNode;
}) {
  return (
    <div className="ta-np-titles" data-size={size}>
      <div className="ta-np-titles__row">
        <h1 className="ta-display">{track.title}</h1>
        {favourite && <FavouriteButton {...favourite} />}
        {menu}
      </div>
      <p className="ta-np-titles__artist">
        {status ?? [track.artist, track.album].filter(Boolean).join(" · ")}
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
    soundSettings,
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
          {props.loop && (
            <Glass level="thin" className="ta-np-view__loop">
              <LoopButtons loop={props.loop} position={position} />
            </Glass>
          )}
          {props.viewActions}
          {props.sleepTimer}
        </div>
      </header>
      <div className="ta-np-view__stage">
        {/* Sized from the space left beside the panel, so the cover and title
            always fit the window together. */}
        <div className="ta-np-view__cover">
          <CoverOrRecord idle={track.idle} className="ta-np-view__art">
            <Artwork
              src={track.artUrl}
              seed={`${track.artist} — ${track.album}`}
              alt={`Cover of ${track.album}`}
              glow
              className="ta-np-view__art ta-tilt"
              transitionName={props.artTransitionName}
            />
          </CoverOrRecord>
        </div>
        <Titles
          track={track}
          status={props.status}
          size="lg"
          favourite={props.favourite}
          menu={props.trackMenu}
        />
      </div>
      <Glass level="regular" className="ta-np-view__panel">
        <Tabs
          label="Track information"
          value={
            soundSettings && tab === "lyrics"
              ? "sound"
              : (!hasVisualizer && tab === "visualizer") ||
                  (track.live && tab === "lyrics") ||
                  (!soundSettings && tab === "sound")
                ? "queue"
                : tab
          }
          onChange={onTabChange}
          tabs={[
            // A live station has no lyrics; generated sound has its settings instead.
            ...(soundSettings
              ? [{ id: "sound" as const, label: "Sound settings", content: soundSettings }]
              : track.live
                ? []
                : [
                    {
                      id: "lyrics" as const,
                      label: "Lyrics",
                      content: (
                        <LyricsView
                          idle={props.track.idle}
                          lyrics={lyrics}
                          positionMs={position * 1000}
                          {...(!props.follow?.live && {
                            onSeek: (ms: number) => onSeek(ms / 1000),
                          })}
                        />
                      ),
                    },
                  ]),
            { id: "queue", label: "Queue", content: queue },
            {
              id: "details",
              label: "Details",
              content: (
                <>
                  {props.detailsExtra}
                  <TrackDetails
                    idle={props.track.idle}
                    details={details}
                    signalPath={signalPath}
                    onPerson={props.onPerson}
                  />
                </>
              ),
            },
            {
              id: "signal",
              label: "Signal path",
              content: (
                <>
                  <SignalPathPanel path={signalPath} hideLabel />
                  {props.signalExtra}
                </>
              ),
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
                        clock={clockOf(track, position, playing)}
                        cover={coverOf(track)}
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
  open?: boolean;
  queueIndex?: number;
  previousTrack?: NowPlayingTrack | null | undefined;
  nextTrack?: NowPlayingTrack | null | undefined;
  seeking?: boolean;
  buffered?: number | undefined;
  /** Where chapters begin, in seconds, marked on the seek bar. */
  chapters?: number[] | undefined;
  /** A problem or something to do, above the controls. */
  notice?: ReactNode;
  /** Nothing can be controlled right now, e.g. an output that hasn't answered yet. */
  disabled?: boolean | undefined;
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
  const ground = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const settle = useRef<ReturnType<typeof setTimeout>>(undefined);
  const wasOpen = useRef(open);
  if (open && !present) setPresent(true);
  // Follows the finger with opacity and transform on three layers, and nothing else. A CSS
  // variable here would be inherited by everything inside and restyle it for every frame;
  // Android's WebView then can't keep up and leaves blocks of the screen undrawn.
  const move = (pull: number | null) => {
    clearTimeout(settle.current);
    const el = section.current;
    if (!el || !focus.current || !ground.current || !body.current) return;
    // The blur is only drawn while something moves, never behind a settled player.
    const moving = [el, focus.current];
    for (const layer of moving) {
      layer.toggleAttribute("data-moving", true);
      layer.toggleAttribute("data-dragging", pull !== null);
    }
    const progress = pull && el.clientHeight ? Math.min(1, pull / (el.clientHeight * 0.6)) : 0;
    const set = (layer: HTMLElement, opacity: number) => {
      layer.style.opacity = pull === null ? "" : opacity.toFixed(3);
    };
    // The blur holds on a little longer than the dimming, so focus arrives at the end.
    set(focus.current, 1 - progress * progress);
    set(ground.current, 1 - Math.min(1, progress * 1.6));
    body.current.style.transform = pull === null ? "" : `translateY(${pull}px)`;
    if (pull === null)
      settle.current = setTimeout(() => {
        for (const layer of moving) layer.removeAttribute("data-moving");
      }, SETTLE_MS);
  };
  useLayoutEffect(() => {
    if (wasOpen.current === open) return;
    wasOpen.current = open;
    move(null);
  }, [open]);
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
  return (
    <>
      {/* Beside the player, not in it: a rounded, clipped box hides the screen behind from a blur. */}
      <div ref={focus} className="ta-np-focus" data-open={open} aria-hidden="true" />
      <section
        ref={section}
        className="ta-np-mobile ta-art"
        aria-label="Now playing"
        aria-hidden={!open}
        inert={!open}
        data-open={open}
        style={artStyle(props.palette ?? null)}
      >
        <div ref={ground} className="ta-np-mobile__ground">
          {(present || open) && (
            <ImmersiveBackdrop src={props.track.artUrl} playing={props.playing && open} />
          )}
        </div>
        <div
          ref={body}
          className="ta-np-mobile__body"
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
        </div>
      </section>
    </>
  );
}

function MobilePlayerContent(props: MobileNowPlayingProps & { onPull: (dy: number) => void }) {
  const { track, playing, position, signalPath, lyrics, details, queue, onSeek, onClose, onPull } =
    props;
  const following = !!props.follow?.live;
  const [face, setFace] = useState<"cover" | "lyrics" | "visualizer">("cover");
  // A live station has no lyrics, and generated sound has settings instead: the cover shows.
  const showLyrics = face === "lyrics" && !track.live && !props.soundSettings;
  const showVisualizer = face === "visualizer";
  const showCover = face === "cover" || (face === "lyrics" && !showLyrics);
  const toggle = (next: "lyrics" | "visualizer") => setFace((f) => (f === next ? "cover" : next));
  const [sheet, setSheet] = useState<"queue" | "details" | "signal" | "sound" | null>(null);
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
  const dismiss = useSwipe({ down: onClose, onPull, holdTouch: true });
  const cover = useSwipe({
    scope: key,
    holdTouch: true,
    down: onClose,
    onPull,
    onSlide: drag,
    left:
      !offset && !following && props.nextTrack !== null && props.onNext
        ? () => skip(1, props.onNext)
        : undefined,
    right:
      !offset &&
      !following &&
      props.previousTrack !== null &&
      (props.onSwipePrevious || props.onPrevious)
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
          <CoverOrRecord idle={s.track.idle} className="ta-np-mobile__art">
            <Artwork
              src={s.track.artUrl}
              seed={`${s.track.artist} — ${s.track.album}`}
              alt={s.slot === 0 ? `Cover of ${s.track.album}` : ""}
              className={cx("ta-np-mobile__art", s.slot === 0 && "ta-tilt")}
              loading="eager"
              transitionName={s.slot === 0 && showCover ? props.artTransitionName : undefined}
            />
          </CoverOrRecord>
        ) : (
          <Titles
            track={s.track}
            status={s.slot === 0 ? props.status : undefined}
            size="md"
            favourite={s.slot === 0 ? props.favourite : undefined}
            menu={s.slot === 0 ? props.trackMenu : undefined}
          />
        )}
      </div>
    ));

  return (
    <>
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
            idle={props.track.idle}
            lyrics={lyrics}
            positionMs={position * 1000}
            {...(!following && { onSeek: (ms: number) => onSeek(ms / 1000) })}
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
              clock={clockOf(track, position, playing)}
              cover={coverOf(track)}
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
        {props.notice}
        <PositionBar
          key={track.id ?? `${track.title}/${track.album}`}
          live={track.live}
          follow={props.follow}
          position={position}
          duration={track.durationSec}
          waveform={details.analysis?.status === "ready" ? details.analysis.waveform : undefined}
          onSeek={onSeek}
          seeking={props.seeking}
          buffered={props.buffered}
          loop={props.loop?.markers}
          chapters={props.chapters}
          disabled={props.disabled}
        />
        <Transport
          disabled={props.disabled}
          live={track.live}
          follow={props.follow}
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
          <SignalButton path={signalPath} onOpen={() => setSheet("signal")} run={track.id} />
          {props.loop && <LoopButtons loop={props.loop} position={position} />}
          {props.volume}
        </div>
        <div className="ta-np-mobile__actions">
          {props.soundSettings ? (
            <IconButton
              label="Sound settings"
              icon={<SlidersHorizontal size={20} />}
              onClick={() => setSheet("sound")}
            />
          ) : (
            !track.live && (
              <IconButton
                label="Lyrics"
                icon={<MicVocal size={20} />}
                pressed={showLyrics}
                onClick={() => toggle("lyrics")}
              />
            )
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
      {props.soundSettings && (
        <Dialog
          open={sheet === "sound"}
          onClose={() => setSheet(null)}
          title="Sound settings"
          variant="sheet"
          swipeToClose
        >
          {sheet === "sound" && props.soundSettings}
        </Dialog>
      )}
      <Dialog
        open={sheet === "details"}
        onClose={() => setSheet(null)}
        title="Details"
        variant="sheet"
        swipeToClose
      >
        {sheet === "details" && (
          <>
            {props.detailsExtra}
            <TrackDetails
              idle={props.track.idle}
              details={details}
              signalPath={signalPath}
              onPerson={
                props.onPerson &&
                ((credit) => {
                  setSheet(null);
                  props.onPerson?.(credit);
                })
              }
            />
          </>
        )}
      </Dialog>
      <Dialog
        open={sheet === "signal"}
        onClose={() => setSheet(null)}
        title="Signal path"
        variant="sheet"
        swipeToClose
      >
        {sheet === "signal" && (
          <>
            <SignalPathPanel path={signalPath} hideLabel />
            {props.signalExtra}
          </>
        )}
      </Dialog>
    </>
  );
}
