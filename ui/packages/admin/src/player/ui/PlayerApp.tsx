import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  Album,
  CircleAlert,
  Compass,
  Disc3,
  FolderClosed,
  Library as LibraryIcon,
  ListMusic,
  LogOut,
  Music,
  Play,
  Search as SearchIcon,
  Speaker,
  User,
  UserRound,
} from "lucide-react";
import {
  AmbientBackdrop,
  AppShell,
  Button,
  Checkbox,
  Dialog,
  Glass,
  IconButton,
  MenuButton,
  MiniPlayer,
  MobileNowPlaying,
  NavItem,
  NavSection,
  NowPlayingView,
  PlayerBar,
  SelectField,
  Sidebar,
  SignalPathPanel,
  TabBar,
  TabItem,
  ToastRegion,
  VolumeButton,
  VolumePanel,
  generatedCover,
  updateMaterials,
  useCoverPalette,
  useDocumentArtPalette,
  useMaterials,
  withViewTransition,
  type Lyrics,
  type NowPlayingTab,
  type NowPlayingTrack,
  type Theme,
  type ToastItem,
} from "@tonearm/design";
import { useMediaQuery } from "../../useMediaQuery";
import type { BrowserPlayer } from "../index";
import type { Command, PlayerApi, Remote, Track } from "../client";
import type { SessionStore } from "../session";
import { AppContext, CompactContext, CurrentContext, type AppApi, type PlaylistStep } from "./app";
import { DataCache, errorText, isStatus } from "./data";
import { Explore } from "./Explore";
import { AlbumPage, Albums, ArtistPage, Artists, Folders, Search, Tracks } from "./Library";
import { useMediaSession } from "./mediaSession";
import { LibraryMenu, type OpenMenu } from "./Menu";
import { usePlace, type Nav, type Place, type Route } from "./nav";
import { BrowserQuality, OutputPicker } from "./Outputs";
import {
  pathOf,
  useLasting,
  usePlayback,
  usePosition,
  useVolume,
  type Known,
  type Playback,
} from "./playback";
import { PlaylistDialog, PlaylistPage, Playlists } from "./Playlists";
import { QueuePanel } from "./Queue";
import { trackDetails } from "./text";

/** Phones in either orientation; tablets and computers get the sidebar. */
const COMPACT = "(max-width: 720px), (max-height: 500px)";
const THIS = "This browser";
const REPEAT = { off: "all", all: "one", one: "off" } as const;
type Send = (command: Exclude<Command, { type: "load" | "insert" }>) => void;

function Page({ route }: { route: Route }) {
  switch (route.page) {
    case "albums":
      return <Albums />;
    case "artists":
      return <Artists />;
    case "tracks":
      return <Tracks />;
    case "explore":
      return <Explore view={route.view} />;
    case "folders":
      return <Folders root={route.root} path={route.path} />;
    case "album":
      return <AlbumPage key={route.id} id={route.id} />;
    case "artist":
      return <ArtistPage key={route.id} id={route.id} />;
    case "search":
      return <Search q={route.q} />;
    case "playlists":
      return <Playlists />;
    case "playlist":
      return <PlaylistPage key={route.id} id={route.id} />;
  }
}

/** One page, scrolled to where it was left. Apart from playback, which changes all the time. */
const Screen = memo(function Screen({
  nav,
  route,
  visit,
  compact,
}: {
  nav: Nav;
  route: Route;
  visit: number;
  compact: boolean;
}) {
  const pane = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = compact ? null : pane.current;
    const top = nav.scroll.get(visit) ?? 0;
    if (el) el.scrollTop = top;
    else window.scrollTo(0, top);
    const from: HTMLElement | Window = el ?? window;
    const keep = () => nav.scroll.set(visit, el ? el.scrollTop : window.scrollY);
    from.addEventListener("scroll", keep, { passive: true });
    return () => from.removeEventListener("scroll", keep);
  }, [nav, visit, compact]);
  const page = (
    <div key={visit} className="player-page ta-enter">
      <Page route={route} />
    </div>
  );
  if (compact) return <main className="player-mobile__main">{page}</main>;
  return (
    <Glass level="thin" flat as="section" className="player-pane">
      <div className="player-pane__scroll" ref={pane} tabIndex={-1}>
        {page}
      </div>
    </Glass>
  );
});

function useToasts() {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const timers = useRef(new Set<ReturnType<typeof setTimeout>>());
  useEffect(() => {
    const all = timers.current;
    return () => all.forEach(clearTimeout);
  }, []);
  const dismiss = useCallback(
    (id: string) => setToasts((list) => list.filter((t) => t.id !== id)),
    [],
  );
  const notify = useCallback(
    (message: string, tone: "info" | "problem" = "info") => {
      const id = crypto.getRandomValues(new Uint32Array(1)).join();
      // One of each message, and never a wall of them.
      setToasts((list) => [
        ...list.filter((t) => t.message !== message).slice(-2),
        { id, message, tone },
      ]);
      const timer = setTimeout(
        () => {
          timers.current.delete(timer);
          dismiss(id);
        },
        tone === "problem" ? 9000 : 4500,
      );
      timers.current.add(timer);
    },
    [dismiss],
  );
  return { toasts, notify, dismiss };
}

/** Above everything, open sheets included: the newest layer in the page is the topmost. */
function Toasts({ toasts, onDismiss }: { toasts: ToastItem[]; onDismiss: (id: string) => void }) {
  const layer = useRef<HTMLDivElement>(null);
  const newest = toasts.at(-1)?.id;
  useLayoutEffect(() => {
    const el = layer.current;
    if (!el?.showPopover) return;
    el.popover = "manual";
    if (el.matches(":popover-open")) el.hidePopover();
    if (newest) el.showPopover();
  }, [newest]);
  return (
    <div ref={layer} className="player-toasts">
      <ToastRegion toasts={toasts} onDismiss={onDismiss} />
    </div>
  );
}

const LOADING_LYRICS: Lyrics = { source: "", lines: [{ timeMs: null, text: "Loading lyrics…" }] };

/** Asked for even when the library lists none: a file beside the music may have them. */
function useLyrics(api: PlayerApi, track: Known, wanted: boolean): Lyrics | null {
  const [found, setFound] = useState<{ id: number; lyrics: Lyrics | null } | null>(null);
  const id = track?.id;
  const have = found?.id === id;
  useEffect(() => {
    if (!wanted || id === undefined || have) return;
    let live = true;
    api.library.lyrics(id).then(
      (lyrics) => live && setFound({ id, lyrics }),
      (e: unknown) => {
        if (!live) return;
        const text = `Couldn't load the lyrics: ${errorText(e)}`;
        setFound({
          id,
          lyrics: isStatus(e, 404) ? null : { source: "", lines: [{ timeMs: null, text }] },
        });
      },
    );
    return () => {
      live = false;
    };
  }, [api, id, wanted, have]);
  if (id === undefined) return null;
  return found?.id === id ? found.lyrics : LOADING_LYRICS;
}

/** Something in the way of playback, with what to do about it. */
function Notice({ message, children }: { message: string; children: ReactNode }) {
  return (
    <div className="player-notice" role="alert">
      <CircleAlert size={18} aria-hidden="true" />
      <p>{message}</p>
      <div className="player-notice__actions">{children}</div>
    </div>
  );
}

function PlaybackNotice({
  player,
  playback: p,
  send,
  onReturn,
}: {
  player: BrowserPlayer;
  playback: Playback;
  send: Send;
  onReturn: () => void;
}) {
  if (p.remote.target) {
    const message = p.remote.error ?? p.remote.snapshot?.error;
    if (!message) return null;
    return (
      <Notice message={message}>
        <Button size="sm" onClick={() => void player.remote.refresh()}>
          Try again
        </Button>
        <Button size="sm" variant="ghost" onClick={onReturn}>
          Use this browser
        </Button>
      </Notice>
    );
  }
  if (p.local.needsGesture)
    return (
      <Notice message="Press Play to allow audio in this browser.">
        <Button size="sm" icon={<Play size={14} />} onClick={() => send({ type: "play" })}>
          Play
        </Button>
      </Notice>
    );
  if (!p.local.error) return null;
  return (
    <Notice message={p.local.error}>
      <Button size="sm" onClick={() => send({ type: "play" })}>
        Retry
      </Button>
      {p.index + 1 < p.length && (
        <Button size="sm" variant="ghost" onClick={() => send({ type: "next" })}>
          Skip
        </Button>
      )}
    </Notice>
  );
}

function AccountDialog({
  player,
  onSignOut,
  onClose,
}: {
  player: BrowserPlayer;
  onSignOut: () => Promise<void>;
  onClose: () => void;
}) {
  const { user } = player.api.session;
  const { theme, glass } = useMaterials();
  const [busy, setBusy] = useState(false);
  return (
    <Dialog open onClose={onClose} title="Account" variant="sheet" swipeToClose>
      <div className="player-account">
        <p>
          Signed in as <strong>{user.displayName ?? user.username}</strong>
        </p>
        <SelectField
          label="Theme"
          options={[
            { value: "dark", label: "Dark" },
            { value: "light", label: "Light (cream)" },
            { value: "system", label: "Match system" },
          ]}
          value={theme}
          onChange={(e) => updateMaterials({ theme: e.target.value as Theme })}
        />
        <Checkbox
          label="Glass effects"
          hint="Turn off on a slow device."
          checked={glass}
          onChange={(e) => updateMaterials({ glass: e.currentTarget.checked })}
        />
        <Button
          icon={<LogOut size={16} />}
          disabled={busy}
          onClick={() => {
            setBusy(true);
            void onSignOut().finally(() => setBusy(false));
          }}
        >
          {busy ? "Signing out…" : "Sign out"}
        </Button>
        <p className="ta-secondary">Stops the music in this browser. Other outputs keep playing.</p>
      </div>
    </Dialog>
  );
}

function shownTrack(api: PlayerApi, track: Track): NowPlayingTrack {
  return {
    id: track.id,
    title: track.title,
    artist: track.artist.name,
    album: track.album.name,
    artUrl: api.art(track.artworkId, 512),
    durationSec: track.durationMs / 1000,
  };
}

type Open = "outputs" | "account" | "signal" | "volume" | null;

export function PlayerApp({
  player,
  session,
  nav,
}: {
  player: BrowserPlayer;
  session: SessionStore;
  nav: Nav;
}) {
  const [cache] = useState(() => new DataCache());
  const place = usePlace(nav);
  const compact = useMediaQuery(COMPACT);
  const { toasts, notify, dismiss } = useToasts();
  const [menu, setMenu] = useState<OpenMenu | null>(null);
  const [step, setStep] = useState<PlaylistStep | null>(null);
  const [open, setOpen] = useState<Open>(null);
  const [tab, setTab] = useState<NowPlayingTab>("lyrics");
  const [chosen, setChosen] = useState(THIS);
  const [pauseHistory, setPauseHistory] = useState(false);
  const quiet = useRef(false);
  const playback = usePlayback(player);
  const position = usePosition(playback);

  const fail = useCallback(
    (e: unknown) => {
      const message = errorText(e);
      // An output's own problem already stands above the controls.
      if (player.remote.getSnapshot().error !== message) notify(message, "problem");
    },
    [notify, player],
  );
  const send = useCallback<Send>((c) => void player.command(c).catch(fail), [player, fail]);
  const app = useMemo<AppApi>(
    () => ({
      player,
      cache,
      nav,
      notify,
      play: (tracks, index = 0, shuffle) =>
        void player.load(tracks, index, quiet.current, shuffle).catch(fail),
      enqueue: (tracks, next, name) =>
        void player
          .insert(tracks, next, quiet.current)
          .then(() => notify(next ? `${name} plays next` : `Added ${name} to the queue`), fail),
      openMenu: (target, at) => setMenu({ target, at }),
      playlist: setStep,
    }),
    [player, cache, nav, notify, fail],
  );

  const { target, snapshot, error } = playback.remote;
  const output = target ? chosen : THIS;
  const { current, index, locked, playing } = playback;
  const buffering = useLasting(!target && playback.local.loading);
  const waiting = useLasting(!!target && !snapshot && !error);
  const status = buffering ? "Buffering…" : waiting ? `Connecting to ${output}…` : undefined;
  const track = current ? shownTrack(player.api, current) : null;
  const placeholder: NowPlayingTrack = {
    title:
      target && !snapshot
        ? error
          ? "Not connected"
          : "Connecting…"
        : current === undefined
          ? "Loading…"
          : "Nothing playing",
    artist: output,
    album: "",
    durationSec: 0,
  };
  const shown = track ?? placeholder;
  const path = pathOf(playback, output);
  const volume = useVolume(player, playback, fail);
  const now = place.now && (!!track || !!target);
  const lyrics = useLyrics(player.api, current, now && (compact || tab === "lyrics"));
  useMediaSession(player, playback);

  const fallback = useMemo(
    () => generatedCover(track ? `${track.artist} — ${track.album}` : "tonearm-player"),
    [track?.artist, track?.album], // eslint-disable-line react-hooks/exhaustive-deps
  );
  const { palette } = useCoverPalette(track?.artUrl, undefined, fallback);
  useDocumentArtPalette(palette);
  const heading = playing && track ? `${track.title} · ${track.artist}` : "Tonearm player";
  useEffect(() => {
    document.title = heading;
    return () => {
      document.title = "Tonearm player";
    };
  }, [heading]);
  // The page behind mustn't scroll, or be pulled to reload, under Now playing.
  useEffect(() => {
    if (!compact || !now) return;
    document.documentElement.classList.add("player-covered");
    return () => document.documentElement.classList.remove("player-covered");
  }, [compact, now]);

  const select = async (next: Remote | null, name: string) => {
    setChosen(name);
    try {
      await player.selectOutput(next);
    } catch (e) {
      fail(e);
    }
  };
  const signOut = async () => {
    try {
      await session.logout();
      nav.replace({ page: "albums" });
    } catch (e) {
      setOpen(null);
      notify(`Couldn't sign out: ${errorText(e)}`, "problem");
    }
  };
  const toggleNow = () => {
    const change = place.now ? nav.closeNow : nav.openNow;
    // Going back finishes later, so only opening can lift the cover across.
    if (compact || place.now) change();
    else withViewTransition(change);
  };

  const controls = {
    playing,
    disabled: locked,
    onPlayPause: () => send({ type: playing ? "pause" : "play" }),
    onPrevious: () => send({ type: "previous" }),
    onNext: () => send({ type: "next" }),
    shuffle: playback.shuffle,
    onShuffle: () => send({ type: "shuffle", enabled: !playback.shuffle }),
    repeat: playback.repeat,
    onRepeat: () => send({ type: "repeat", mode: REPEAT[playback.repeat] }),
  };
  const onSeek = (sec: number) => send({ type: "seek", positionMs: Math.round(sec * 1000) });
  const notice = (
    <PlaybackNotice
      player={player}
      playback={playback}
      send={send}
      onReturn={() => void select(null, THIS)}
    />
  );
  const quality = !target && <BrowserQuality player={player} playback={playback} />;
  const outputButton = (
    <IconButton
      label={`Output: ${output}. Choose another`}
      icon={<Speaker size={20} />}
      aria-haspopup="dialog"
      onClick={() => setOpen("outputs")}
    />
  );
  const nowProps = {
    track: shown,
    status,
    palette,
    playing,
    position: position / 1000,
    signalPath: path,
    signalExtra: quality,
    lyrics,
    details: trackDetails(current),
    queue: <QueuePanel api={player.api} playback={playback} send={send} />,
    trackMenu: current && (
      <MenuButton
        label={`More for ${current.title}`}
        onMenu={(at) =>
          app.openMenu({ kind: "track", track: current, play: () => send({ type: "play" }) }, at)
        }
      />
    ),
    onSeek,
    onClose: toggleNow,
    artTransitionName: "now-art",
  };
  const idle = (
    <Glass level="thick" className="player-idle" as="footer" aria-label="Player">
      <Disc3 size={20} aria-hidden="true" />
      <p role="status">
        {status ?? (target ? `Nothing playing on ${output}` : "Nothing playing in this browser")}
      </p>
      <Button size="sm" icon={<Speaker size={14} />} onClick={() => setOpen("outputs")}>
        {compact ? "Output" : output}
      </Button>
    </Glass>
  );
  const screen = <Screen nav={nav} route={place.route} visit={place.visit} compact={compact} />;

  return (
    <AppContext.Provider value={app}>
      <CompactContext.Provider value={compact}>
        <CurrentContext.Provider value={current?.id ?? null}>
          <AmbientBackdrop src={track?.artUrl ?? fallback} />
          {compact ? (
            <Phone
              place={place}
              nav={nav}
              covered={now}
              outputsOpen={open === "outputs"}
              accountOpen={open === "account"}
              onOutputs={() => setOpen("outputs")}
              onAccount={() => setOpen("account")}
              dock={
                <>
                  {!now && notice}
                  {track || (target && current === undefined) ? (
                    <MiniPlayer
                      track={shown}
                      status={status}
                      disabled={locked}
                      playing={playing}
                      position={position / 1000}
                      onPlayPause={controls.onPlayPause}
                      onExpand={toggleNow}
                      signalPath={path}
                    />
                  ) : (
                    target && idle
                  )}
                </>
              }
              now={
                <MobileNowPlaying
                  {...nowProps}
                  {...controls}
                  open={now}
                  notice={notice}
                  queueIndex={index}
                  previousTrack={neighbour(player.api, playback, index - 1)}
                  nextTrack={neighbour(player.api, playback, index + 1)}
                  onSwipePrevious={() => send({ type: "jump", index: Math.max(0, index - 1) })}
                  seeking={buffering}
                  viewActions={outputButton}
                  volume={
                    volume && (
                      <VolumeButton
                        name={output}
                        level={volume.level}
                        muted={volume.muted}
                        onOpen={() => setOpen("volume")}
                      />
                    )
                  }
                />
              }
            >
              {screen}
            </Phone>
          ) : (
            <AppShell
              flush={!now}
              sidebar={
                <Side
                  place={place}
                  nav={nav}
                  now={now}
                  canOpenNow={!!track || !!target}
                  onNow={toggleNow}
                  account={player.api.session.user.displayName ?? player.api.session.user.username}
                  onAccount={() => setOpen("account")}
                />
              }
              player={
                <div className="player-dock">
                  {notice}
                  {track || (target && current === undefined) ? (
                    <PlayerBar
                      {...controls}
                      track={shown}
                      status={status}
                      position={position / 1000}
                      onSeek={onSeek}
                      signalPath={path}
                      onOpenSignalPath={() => setOpen("signal")}
                      outputName={output}
                      casting={!!target}
                      onOpenOutput={() => setOpen("outputs")}
                      volume={volume?.level}
                      onVolume={volume?.onLevel}
                      muted={volume?.muted}
                      onMuted={volume?.onMuted}
                      onOpenNowPlaying={toggleNow}
                      artTransitionName={now ? undefined : "now-art"}
                    />
                  ) : (
                    idle
                  )}
                </div>
              }
            >
              {now ? <NowPlayingView {...nowProps} tab={tab} onTabChange={setTab} /> : screen}
            </AppShell>
          )}
          <Toasts toasts={toasts} onDismiss={dismiss} />
          <LibraryMenu menu={menu} onClose={() => setMenu(null)} />
          {step && <PlaylistDialog key={step.kind} step={step} onStep={setStep} />}
          {open === "outputs" && (
            <OutputPicker
              player={player}
              playback={playback}
              pauseHistory={pauseHistory}
              onPauseHistory={(paused) => {
                quiet.current = paused;
                setPauseHistory(paused);
              }}
              onSelect={select}
              onPlayHere={() => {
                const { queue, index: from } = playback.local;
                app.play(queue, from);
                setOpen(null);
              }}
              onClose={() => setOpen(null)}
            />
          )}
          {open === "account" && (
            <AccountDialog player={player} onSignOut={signOut} onClose={() => setOpen(null)} />
          )}
          {open === "signal" && (
            <Dialog
              open
              onClose={() => setOpen(null)}
              title="Signal path"
              variant="sheet"
              swipeToClose
            >
              <SignalPathPanel path={path} hideLabel />
              {quality}
            </Dialog>
          )}
          {open === "volume" && volume && (
            <Dialog open onClose={() => setOpen(null)} title={output} variant="sheet" swipeToClose>
              <VolumePanel
                level={volume.level}
                onLevel={volume.onLevel}
                muted={volume.muted}
                onMuted={volume.onMuted}
                onStep={(delta) => volume.onLevel(Math.max(0, Math.min(100, volume.level + delta)))}
              />
            </Dialog>
          )}
        </CurrentContext.Provider>
      </CompactContext.Provider>
    </AppContext.Provider>
  );
}

function neighbour(api: PlayerApi, p: Playback, index: number): NowPlayingTrack | null {
  const track = p.at(index)?.track;
  return track ? shownTrack(api, track) : null;
}

const isPlaylists = (r: Route) => r.page === "playlists" || r.page === "playlist";
const inLibrary = (r: Route) => !isPlaylists(r) && r.page !== "search";

function Side({
  place,
  nav,
  now,
  canOpenNow,
  onNow,
  account,
  onAccount,
}: {
  place: Place;
  nav: Nav;
  now: boolean;
  canOpenNow: boolean;
  onNow: () => void;
  account: string;
  onAccount: () => void;
}) {
  const { page } = place.route;
  const item = (label: string, icon: ReactNode, to: Route, active: boolean) => (
    <NavItem label={label} icon={icon} active={!now && active} onSelect={() => nav.go(to)} />
  );
  return (
    <Sidebar
      label="Player"
      header={<span className="player-wordmark">Tonearm</span>}
      footer={<NavItem label={account} icon={<UserRound size={18} />} onSelect={onAccount} />}
    >
      {item(
        "Search",
        <SearchIcon size={18} />,
        page === "search" ? place.route : { page: "search", q: "" },
        page === "search",
      )}
      {canOpenNow && (
        <NavItem
          label="Now playing"
          icon={<Disc3 size={18} />}
          active={now}
          onSelect={() => !now && onNow()}
        />
      )}
      <NavSection title="Library">
        {item(
          "Albums",
          <Album size={18} />,
          { page: "albums" },
          page === "albums" || page === "album",
        )}
        {item(
          "Artists",
          <User size={18} />,
          { page: "artists" },
          page === "artists" || page === "artist",
        )}
        {item("Tracks", <Music size={18} />, { page: "tracks" }, page === "tracks")}
        {item("Folders", <FolderClosed size={18} />, { page: "folders" }, page === "folders")}
        {item(
          "Explore",
          <Compass size={18} />,
          { page: "explore", view: "map" },
          page === "explore",
        )}
        {item(
          "Playlists",
          <ListMusic size={18} />,
          { page: "playlists" },
          isPlaylists(place.route),
        )}
      </NavSection>
    </Sidebar>
  );
}

function Phone({
  place,
  nav,
  covered,
  outputsOpen,
  accountOpen,
  onOutputs,
  onAccount,
  dock,
  now,
  children,
}: {
  place: Place;
  nav: Nav;
  covered: boolean;
  outputsOpen: boolean;
  accountOpen: boolean;
  onOutputs: () => void;
  onAccount: () => void;
  dock: ReactNode;
  now: ReactNode;
  children: ReactNode;
}) {
  const { route } = place;
  const sheet = outputsOpen || accountOpen;
  const tab = (label: string, icon: ReactNode, to: Route, active: boolean) => (
    <TabItem label={label} icon={icon} active={!sheet && active} onSelect={() => nav.go(to)} />
  );
  // The content ends above whatever the dock holds.
  const box = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => setHeight(el.offsetHeight));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return (
    <>
      <div className="player-now">{now}</div>
      <div
        className="player-mobile"
        inert={covered}
        aria-hidden={covered}
        style={{ paddingBlockEnd: height }}
      >
        {children}
        <div className="player-mobile__dock" ref={box}>
          {dock}
          <TabBar label="Player">
            {tab("Library", <LibraryIcon size={20} />, { page: "albums" }, inLibrary(route))}
            {tab(
              "Search",
              <SearchIcon size={20} />,
              { page: "search", q: "" },
              route.page === "search",
            )}
            {tab("Playlists", <ListMusic size={20} />, { page: "playlists" }, isPlaylists(route))}
            <TabItem
              label="Output"
              icon={<Speaker size={20} />}
              active={outputsOpen}
              onSelect={onOutputs}
            />
            <TabItem
              label="Account"
              icon={<UserRound size={20} />}
              active={accountOpen}
              onSelect={onAccount}
            />
          </TabBar>
        </div>
      </div>
    </>
  );
}
