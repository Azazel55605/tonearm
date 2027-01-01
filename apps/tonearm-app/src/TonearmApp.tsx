/** The app inside Tauri: a real server library played by the Rust engine. */
import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { skipFocus } from "./skipFocus";
import { dismissTvPopup, tvPopupOpen, watchTvPopups } from "./tvRemote";
import { useCoverTheme } from "./appearance";
import { analysisDetails, useAnalysis, useChapterStarts } from "./analysis";
import { useForward, watchSideButtons } from "./forward";
import { flyToPlayer, watchPresses } from "./flyToPlayer";
import { watchUnderGlass } from "./underGlass";
import { ListeningRoom, useListeningRoom, ViewActions } from "./ListeningRoom";
import { useMediaQuery } from "./useMediaQuery";
import { defaultBindings, ShortcutSettings, useShortcuts } from "./Shortcuts";
import { onBackButtonPress } from "@tauri-apps/api/app";
import {
  DownloadStore,
  DownloadsStoreProvider,
  useDownloadMarks,
  useDownloadStore,
  type DownloadEntry,
} from "./downloads";
import {
  ConnectionMonitor,
  ConnectionProvider,
  useConnection,
  useConnectionMonitor,
} from "./connection";
import { DeviceStore, DeviceStoreProvider, useDevice } from "./device";
import { NoticeProvider, NoticeStore, playbackNotice, useNoticeStore, useNotices } from "./notices";
import {
  PlaylistProvider,
  PlaylistStore,
  makePlaylistApi,
  usePlaylists,
  usePlaylistStore,
  type Send,
  type PlaylistScope,
  type PlaylistSummary,
} from "./playlists";
import {
  PlaylistActionsHost,
  PlaylistArt,
  PlaylistScreen,
  PlaylistsScreen,
  splitByScope,
  usePlaylistActions,
} from "./PlaylistsUi";
import {
  offlineSource,
  serverSource,
  SourceProvider,
  type LibrarySource,
  type OfflineData,
} from "./sources";
import {
  AccountFooter,
  ConnectionPill,
  ConnectServerSection,
  DeviceFoldersSection,
  ScanNotice,
  SourcePicker,
  useBackOnline,
  useDeviceEmpty,
  type SourceChoice,
} from "./SourcesUi";
import {
  ItemMenuHost,
  TrackMenuButton,
  TrackPersonal,
  trackDetails,
  type MenuHandlers,
} from "./ItemMenu";
import { MarksDialog, useLoop, usePlayFrom } from "./Marks";
import { InboxScreen, LibraryUpdatesSection, unreadText, useInbox } from "./NewMusic";
import { Views } from "./Views";
import { PersonalHost } from "./PersonalHost";
import type { Label } from "./personal";
import { usePersonal } from "./personalTools";
import { TagScreen, TagsScreen } from "./Tags";
import { noFilters, type TrackFilters } from "./trackQuery";
import { personOf, type PersonRef } from "./AlbumCredits";
import { AlbumReader, OpenReader } from "./AlbumReader";
import { PersonScreen } from "./People";
import { readerAlbumOf, type ReaderAlbum } from "./reader";
import { DesktopSettingsSection } from "./DesktopSettings";
import { startDesktopPrefs } from "./desktop";
import { useMiniHost, windows, type MiniAction, type MiniState } from "./miniBridge";
import {
  DownloadSettingsSection,
  DownloadsButton,
  DownloadsProvider,
  DownloadsScreen,
} from "./DownloadsUi";
import { CardScanButton, MusicCardsHost, CardsScreen } from "./CardsUi";
import { CardPrintScreen } from "./PrintCards";
import { CardReadersSection } from "./CardReaders";
import { cardLink, useCardLink } from "./cardLink";
import { finishCard } from "./cardPlay";
import type { CardOutput, CardPreview, CardResult } from "./musicCards";
import { ReceiverPage, ReceiversScreen, receiverKey, useReceivers } from "./Receivers";
import {
  Activity,
  ArrowLeft,
  Heart,
  History as HistoryIcon,
  Inbox,
  Info,
  Sparkles,
  UserRound,
  Disc3,
  Library,
  ListMusic,
  LogOut,
  Settings as SettingsIcon,
  Speaker,
  Download,
  Palette,
  QrCode,
  AppWindow,
  Blocks,
  ShieldCheck,
  Waves,
  Cast,
} from "lucide-react";
import {
  AmbientBackdrop,
  AppShell,
  Button,
  MaterialSettings,
  Dialog,
  EmptyState,
  ErrorBoundary,
  Glass,
  LightingSettings,
  MiniPlayer,
  MobileNowPlaying,
  NavItem,
  NavSection,
  NowPlayingView,
  type TrackCredit,
  PlayerBar,
  QueueView,
  RadioControls,
  SignalPathPanel,
  Sidebar,
  TabBar,
  TabItem,
  useCoverPalette,
  useMaterials,
  useDocumentArtPalette,
  finishSwipe,
  useSwipe,
  withViewTransition,
  type Lyrics,
  type NowPlayingTab,
  type QueueItem,
  type NowPlayingTrack,
  generatedCover,
  SleepTimer,
  ToastRegion,
} from "@tonearm/design";
import {
  appInfo,
  trackArt,
  deviceLibrary,
  engineVisualizer,
  errorText,
  library,
  makeLibrary,
  media,
  deviceSend,
  onDevice,
  outputs,
  server,
  history,
  inTauri,
  lighting,
  serverLighting,
  type OutputDevice,
  type Album,
  type Artist,
  type SendMethod,
  type ServerInfo,
  type AmbientPreset,
  type Track,
} from "./bridge";
import { Diagnostics } from "./Diagnostics";
import { QueueSessions } from "./QueueSessions";
import { MarkGlitch } from "./Timeline";
import { NO_EXTRAS, NowPlayingControls, type NowPlayingExtras } from "./NowPlayingControls";
import {
  FavouriteProvider,
  FavouriteStore,
  makeListeningApi,
  favouriteOf,
  reportFavourites,
  useFavourite,
  useFavourites,
  useListeningApi,
  type SmartPlaylist,
} from "./listening";
import {
  FavouritesScreen,
  HistoryScreen,
  MixScreen,
  DiscoverScreen,
  SmartEditor,
  StatsScreen,
  YouScreen,
} from "./You";
import { isDsd, normalizationSource, processingFormat } from "./sound";
import {
  defaultDiscovery,
  stationsOf,
  type RadioStatus,
  type Station,
  type StationSource,
} from "./radio";
import { SyncReceiver } from "./Sendspin";
import { isSendspinGroup } from "./sendspinBridge";
import { StationDialog, type StationEditing } from "./Stations";
import type { DiscoverActions } from "./Discover";
import type { FullRecipe } from "./mix";
import { seedKey } from "./mix";
import { MixBuilder, type MixStart } from "./MixBuilder";
import { BroadcastScreen, BroadcastsSection, ScheduleEditor } from "./ScheduledStations";
import { broadcasts } from "./broadcasts";
import { LiveQueue, whenText } from "./live";
import { tunerStore, useFollow, useTuner, useTunerNotices } from "./tunerStore";
import {
  ConnectPlayerScreen,
  ConnectPreferences,
  ConnectScreen,
  QueueEndSetting,
  useConnectPrompt,
} from "./Connect";
import { CrossfadeSection, HistorySection, SoundProvider } from "./SoundSettings";
import { SceneNotices, ScenesButton, ScenesPanel } from "./SceneControls";
import { SceneSettings } from "./SceneSettings";
import { Settings } from "./Settings";
import { RoomScreen, SharedListening } from "./Rooms";
import { rooms, useActiveRoom } from "./roomApi";
import { RecapScreen } from "./AnnualRecap";
import {
  AlbumScreen,
  ArtistScreen,
  Connect,
  DevicesScreen,
  Problem,
  OutputHub,
  LibraryScreen,
  OutputList,
  type FolderPlace,
  type LibraryTool,
  type LibraryView,
} from "./screens";
import { useSleepTimer } from "./sleep";
import { cast } from "./castBridge";
import { useCastPlayer } from "./useCastPlayer";
import { useVolume, VolumeSheetButton } from "./useVolume";
import {
  liveLines,
  providerOn,
  useLiveInfo,
  useProviderStatuses,
  type LiveInfo,
  type ProviderPlace,
} from "./providers";
import { AmbientPanel, AmbientScreen, presetOf } from "./Ambient";
import { AmbientNowSettings } from "./AmbientNow";
import { editableOf } from "./ambientPlain";
import { ExploreView, type ExploreKind } from "./ExploreView";
import { ambientLayers } from "./ambientArt";
import { IntegrationSettings } from "./IntegrationSettings";
import { ListenBrainzPicks } from "./ListenBrainzPicks";
import { AboutSection, VersionNotices } from "./About";
import { readSetup, saveSetup, SetupGuide, Welcome } from "./Setup";
import { ProviderScreen, StreamingScreen, StreamingSettings } from "./Streaming";
import { usePlayer, useResume, useServerReports, type Player } from "./usePlayer";

import { BrowseCache, LibraryCache, folderKey, parentFolders, useRevision } from "./useLibraryData";

type Screen =
  | { kind: "library" }
  | { kind: "album"; album: Album }
  | { kind: "artist"; artist: Artist }
  | { kind: "person"; person: PersonRef }
  | { kind: "devices" }
  | { kind: "outputs" }
  | { kind: "downloads" }
  | { kind: "receivers" }
  | { kind: "receiver"; key: string }
  | { kind: "connect" }
  | { kind: "connect-player"; id: string }
  | { kind: "room"; id: string }
  | { kind: "diagnostics" }
  | { kind: "settings"; category?: string | undefined; highlight?: string | undefined }
  | { kind: "playlists" }
  | { kind: "playlist"; scope: PlaylistScope; playlist: PlaylistSummary }
  | { kind: "you" }
  | { kind: "favourites" }
  | { kind: "history" }
  | { kind: "stats" }
  | { kind: "recap" }
  | { kind: "mixes" }
  | { kind: "inbox" }
  | { kind: "explore" }
  | { kind: "tags" }
  | { kind: "tag"; tag: Label; scope: PlaylistScope }
  | { kind: "mix"; id: string; scope: PlaylistScope }
  | { kind: "builder"; scope: PlaylistScope; start: MixStart }
  | { kind: "station"; id: string; name: string }
  | { kind: "provider"; place: ProviderPlace }
  | { kind: "cards" }
  | { kind: "card-print"; cards: string[] }
  | { kind: "ambient"; preset?: AmbientPreset | undefined };

/** Root pages that show the same page for the other library when the picker changes. */
type RootKind =
  "playlists" | "you" | "favourites" | "history" | "stats" | "mixes" | "inbox" | "explore" | "tags";
const FOLLOWS_SOURCE = new Set<Screen["kind"]>([
  "playlists",
  "you",
  "favourites",
  "history",
  "stats",
  "mixes",
  "inbox",
  "explore",
  "tags",
]);

/** Screens that are views of one page: switching between them keeps the page's heading and tabs. */
const VIEWS = {
  output: ["devices", "receivers", "connect"],
  history: ["history", "stats"],
  discover: ["mixes", "explore", "inbox", "tags"],
} as const;
type ViewKind = (typeof VIEWS)[keyof typeof VIEWS][number];

/** The page a screen belongs to, so its pane stays mounted while its view changes. */
const pageOf = (kind: Screen["kind"]): string =>
  Object.entries(VIEWS).find(([, kinds]) => (kinds as readonly string[]).includes(kind))?.[0] ??
  kind;

/** Reads a remembered UI choice; storage can be unavailable. */
function remembered<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : fallback;
  } catch {
    return fallback;
  }
}

function remember(key: string, value: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Not remembered; nothing else depends on it.
  }
}

/** State that survives screen changes and restarts. */
function useRemembered<T>(key: string, fallback: T) {
  const [v, setV] = useState<T>(() => remembered(key, fallback));
  const set = useCallback(
    (next: T) => {
      setV(next);
      remember(key, next);
    },
    [key],
  );
  return [v, set] as const;
}

const browseViews = ["albums", "artists", "folders"] as const;
const narrowQuery = "(max-width: 760px)";
/** Android uses the phone layout on phones in either orientation, and the
 * sidebar layout on tablets and unfolded foldables. Split screen on a tablet
 * can still bring the phone layout back. */
const androidPhoneQuery = "(max-width: 760px), (max-height: 580px)";
/** Choices for the smart playlist editor's codec and sample rate rules. */
const CODECS = ["flac", "alac", "wav", "aiff", "mp3", "aac", "opus", "vorbis", "dsd"];
const SAMPLE_RATES = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000];

const nothingPlaying: NowPlayingTrack = {
  title: "Nothing playing",
  artist: "Choose an album or track",
  album: "",
  durationSec: 0,
  idle: true,
};

/** A live station shows what it's playing, with the station name kept beside it. */
function withLiveInfo(
  np: NowPlayingTrack,
  t: Track | null,
  info: LiveInfo | null,
): NowPlayingTrack {
  if (!t?.provider?.live || !info) return np;
  const lines = liveLines(t.title, info);
  return {
    ...np,
    title: lines.title,
    artist: lines.artist ?? np.artist,
    album: lines.quality ?? np.album,
  };
}

function nowPlaying(t: Track | null): NowPlayingTrack {
  if (!t) return nothingPlaying;
  return {
    id: t.id,
    title: t.title,
    artist: t.artist.name,
    album: t.album.name,
    artUrl: trackArt(t, 768),
    durationSec: t.durationMs / 1000,
    live: !!t.provider?.live,
  };
}

/** A callback that keeps its identity across renders and always runs the latest version. */
function useStable<A extends unknown[], R>(fn: (...args: A) => R): (...args: A) => R {
  const latest = useRef(fn);
  useLayoutEffect(() => {
    latest.current = fn;
  });
  return useCallback((...args: A) => latest.current(...args), []);
}

// Pages with long lists. The app shell renders with every position update and whenever Now
// playing opens or closes; these skip that, so give them props that keep their identity.
const StreamingPage = memo(StreamingScreen);
const ProviderPage = memo(ProviderScreen);
const FavouritesPage = memo(FavouritesScreen);
const HistoryPage = memo(HistoryScreen);
const StatsPage = memo(StatsScreen);
const DiscoverPage = memo(DiscoverScreen);
const MixPage = memo(MixScreen);
const TagsPage = memo(TagsScreen);
const TagPage = memo(TagScreen);
const InboxPage = memo(InboxScreen);
const PlaylistsPage = memo(PlaylistsScreen);
const PlaylistPage = memo(PlaylistScreen);
const DownloadsPage = memo(DownloadsScreen);

/** Player actions that keep their identity across renders, so memoised screens
 * and lists skip the re-render that every position update (4× a second) causes. */
type Actions = Pick<
  Player,
  | "playTracks"
  | "enqueue"
  | "shuffleLibrary"
  | "move"
  | "removeAt"
  | "jump"
  | "clearUpcoming"
  | "startRadio"
  | "continueRadio"
  | "stopRadio"
>;

function useStableActions(p: Player): Actions {
  const latest = useRef(p);
  useLayoutEffect(() => {
    latest.current = p;
  });
  return useMemo(
    () => ({
      playTracks: (...a) => latest.current.playTracks(...a),
      enqueue: (...a) => latest.current.enqueue(...a),
      shuffleLibrary: () => latest.current.shuffleLibrary(),
      move: (...a) => latest.current.move(...a),
      removeAt: (...a) => latest.current.removeAt(...a),
      jump: (...a) => latest.current.jump(...a),
      clearUpcoming: () => latest.current.clearUpcoming(),
      startRadio: (...a) => latest.current.startRadio(...a),
      continueRadio: (...a) => latest.current.continueRadio(...a),
      stopRadio: () => latest.current.stopRadio(),
    }),
    [],
  );
}

/** The queue: played tracks, the current one, and what comes next, which can be
 * reordered, removed or cleared. Entry ids are queue positions. Memoised: it only
 * re-renders when the queue or the current track changes. */
const QueueList = memo(function QueueList({
  queue,
  index,
  actions,
  onSave,
  radio,
  ready,
  finite = false,
  local = false,
  narrow = false,
}: {
  queue: Track[];
  index: number;
  actions: Actions;
  /** Save as playlist: asks for a name and saves every track in the queue. */
  onSave?: ((tracks: Track[]) => void) | undefined;
  radio: RadioStatus | null;
  /** The player takes commands. */
  ready: boolean;
  /** Synchronized groups play a fixed queue, so radio can't continue it. */
  finite?: boolean;
  /** This device plays the queue, so its edits can be undone and the queue saved. */
  local?: boolean;
  narrow?: boolean;
}) {
  const value = useMemo(() => {
    const item = (t: Track, i: number): QueueItem => ({
      id: `q${i}`,
      title: t.title,
      artist: t.artist.name,
      album: t.album.name,
      artUrl: trackArt(t, 96),
      durationSec: t.durationMs / 1000,
    });
    return {
      history: queue.slice(0, index).map(item),
      current: queue[index] && item(queue[index], index),
      upNext: [],
      context: {
        label: "",
        items: queue.slice(index + 1).map((t, k) => item(t, index + 1 + k)),
      },
    };
  }, [queue, index]);
  const handlers = useMemo(() => {
    const at = (id: string) => Number(id.slice(1));
    return {
      onMoveUpNext: () => {},
      onMoveContext: (from: number, to: number) => actions.move(index + 1 + from, index + 1 + to),
      onRemove: (id: string) => actions.removeAt(at(id)),
      onPlay: (id: string) => actions.jump(at(id)),
      onClear: actions.clearUpcoming,
    };
  }, [actions, index]);
  // Radio continues from library music only: not streams or generated sound.
  const last = queue.at(-1);
  const continuable = !!last && !last.provider && !last.ambient;
  return (
    <QueueView
      queue={value}
      {...handlers}
      emptyState={
        queue.length === 0 && (
          <EmptyState
            icon={<ListMusic size={22} />}
            title="The queue is empty"
            body="Play an album or a track to fill it."
          />
        )
      }
      tools={local && <QueueSessions tracks={queue.length} narrow={narrow} />}
      onSaveAsPlaylist={onSave ? () => onSave(queue) : undefined}
      footer={
        !finite &&
        (radio || continuable) && (
          <RadioControls
            radio={radio}
            disabled={!ready}
            onStart={() => void defaultDiscovery().then(actions.continueRadio)}
            onContinue={actions.continueRadio}
            onStop={actions.stopRadio}
          />
        )
      }
    />
  );
});

/** The mix builder for either library, whichever one the picker shows. */
function BuilderScreen({
  scope,
  connected,
  start,
  narrow,
  onPlay,
  onSaved,
}: {
  scope: PlaylistScope;
  connected: boolean;
  start: MixStart;
  narrow: boolean;
  onPlay: (tracks: Track[], start: number) => void;
  onSaved: (message: string) => void;
}) {
  const api = useListeningApi(scope, connected)?.discovery ?? null;
  const store = usePlaylistStore();
  return (
    <MixBuilder
      api={api}
      scope={scope}
      library={scope === "device" ? deviceLibrary : library}
      start={start}
      narrow={narrow}
      onPlay={onPlay}
      onPlaylistSaved={(name) => {
        void store?.refresh(scope);
        onSaved(`Saved ${name} to Playlists`);
      }}
      onRecipeSaved={(saved) => onSaved(`Saved ${saved.name} to Recipes`)}
    />
  );
}

const deviceSource: LibrarySource = { kind: "device", ...deviceLibrary };
const defaultPlace: FolderPlace = { at: null, layout: "tiles", order: "number" };

/** The library to show: the chosen source, or downloads while the server is away. */
function useLibrarySources() {
  const { status } = useConnection();
  const monitor = useConnectionMonitor();
  const store = useDownloadStore();
  const marks = useDownloadMarks();
  // Server requests that can't get through tell the monitor, which checks and
  // switches the library to downloads.
  const online = useMemo<LibrarySource>(
    () =>
      monitor
        ? {
            kind: "server",
            ...makeLibrary(<T,>(path: string) =>
              server.get<T>(path).catch((e: unknown) => {
                monitor.report(e);
                throw e;
              }),
            ),
          }
        : serverSource,
    [monitor],
  );
  // Rebuilt when a download finishes or is removed.
  const offline = useMemo(
    () =>
      offlineSource(async (): Promise<OfflineData> => {
        const entries = store
          .getSnapshot()
          .entries.filter((e: DownloadEntry) => e.tracks.some((t) => marks.tracks.has(t.id)))
          .sort((a, b) => b.addedAt - a.addedAt);
        const tracks = new Map<string, Track[]>();
        if (entries.length) {
          const files = await store.library();
          for (const e of entries)
            tracks.set(
              e.key,
              e.tracks.map((t) => files.get(t.id)).filter((t): t is Track => !!t),
            );
        }
        return { entries, tracks };
      }),
    [store, marks],
  );
  return { device: deviceSource, remote: status === "offline" ? offline : online };
}

function Connected({
  info,
  android,
  os,
  onDisconnect,
  onConnect,
  setup,
  onSetup,
}: {
  info: ServerInfo | null;
  android: boolean;
  os: string;
  /** The setup guide is open. */
  setup: boolean;
  onSetup: (open: boolean) => void;
  onDisconnect: () => void;
  /** Without a server: opens the Connect screen. */
  onConnect: () => void;
}) {
  const account = info ? JSON.stringify([info.url, info.username]) : "device";
  const [choice, setChoice] = useRemembered<SourceChoice>(
    `tonearm.library.source.${account}`,
    "server",
  );
  const sources = useLibrarySources();
  const source = !info || choice === "device" ? sources.device : sources.remote;
  // Streaming needs the server: without a connection the option is hidden, and
  // the services' status is read again once it's back.
  const reach = useConnection().status;
  const reachable = !!info && reach !== "offline" && reach !== "signedOut";
  const providers = useProviderStatuses(reachable ? account : null);
  const streamingOn = reachable && !!providers.list?.some(providerOn);
  // Streaming while the server is reachable; offline, Downloads take its place.
  const streaming = !!info && choice === "streaming" && source.kind === "server" && streamingOn;
  const trackSource = (id: number) => (onDevice(id) ? sources.device : sources.remote);
  const backOnline = useBackOnline();
  const local = usePlayer(android);
  const reachability = useConnectionMonitor();
  useEffect(() => {
    if (local.skippedOffline) reachability?.report("Can't reach the server");
  }, [local.skippedOffline, reachability]);
  const { p: routed, route } = useCastPlayer(local, os === "linux" || os === "windows");
  // A scheduled station plays on this device only. While it's followed, the queue belongs to it.
  const notices = useNoticeStore();
  useTunerNotices(notices);
  const say = useStable((message: string, problem?: boolean) =>
    notices?.show({ id: "discover", message, tone: problem ? "problem" : "info" }),
  );
  const liveProblem = useCallback((message: string) => say(message, true), [say]);
  const { station: tunedTo } = useTuner();
  useEffect(() => {
    if (tunedTo) tunerStore.hear(local.queue.map((t) => t.id));
  }, [tunedTo, local.queue]);
  const follow = useFollow(local.current?.id, local.state === "stopped", liveProblem);
  const followed = !route.target && follow ? follow : null;
  const followingLive = !!followed?.live;
  const own =
    <A extends unknown[]>(play: (...args: A) => void) =>
    (...args: A) => {
      tunerStore.forget();
      play(...args);
    };
  const p: Player = {
    ...routed,
    playTracks: own(routed.playTracks),
    startRadio: own(routed.startRadio),
    shuffleLibrary: own(routed.shuffleLibrary),
    enqueue: followingLive
      ? () => say(`Leave ${followed?.name ?? "the station"} to change the queue`)
      : (tracks, where) => {
          flyToPlayer(tracks[0]);
          return routed.enqueue(tracks, where);
        },
  };
  // Live preview changes a local ambient track playing here, never a receiver's.
  const castingTo = route.target?.device.name ?? null;
  const playingId = !route.target && p.current?.ambient ? p.current.id : null;
  const playingTitle = p.current?.title ?? "";
  const ambientPlaying = useMemo(
    () => (playingId === null ? null : { id: playingId, title: playingTitle }),
    [playingId, playingTitle],
  );
  const openRoom = useActiveRoom();
  useEffect(() => {
    if (p.error) notices?.show(playbackNotice(p.error));
  }, [p.error, notices]);
  useEffect(() => {
    const n = local.skippedOffline;
    if (n)
      notices?.show({
        id: "skipped",
        message:
          n === 1
            ? "Skipped 1 track that isn't downloaded"
            : `Skipped ${n.toLocaleString()} tracks that aren't downloaded`,
      });
  }, [local.skippedOffline, notices]);
  const actions = useStableActions(p);
  const playlistActions = usePlaylistActions();
  // Playlists follow the library picker: server playlists, or this device's.
  const playlistScope: PlaylistScope = !info || source.kind === "device" ? "device" : "server";
  const playlistsEditable = playlistScope === "device" || source.kind !== "offline";
  const personal = usePersonal();
  const recentPlaylists = usePlaylists(playlistScope).list?.slice(0, 8) ?? [];
  const saveQueue = useMemo(
    () =>
      playlistActions
        ? (tracks: Track[]) => {
            const split = splitByScope(tracks);
            playlistActions.create(split.scope, split.tracks);
          }
        : undefined,
    [playlistActions],
  );
  const liveInfo = useLiveInfo(p.current, info ? account : null);
  const track = withLiveInfo(nowPlaying(p.current), p.current, liveInfo);
  const fallbackArt = useMemo(
    () => generatedCover(`${track.artist} — ${track.album}`),
    [track.artist, track.album],
  );
  const { palette, cover } = useCoverPalette(track.artUrl, undefined, fallbackArt);
  const desktop = !android;
  const {
    room,
    setRoom,
    available: roomAvailable,
  } = useListeningRoom(desktop, !!(p.current?.ambient ?? p.current?.provider?.ambient));
  const theme = useCoverTheme(cover, android, room);
  const materials = useMaterials();
  const [savedBindings, setBindings] = useRemembered("tonearm.shortcuts", defaultBindings);
  const bindings = { ...defaultBindings, ...savedBindings };
  useDocumentArtPalette(palette);
  const reducedMotion = useMediaQuery("(prefers-reduced-motion: reduce)");
  const narrow = useMediaQuery(android && !window.__tonearmTV ? androidPhoneQuery : narrowQuery);
  const sleepTimer = useSleepTimer();
  const sleepState = sleepTimer?.state;
  const sleepChoose = sleepTimer?.choose;
  const [sleepButton, sleepGlass] = useMemo(
    () =>
      (["ghost", "glass"] as const).map((variant) =>
        sleepState && sleepChoose ? (
          <SleepTimer state={sleepState} onChoose={sleepChoose} sheet={narrow} variant={variant} />
        ) : undefined,
      ),
    [sleepState, sleepChoose, narrow],
  );
  // Screens opened from another (an album from the library or search) stack up,
  // so Back returns to where you were. The library stays mounted underneath.
  const [stack, setStack] = useState<Screen[]>([{ kind: "library" }]);
  const screen = stack[stack.length - 1] ?? { kind: "library" };
  // Each source has its own cache: IDs and folder places only mean something within one.
  const [caches, setCaches] = useState(() => ({ source, cache: new LibraryCache() }));
  if (caches.source !== source) setCaches({ source, cache: new LibraryCache() });
  // Setting state while rendering re-renders at once, so the old cache is never committed.
  const browseCache = caches.cache;
  const deviceRevision = useRevision(useDevice().catalogRevision);
  const downloads = useDownloadStore();
  const serverRevision = useRevision(
    useSyncExternalStore(downloads.subscribe, () => downloads.getSnapshot().generation),
  );
  useLayoutEffect(() => {
    if (source.kind === "device") browseCache.refresh(deviceRevision);
    if (source.kind === "server") browseCache.refresh(serverRevision);
  }, [browseCache, deviceRevision, serverRevision, source.kind]);
  // The level meter of the playing row rests while the music does.
  useEffect(() => {
    document.documentElement.dataset.playback = p.playing ? "playing" : "paused";
  }, [p.playing]);
  useEffect(() => watchPresses(), []);
  useEffect(() => (narrow ? watchUnderGlass() : undefined), [narrow]);
  const [direction, setDirection] = useState<"forward" | "back">("forward");
  // On phones the library is always there below the other pages. It only makes an entrance when
  // its tab was chosen: uncovered by a page sliding away, it's already in view.
  const [arriving, setArriving] = useState(false);
  const detailPane = useRef<HTMLDivElement>(null);
  const [nowOpen, setNowOpen] = useState(false);
  const [view, setView] = useRemembered<LibraryView>("tonearm.library.view", "albums");
  const [serverFolders, setServerFolders] = useRemembered<FolderPlace>(
    "tonearm.library.folders",
    defaultPlace,
  );
  // Offline and device folders start at the top; their places aren't remembered.
  const [deviceFolders, setDeviceFolders] = useState<FolderPlace>(defaultPlace);
  const [offlineFolders, setOfflineFolders] = useState<FolderPlace>(defaultPlace);
  const folders = { device: deviceFolders, offline: offlineFolders, server: serverFolders }[
    source.kind
  ];
  const setFolders = {
    device: setDeviceFolders,
    offline: setOfflineFolders,
    server: setServerFolders,
  }[source.kind];
  const [tab, setTab] = useState<NowPlayingTab>("queue");
  const [query, setQuery] = useState("");
  // Filters belong to the library they were made in: its tags mean nothing in another.
  const [filtered, setFiltered] = useState<{ kind: string; filters: TrackFilters } | null>(null);
  const filters = filtered?.kind === source.kind ? filtered.filters : noFilters;
  const setFilters = useCallback(
    (next: TrackFilters) =>
      setFiltered(next === noFilters ? null : { kind: source.kind, filters: next }),
    [source.kind],
  );
  const filtering = filters !== noFilters;
  const [tool, setTool] = useState<LibraryTool>(null);
  const dock = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = dock.current;
    if (!narrow || !el) return;
    const measure = () => {
      if (el.offsetHeight)
        el.parentElement?.style.setProperty("--app-dock-height", `${el.offsetHeight}px`);
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [narrow]);
  const [outputOpen, setOutputOpen] = useState(false);
  const [outputVersion, setOutputVersion] = useState(0);
  const [signalOpen, setSignalOpen] = useState(false);
  const [outputName, setOutputName] = useState("…");
  const [lightOutputs, setLightOutputs] = useState<OutputDevice[]>([]);
  const inGroup = route.target?.kind === "connect" && isSendspinGroup(route.target.id);
  const volume = useVolume(route, os === "linux" || os === "windows", outputName);
  useEffect(() => {
    let live = true;
    let off: (() => void) | undefined;
    void cast
      .onVolumeError((message) => notices?.show({ id: "volume", tone: "problem", message }))
      .then(
        (unlisten) => {
          if (live) off = unlisten;
          else unlisten();
        },
        () => undefined,
      );
    return () => {
      live = false;
      off?.();
    };
  }, [notices]);
  // Now playing's extras. A passage repeats only in a file this device plays by itself.
  const [extras, setExtras] = useRemembered("tonearm.nowPlayingControls", NO_EXTRAS);
  const loopControl = useLoop(
    p.current,
    p.state !== "stopped" && !route.target && !followed && !openRoom,
    p.seekTargetMs ?? p.positionMs,
    outputName,
  );
  const loop = extras.loop ? loopControl : undefined;
  const chooseExtras = (next: NowPlayingExtras) => {
    // Nothing would show or clear a loop that kept repeating.
    if (!next.loop) loopControl?.onClear();
    setExtras(next);
  };
  const playFrom = useStable(usePlayFrom(p, route.target, followingLive));
  const [marksOf, setMarksOf] = useState<Track | null>(null);
  const [lyrics, setLyrics] = useState<{ id: number; value: Lyrics | null } | null>(null);
  const trackId = p.current?.id;
  const streamed = p.current?.provider;
  // Streamed music has no local analysis; a live station has no lyrics.
  const analysis = useAnalysis(
    info && sources.remote.kind === "server" && !streamed && !p.current?.ambient
      ? trackId
      : undefined,
  );
  // Live stations and ambient sound have no lyrics.
  const liveStation = !!streamed?.live || !!p.current?.ambient;
  const waveform = analysis?.status === "ready" ? analysis.waveform : undefined;
  const chapterStarts = useChapterStarts(p.current);
  // Lyrics for the current track, from its tags or a .lrc file on the server.
  useEffect(() => {
    if (trackId === undefined || liveStation) return;
    let live = true;
    (onDevice(trackId) ? deviceLibrary : library).lyrics(trackId).then(
      (l) => {
        if (live) setLyrics({ id: trackId, value: { lines: l.lines, source: l.source } });
      },
      () => {
        if (live) setLyrics({ id: trackId, value: null });
      },
    );
    return () => {
      live = false;
    };
  }, [trackId, liveStation]);
  const currentLyrics = lyrics && lyrics.id === trackId ? lyrics.value : null;
  // The desktop's media controls (MPRIS on Linux) show the current track.
  const current = p.current;
  useEffect(() => {
    if (!current || route.target) return;
    void media.metadata(current).catch(() => {});
  }, [current, route.target]);
  const { status } = useConnection();
  useConnectPrompt(route, !!info && status !== "offline", local.playing);
  useServerReports(local, outputName, !!info && !android && status !== "offline");
  useResume(local, `tonearm.resume.${account}`, info && !android ? "tonearm.resume" : undefined);

  // Re-read on every screen change: the Output device screen may have changed it.
  useEffect(() => {
    let live = true;
    const refresh = () =>
      void outputs.list().then(
        (l) => {
          if (live) {
            setOutputName(l.devices.find((d) => d.id === l.selected)?.name ?? l.selected);
            setLightOutputs(l.devices);
          }
        },
        () => {
          if (live) setOutputName("Unknown output");
        },
      );
    const off = android ? outputs.onAndroidChange(refresh) : outputs.onDesktopChange(refresh);
    refresh();
    return () => {
      live = false;
      void off?.then((release) => release());
    };
  }, [android, screen.kind, outputVersion]);

  const navigate = useCallback(
    (change: () => void) => {
      // The mobile pane already has an entrance animation. Keep the dock and
      // touch targets live while the new content comes in.
      if (narrow) change();
      else withViewTransition(change);
    },
    [narrow],
  );
  const root = (s: Screen) =>
    navigate(() => {
      const from = tabOf(stack[0]);
      setDirection(tabOf(s) > from ? "forward" : "back");
      setArriving(s.kind === "library" && from > 0);
      setStack([s]);
      setNowOpen(false);
    });
  const deviceEmpty = useDeviceEmpty(() => root({ kind: "ambient" }));
  const push = useCallback(
    (s: Screen) =>
      navigate(() => {
        setDirection("forward");
        setArriving(false);
        setStack((st) => [...st, s]);
        setNowOpen(false);
      }),
    [navigate],
  );
  const pop = useCallback(
    () =>
      navigate(() => {
        setDirection("back");
        setArriving(false);
        setStack((st) => (st.length > 1 ? st.slice(0, -1) : st));
      }),
    [navigate],
  );
  const { leaving, forward } = useForward({ stack, nowOpen, view, folders }, (place) =>
    navigate(() => {
      setDirection("forward");
      setArriving(false);
      setStack(place.stack);
      setNowOpen(place.nowOpen);
      if (place.folders !== folders) setFolders(place.folders);
    }),
  );
  // The page slides away as it does under a finger, so Back and the swipe look the same.
  const back = useCallback(() => {
    leaving();
    const pane = narrow ? detailPane.current : null;
    if (!pane || pane.hasAttribute("data-dismissed")) return pop();
    finishSwipe(pane, () => {
      if (pane === detailPane.current) pop();
    });
  }, [narrow, pop, leaving]);
  // Phones open a settings category as a screen of its own, so Back and the swipe return to
  // the list. Wide windows swap the category in place.
  const openSettingsCategory = (category: string, highlight?: string) => {
    if (narrow) push({ kind: "settings", category, highlight });
    else setStack((st) => [...st.slice(0, -1), { kind: "settings", category, highlight }]);
  };
  const toggleNow = (open: boolean) => navigate(() => setNowOpen(open));
  const playbackScreen = [
    "devices",
    "outputs",
    "receivers",
    "receiver",
    "connect",
    "connect-player",
    "room",
  ].includes(screen.kind);
  const receivers = useReceivers(
    route,
    playbackScreen || outputOpen,
    !!info && status !== "offline",
    source.kind === "device",
  );
  // Another view of the open page: Back still leaves the page, not the view.
  const showView = useCallback(
    (kind: ViewKind) => setStack((st) => [...st.slice(0, -1), { kind }]),
    [],
  );
  // The output label in the player bar opens the receiver in use, if any.
  const openOutput = () => {
    const target = route.target;
    if (!target) {
      setOutputOpen(true);
      return;
    }
    navigate(() => {
      setDirection("forward");
      setStack(
        target.kind === "connect"
          ? [{ kind: "connect" }, { kind: "connect-player", id: target.id }]
          : [{ kind: "receivers" }, { kind: "receiver", key: receiverKey(target) }],
      );
      setNowOpen(false);
    });
  };
  // The mini player window mirrors the player and sends its buttons here, so
  // they also work while casting. Phones have no mini player.
  const visualizer = engineVisualizer && (route.target ? null : engineVisualizer);
  const nextUp = p.queue[p.index + 1];
  const miniState: MiniState = {
    casting: !!route.target,
    theme,
    track: p.current
      ? {
          title: track.title,
          artist: track.artist,
          album: track.album,
          artUrl: track.artUrl,
          durationSec: track.durationSec,
          live: track.live,
        }
      : null,
    playing: p.playing,
    positionMs: p.seekTargetMs ?? p.positionMs,
    signalPath: p.signalPath,
    outputName: route.target?.device.name ?? outputName,
    next: nextUp ? { title: nextUp.title, artist: nextUp.artist.name } : null,
    shuffle: p.shuffle,
    repeat: p.repeat,
    follow: followed && { name: followed.name, live: followed.live },
  };
  const miniAct = (a: MiniAction) => {
    // Everyone hears the station together: only play and pause are left while it's live.
    if (followingLive && ["next", "previous", "shuffle", "repeat", "seek"].includes(a.type)) return;
    switch (a.type) {
      case "leave":
        return followed?.onLeave?.();
      case "rejoin":
        return followed?.onRejoin?.();
      case "playPause":
        return p.playPause();
      case "next":
        return p.next();
      case "previous":
        return p.previous();
      case "shuffle":
        return p.toggleShuffle();
      case "repeat":
        return p.cycleRepeat();
      case "seek":
        return p.seek(a.sec);
      case "openOutput":
        void windows.showMain();
        return openOutput();
      case "openSignalPath":
        void windows.showMain();
        return setSignalOpen(true);
    }
  };
  useMiniHost(miniState, miniAct, desktop);
  const openAlbum = useCallback(
    (album: Album) => {
      if (narrow)
        void browseCache.load(`album/${album.id}`, () => source.album(album.id)).catch(() => {});
      push({ kind: "album", album });
    },
    [narrow, browseCache, push, source],
  );
  const openArtist = useCallback(
    (artist: Artist) => {
      if (narrow)
        void browseCache
          .load(`artist/${artist.id}`, () => source.artist(artist.id))
          .catch(() => {});
      push({ kind: "artist", artist });
    },
    [narrow, browseCache, push, source],
  );
  const changeFolder = useCallback(
    (next: FolderPlace) => {
      if (folderKey(next.at) !== folderKey(folders.at)) {
        const up =
          !next.at ||
          (next.at.rootId === folders.at?.rootId && next.at.path.length < folders.at.path.length);
        setDirection(up ? "back" : "forward");
        if (narrow)
          void browseCache
            .load(folderKey(next.at), () => source.folders(next.at ?? undefined))
            .catch(() => {});
      }
      setFolders(next);
    },
    [folders.at, setFolders, browseCache, narrow, source],
  );
  const currentId = p.current?.id ?? null;
  const currentHeart = useFavourite("track", p.current?.id);
  const favouriteStore = useFavourites();
  const listening = useListeningApi(playlistScope, !!info && status !== "offline");
  const [historyPaused, setHistoryPaused] = useState(false);
  useEffect(() => {
    history.get().then(
      (h) => setHistoryPaused(h?.paused ?? false),
      () => undefined,
    );
  }, [stack]);
  const resumeHistory = useCallback(
    () =>
      void history.setPaused(false).then(
        () => setHistoryPaused(false),
        () => undefined,
      ),
    [],
  );
  // Undefined: closed; null: a new smart playlist.
  const [smartEditing, setSmartEditing] = useState<SmartPlaylist | null | undefined>(undefined);
  const [stationSaving, setStationSaving] = useState<StationEditing | null>(null);
  const [smartDeleting, setSmartDeleting] = useState<{ id: string; name: string } | null>(null);
  const saveMix = useStable((name: string, tracks: Track[]) => {
    const date = new Date().toLocaleDateString(undefined, {
      day: "numeric",
      month: "short",
      year: "numeric",
    });
    playlistActions?.create(playlistScope, tracks, `${name} ${date}`);
  });
  const openMix = (id: string) => push({ kind: "mix", id, scope: playlistScope });
  // Albums and artists from the other library switch the picker first.
  const goAlbum = useStable((album: Album) => {
    if (trackSource(album.id) === source) openAlbum(album);
    else {
      setChoice(onDevice(album.id) ? "device" : "server");
      push({ kind: "album", album });
    }
  });
  const openTrackAlbum = (t: Track) =>
    void trackSource(t.id)
      .album(t.album.id)
      .then(goAlbum, (e: unknown) =>
        notices?.show({
          id: "album",
          tone: "problem",
          message: `Couldn’t open ${t.album.name}: ${errorText(e)}`,
        }),
      );
  const goArtist = useStable((artist: Artist) => {
    if (trackSource(artist.id) === source) openArtist(artist);
    else {
      setChoice(onDevice(artist.id) ? "device" : "server");
      push({ kind: "artist", artist });
    }
  });

  const openArtistById = (id: number, name: string) =>
    void trackSource(id)
      .artist(id)
      .then(goArtist, (e: unknown) =>
        notices?.show({
          id: "artist",
          tone: "problem",
          message: `Couldn’t open ${name}: ${errorText(e)}`,
        }),
      );
  const [exploring, setExploring] = useRemembered<ExploreKind>("explore", "map");

  const openPerson = useCallback((person: PersonRef) => push({ kind: "person", person }), [push]);
  const playingTrack = p.current;
  const creditPerson = playingTrack
    ? (credit: TrackCredit) => openPerson(personOf(playingTrack, credit))
    : undefined;
  // Artwork and booklets, over the page or the Listening Room.
  const [reader, setReader] = useState<{
    album: ReaderAlbum;
    account: string;
    inRoom: boolean;
  } | null>(null);
  const openReader = useCallback(
    (album: ReaderAlbum) => setReader({ album, account, inRoom: false }),
    [account],
  );
  const roomAlbum = readerAlbumOf(p.current);
  // A booklet read in the room belongs to the album playing there.
  if (
    reader &&
    (reader.account !== account || (reader.inRoom && (!room || reader.album.id !== roomAlbum?.id)))
  )
    setReader(null);
  const readerView = reader && (
    <AlbumReader
      key={`${reader.account}/${reader.album.id}`}
      album={reader.album}
      onClose={() => setReader(null)}
    />
  );

  const positionSec = (p.seekTargetMs ?? p.positionMs) / 1000;
  const detach = () => {
    void invoke("visualizer_show").catch((error: unknown) =>
      notices?.show({ id: "visualizer", tone: "problem", message: errorText(error) }),
    );
  };
  const editScenes = () => {
    setOutputOpen(false);
    root({ kind: "settings", category: "playback", highlight: "Listening scenes" });
  };
  const views = (
    <>
      <ScenesButton narrow={narrow} onEdit={editScenes} />
      {extras.glitch && !route.target && p.current && <MarkGlitch narrow={narrow} />}
      {roomAvailable && (
        <ViewActions desktop={desktop} narrow={narrow} open={() => setRoom(true)} detach={detach} />
      )}
    </>
  );
  // Ambient sound moves in the Listening Room, unless the system asks for less motion.
  const ambientMix = p.current?.ambient ?? p.current?.provider?.ambient;
  const movingCover = room && ambientMix && !reducedMotion ? ambientLayers(ambientMix) : undefined;
  const roomView = room && (
    <ListeningRoom
      movingCover={movingCover}
      ambient={ambientMix}
      reducedMotion={reducedMotion}
      p={p}
      track={track}
      position={positionSec}
      waveform={waveform}
      desktop={desktop}
      narrow={narrow}
      source={visualizer}
      volume={volume}
      follow={followed}
      onReader={
        roomAlbum ? () => setReader({ album: roomAlbum, account, inRoom: true }) : undefined
      }
      close={() => setRoom(false)}
    />
  );
  useShortcuts(desktop, bindings, (action) => {
    switch (action) {
      case "back":
        return followingLive ? undefined : p.seek(Math.max(0, positionSec - 10));
      case "forward":
        return followingLive ? undefined : p.seek(Math.min(track.durationSec, positionSec + 10));
      case "room":
        return setRoom(!room);
      case "mini":
        return void windows.showMini();
      case "visualizer":
        return detach();
      default:
        return miniAct({ type: action });
    }
  });
  // Albums and artists opened from the library still count as the library.
  const onLibrary = stack[0]?.kind === "library";

  const inFolder = view === "folders" && folders.at !== null;
  const selectTool = useCallback((next: LibraryTool) => {
    if (next !== "search") {
      setQuery("");
      setFiltered(null);
    }
    setTool(next);
  }, []);
  const mobileTools = useMemo(
    () => (narrow ? { open: tool, select: selectTool } : undefined),
    [narrow, tool, selectTool],
  );
  const goBack = () => {
    if (dismissTvPopup()) return;
    const menu = document.querySelector(".ta-menu-layer[data-open]");
    if (menu) return void menu.dispatchEvent(new Event("cancel", { cancelable: true }));
    // The one on top: a reader can be open over the Listening Room.
    const dialog =
      document.activeElement?.closest<HTMLDialogElement>("dialog[open]") ??
      [...document.querySelectorAll<HTMLDialogElement>("dialog[open]")].at(-1);
    if (dialog) dialog.close();
    else if (nowOpen) {
      leaving();
      toggleNow(false);
    } else if (stack.length > 1) back();
    else if (!onLibrary) {
      leaving();
      root({ kind: "library" });
    } else if (tool || query || filtering) selectTool(null);
    else if (inFolder && folders.at) {
      leaving();
      changeFolder({
        ...folders,
        at: parentFolders(folders.at, browseCache).at(-1) ?? null,
      });
    }
  };
  const handleBack = useEffectEvent(goBack);
  const handleForward = useEffectEvent(() => {
    if (!document.querySelector("dialog[open], .ta-menu-layer[data-open]")) forward();
  });
  useEffect(() => {
    if (!android) return watchSideButtons(handleBack, handleForward);
  }, [android]);
  const tvPopup = useSyncExternalStore(watchTvPopups, tvPopupOpen);
  const [cardsOpen, setCardsOpen] = useState(false);
  const interceptBack =
    android &&
    (tvPopup ||
      room ||
      !!reader ||
      nowOpen ||
      outputOpen ||
      signalOpen ||
      stack.length > 1 ||
      !onLibrary ||
      !!tool ||
      !!query ||
      filtering ||
      !!personal?.open ||
      !!marksOf ||
      cardsOpen ||
      inFolder);
  useEffect(() => {
    if (!interceptBack) return;
    const listener = onBackButtonPress(() => handleBack());
    return () => {
      void listener.then((l) => l.unregister());
    };
  }, [interceptBack]);

  const viewIndex = browseViews.indexOf(view);
  const changeView = useCallback(
    (next: LibraryView) => {
      setDirection(browseViews.indexOf(next) < viewIndex ? "back" : "forward");
      setView(next);
    },
    [setView, viewIndex],
  );
  const detailSwipe = useSwipe({
    scope: `${screen.kind}/${stack.length}`,
    tapSelector: "[data-browse-link], .app-back",
    right: stack.length > 1 ? back : undefined,
    onSlide: (dx, width) => {
      const pane = detailPane.current;
      if (!pane || pane.hasAttribute("data-dismissed")) return;
      pane.toggleAttribute("data-dragging", width > 0);
      pane.style.setProperty("--detail-pull", `${dx}px`);
    },
  });
  const openDownloads = () => (narrow ? push({ kind: "downloads" }) : root({ kind: "downloads" }));
  const signedIn = !!info;
  const downloadsButton = useMemo(
    () =>
      signedIn ? (
        <>
          {android && <CardScanButton />}
          <DownloadsButton />
        </>
      ) : undefined,
    [android, signedIn],
  );
  const chooseSource = useStable((next: SourceChoice) => {
    setChoice(next);
    setQuery("");
    setFiltered(null);
    // Pages that follow the picker stay open with the other library's data.
    setStack((st) => {
      const kind = st[0]?.kind;
      return [{ kind: kind && FOLLOWS_SOURCE.has(kind) ? (kind as RootKind) : "library" }];
    });
  });
  const device = source.kind === "device";
  // Keeps the words: the Streaming library searches them with the services.
  const searchStreaming = useMemo(
    () => (streamingOn && source.kind === "server" ? () => setChoice("streaming") : undefined),
    [streamingOn, source.kind, setChoice],
  );
  const openPlace = useCallback(
    (place: ProviderPlace) => push({ kind: "provider", place }),
    [push],
  );
  const openSettings = useStable(() => root({ kind: "settings" }));
  const openAbout = useStable(() => {
    if (narrow) setStack([{ kind: "settings" }, { kind: "settings", category: "about" }]);
    else setStack([{ kind: "settings", category: "about" }]);
    setNowOpen(false);
  });
  const disconnect = useStable(onDisconnect);
  const libraryPicker = useMemo(
    () =>
      signedIn ? (
        <SourcePicker
          value={device ? "device" : streaming ? "streaming" : "server"}
          onChange={chooseSource}
          streaming={streamingOn}
        />
      ) : null,
    [signedIn, device, streaming, streamingOn, chooseSource],
  );
  const connectionPill = useMemo(
    () =>
      info && narrow ? (
        <ConnectionPill info={info} onDisconnect={disconnect} onSettings={openSettings} />
      ) : null,
    [info, narrow, disconnect, openSettings],
  );
  const libraryNotice = useMemo(
    () => backOnline ?? (device ? <ScanNotice /> : null),
    [backOnline, device],
  );
  const shuffleLibrary = useCallback(
    () =>
      void source.random().then(
        (tracks) => {
          if (tracks.length) actions.playTracks(tracks, 0);
        },
        () => {},
      ),
    [source, actions],
  );
  // The server's Ambient sound tab opens the same mixer as This device.
  const currentTrack = p.current;
  const dsd = isDsd(p.signalPath);
  const ambientTab = useMemo(
    () => (
      <AmbientPanel
        sleepTimer={sleepButton}
        onPlay={actions.playTracks}
        playing={ambientPlaying}
        castingTo={castingTo}
        narrow={narrow}
        current={currentTrack}
        dsd={dsd}
      />
    ),
    [sleepButton, actions.playTracks, ambientPlaying, castingTo, narrow, currentTrack, dsd],
  );
  // Ambient sound shows its settings where lyrics would be. TV leaves them out for now.
  const ambientNow = p.current && presetOf(p.current) && (
    <AmbientNowSettings
      track={p.current}
      local={!route.target && !!p.current.ambient}
      positionSec={p.positionMs / 1000}
      onPlay={actions.playTracks}
      onOpenMixer={(preset) => {
        toggleNow(false);
        push({ kind: "ambient", preset });
      }}
    />
  );
  const libraryEl = streaming ? (
    <StreamingPage
      key={account}
      statuses={providers.list}
      picker={libraryPicker}
      connection={connectionPill}
      narrow={narrow}
      query={query}
      onQuery={setQuery}
      onOpen={openPlace}
      ambient={ambientTab}
      currentId={currentId}
      onPlay={actions.playTracks}
      onQueue={actions.enqueue}
    />
  ) : (
    <LibraryScreen
      key={source.kind}
      sourceLabel={device ? "This device" : source.kind === "offline" ? "Downloads" : "Server"}
      sourcePicker={libraryPicker}
      connection={connectionPill}
      notice={libraryNotice}
      empty={device ? deviceEmpty : null}
      shuffleLabel={source.kind === "offline" ? "Shuffle downloads" : "Shuffle library"}
      view={view}
      onView={changeView}
      folders={folders}
      onFolders={changeFolder}
      onOpenAlbum={openAlbum}
      onOpenArtist={openArtist}
      query={query}
      onQuery={setQuery}
      filters={filters}
      onFilters={setFilters}
      onPlayFrom={playFrom}
      mobileTools={mobileTools}
      currentId={currentId}
      onPlay={actions.playTracks}
      onQueue={actions.enqueue}
      onShuffleLibrary={shuffleLibrary}
      downloadsButton={downloadsButton}
      onSearchStreaming={searchStreaming}
    />
  );
  const ready = receivers.entries.filter(
    (e) => e.status === "available" || e.status === "playing",
  ).length;
  const receiversSummary = !receivers.loaded
    ? "Checking…"
    : receivers.entries.length === 0
      ? "None added yet"
      : `${ready} available`;
  const receiverEntry = (key: string) => {
    const entry = receivers.entries.find((e) => receiverKey(e.target) === key);
    if (!entry) {
      return receivers.loaded ? (
        <EmptyState
          icon={<Cast size={22} />}
          title="This receiver is no longer listed"
          body="It may have been removed in the server admin. Go back to see the receivers."
        />
      ) : (
        <p className="ta-secondary">Looking for this receiver…</p>
      );
    }
    return (
      <ReceiverPage
        entry={entry}
        route={route}
        receivers={receivers}
        queue={
          <QueueList
            queue={p.queue}
            index={p.index}
            actions={actions}
            onSave={saveQueue}
            radio={p.radio}
            ready={p.ready}
          />
        }
        nowPlaying={
          entry.connected && p.current ? `${p.current.title} · ${p.current.artist.name}` : null
        }
        serverLights={info?.role === "admin" ? serverLighting : null}
      />
    );
  };
  const soundFormat = processingFormat(local.signalPath);
  const picker = useMemo(
    () =>
      signedIn ? (
        <SourcePicker value={device ? "device" : "server"} onChange={chooseSource} />
      ) : null,
    [signedIn, device, chooseSource],
  );
  const openPlaylist = useStable((playlist: PlaylistSummary) =>
    push({ kind: "playlist", scope: playlistScope, playlist }),
  );
  const inbox = useInbox(
    playlistScope,
    playlistScope === "device" ? deviceRevision : serverRevision,
  );
  const unread = unreadText(inbox.data);
  const openTag = useStable((tag: Label) => push({ kind: "tag", tag, scope: playlistScope }));
  const openUpdates = useStable(() => root({ kind: "settings", category: "updates" }));
  const openRecap = useStable(() => push({ kind: "recap" }));
  const openMixOf = useStable((m: { id: string }) => openMix(m.id));
  const newSmart = useStable(() => setSmartEditing(null));
  const playStation = useStable((station: Station) => actions.startRadio(station));
  const mixRadio = useMemo(
    () => ({ ready: p.ready, blocked: inGroup, play: playStation }),
    [p.ready, inGroup, playStation],
  );
  // Discover: the builder, recipes and scheduled stations.
  const online = !!info && status !== "offline" && status !== "signedOut";
  const [discoverVersion, setDiscoverVersion] = useState(0);
  const [newStation, setNewStation] = useState(false);
  const openBuilder = useStable((start: MixStart, scope: PlaylistScope = playlistScope) =>
    push({ kind: "builder", scope, start }),
  );
  const openStation = useStable((station: { id: string; name: string }) =>
    push({ kind: "station", id: station.id, name: station.name }),
  );
  const joinBlocked = route.target
    ? `Music is playing on ${route.target.device.name}. Switch to this device to join live.`
    : null;
  const discoverActions = useMemo<DiscoverActions>(
    () => ({
      onPlay: actions.playTracks,
      onBuild: (mode?: FullRecipe["mode"]) => openBuilder(mode ? { recipe: { mode } } : {}),
      onRecipe: (saved) => openBuilder({ saved }),
      version: discoverVersion,
      cards: playlistScope === "server",
      listenBrainz: online && playlistScope === "server" && (
        <ListenBrainzPicks key={account} onPlay={actions.playTracks} />
      ),
      scheduled: online && playlistScope === "server" && (
        <BroadcastsSection
          blocked={joinBlocked}
          say={say}
          onOpen={openStation}
          onNew={() => setNewStation(true)}
          version={discoverVersion}
        />
      ),
    }),
    [
      actions,
      account,
      openBuilder,
      openStation,
      discoverVersion,
      online,
      playlistScope,
      joinBlocked,
      say,
    ],
  );
  const serverListening = useListeningApi("server", online);
  const serverPlaylists = usePlaylists("server").list ?? [];
  const editSmart = useStable(
    (id: string) =>
      void listening
        ?.smart(id)
        .then(setSmartEditing, (e: unknown) =>
          notices?.show({ id: "smart", message: errorText(e), tone: "problem" }),
        ),
  );
  const deleteSmart = useStable((id: string, name: string) => setSmartDeleting({ id, name }));
  // Pages opened from another page get a Back button; tab and sidebar roots don't.
  const withBack = (entry: Screen, node: ReactNode) =>
    entry === stack[0] ? (
      node
    ) : (
      <>
        <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={back} className="app-back">
          Back
        </Button>
        {node}
      </>
    );
  // A page that fails shows a message in its place; the player and the other pages go on.
  const guarded = (entry: Screen, node: ReactNode) => (
    <ErrorBoundary
      resetKey={entry}
      action={
        entry !== stack[0] && (
          <Button variant="ghost" onClick={back}>
            Back
          </Button>
        )
      }
    >
      {node}
    </ErrorBoundary>
  );
  const discoverPage = (kind: (typeof VIEWS.discover)[number], node: ReactNode) => (
    <Views
      key="discover"
      title="Discover"
      picker={narrow ? null : picker}
      value={kind}
      onChange={showView}
      views={[
        { id: "mixes", label: "Picks and mixes" },
        { id: "explore", label: "Explore" },
        {
          id: "inbox",
          label: inbox.data?.unread
            ? `New music · ${inbox.data.unread.toLocaleString("en")}`
            : "New music",
        },
        { id: "tags", label: "Tags" },
      ]}
    >
      {node}
    </Views>
  );
  const historyPage = (kind: (typeof VIEWS.history)[number], node: ReactNode) => (
    <Views
      key="history"
      title="History"
      picker={narrow ? null : picker}
      value={kind}
      onChange={showView}
      views={[
        { id: "history", label: "Plays" },
        { id: "stats", label: "Stats" },
      ]}
    >
      {node}
    </Views>
  );
  // Phones reach these from the Output tab, which lists them with their state.
  const outputPage = (entry: Screen, kind: (typeof VIEWS.output)[number], node: ReactNode) =>
    narrow ? (
      withBack(entry, node)
    ) : (
      <Views
        key="output"
        title="Output"
        value={kind}
        onChange={showView}
        views={[
          { id: "devices", label: "This device" },
          { id: "receivers", label: "Receivers" },
          ...(info ? [{ id: "connect" as const, label: "Tonearm Connect" }] : []),
        ]}
      >
        {node}
      </Views>
    );
  const printCards = (cards: string[]) => push({ kind: "card-print", cards });
  // Only an active scan can reuse a direct cast. An explicit “here” always leaves it.
  const playCard = async (
    result: CardResult,
    card: CardPreview,
    output: CardOutput | null,
    current?: () => boolean,
  ) => {
    const direct = !!current && route.target?.kind === "direct";
    const destination = direct ? routed : local;
    const message = await finishCard(result, card, output, {
      target: route.target,
      attach: (target) => route.choose(target, "follow"),
      current,
      playHere: route.leave,
      playTracks: (tracks) => own(destination.playTracks)(tracks, 0),
      startRadio: own(destination.startRadio),
    });
    if (!current || current()) notices?.show({ id: "card", message });
  };
  const withCards = (content: ReactNode) => (
    <MusicCardsHost
      signedIn={!!info}
      playing={local.playing}
      target={route.target}
      offline={!online}
      android={android}
      narrow={narrow}
      onPlay={playCard}
      onPrint={printCards}
      onConnect={onConnect}
      onOpenChange={setCardsOpen}
    >
      {content}
    </MusicCardsHost>
  );
  const smartDialogs = (
    <>
      {smartEditing !== undefined && listening && (
        <SmartEditor
          api={listening}
          editing={smartEditing}
          scope={playlistScope}
          codecs={CODECS}
          sampleRates={SAMPLE_RATES}
          onClose={() => setSmartEditing(undefined)}
          onSaved={(saved) => {
            const wasNew = smartEditing === null;
            setSmartEditing(undefined);
            if (wasNew) openMix(`smart-${saved.id}`);
            else
              setStack((st) => [
                ...st.slice(0, -1),
                { kind: "mix", id: `smart-${saved.id}`, scope: playlistScope },
              ]);
          }}
        />
      )}
      <Dialog
        open={smartDeleting !== null}
        onClose={() => setSmartDeleting(null)}
        title={smartDeleting ? `Delete ${smartDeleting.name}?` : "Delete smart playlist?"}
        actions={
          <>
            <Button onClick={() => setSmartDeleting(null)}>Keep smart playlist</Button>
            <Button
              variant="primary"
              onClick={() => {
                const d = smartDeleting;
                setSmartDeleting(null);
                if (d && listening)
                  listening
                    .deleteSmart(d.id)
                    .then(back, (e: unknown) =>
                      notices?.show({ id: "smart", message: errorText(e), tone: "problem" }),
                    );
              }}
            >
              Delete
            </Button>
          </>
        }
      >
        <p>The music stays in the library.</p>
      </Dialog>
    </>
  );
  const renderScreen = (screen: Screen) =>
    screen.kind === "album" ? (
      <AlbumScreen
        album={screen.album}
        mobile={narrow}
        currentId={currentId}
        onPlay={actions.playTracks}
        onQueue={actions.enqueue}
        onBack={back}
        onOpenAlbum={openAlbum}
        onPerson={openPerson}
      />
    ) : screen.kind === "person" ? (
      <PersonScreen
        key={`${screen.person.source}/${screen.person.id}`}
        person={screen.person}
        currentId={currentId}
        onPlay={actions.playTracks}
        onQueue={actions.enqueue}
        onOpenAlbum={openTrackAlbum}
        onBack={back}
      />
    ) : screen.kind === "artist" ? (
      <ArtistScreen artist={screen.artist} onOpenAlbum={openAlbum} onBack={back} />
    ) : screen.kind === "devices" ? (
      outputPage(
        screen,
        "devices",
        <DevicesScreen
          scenes={!narrow && <ScenesPanel narrow={narrow} onEdit={editScenes} />}
          sync={info && <SyncReceiver key={info.url + info.username} />}
          android={android}
          dsd={dsd}
          format={soundFormat}
          compact={narrow}
          castRoute={route}
        />,
      )
    ) : screen.kind === "outputs" ? (
      <OutputHub
        scenes={<ScenesPanel narrow={narrow} onEdit={editScenes} />}
        onConnect={info ? () => push({ kind: "connect" }) : undefined}
        outputName={route.target ? `Playing on ${route.target.device.name}` : outputName}
        receiversText={receiversSummary}
        onDevice={() => push({ kind: "devices" })}
        onReceivers={() => push({ kind: "receivers" })}
      />
    ) : screen.kind === "receivers" ? (
      outputPage(
        screen,
        "receivers",
        <ReceiversScreen
          receivers={receivers}
          canManage={info?.role === "admin"}
          onOpen={(e) => push({ kind: "receiver", key: receiverKey(e.target) })}
        />,
      )
    ) : screen.kind === "receiver" ? (
      withBack(screen, receiverEntry(screen.key))
    ) : screen.kind === "connect" ? (
      outputPage(
        screen,
        "connect",
        <ConnectScreen
          route={route}
          narrow={narrow}
          onOpen={(id) => push({ kind: "connect-player", id })}
          serverUrl={status !== "offline" ? info?.url : undefined}
          rooms={
            info && status !== "offline" ? (
              <SharedListening narrow={narrow} onOpen={(r) => push({ kind: "room", id: r.id })} />
            ) : undefined
          }
        />,
      )
    ) : screen.kind === "room" ? (
      info && status !== "offline" ? (
        <RoomScreen key={screen.id} id={screen.id} narrow={narrow} onBack={back} />
      ) : (
        <Problem message="Shared listening needs the server. Connect to it to open the room." />
      )
    ) : screen.kind === "connect-player" ? (
      withBack(
        screen,
        <ConnectPlayerScreen key={screen.id} id={screen.id} route={route} volume={volume} />,
      )
    ) : screen.kind === "you" ? (
      <YouScreen
        title={
          info && playlistScope === "server"
            ? `${info.username} · ${new URL(info.url).host}`
            : "This device"
        }
        picker={picker}
        api={listening}
        favouriteCount={favouriteStore?.count(playlistScope, "track") ?? 0}
        onFavourites={() => push({ kind: "favourites" })}
        onHistory={() => push({ kind: "history" })}
        onMix={(m) => openMix(m.id)}
        onNewSmart={() => setSmartEditing(null)}
        onDiscover={() => push({ kind: "mixes" })}
        onBuild={() => openBuilder({})}
        onAmbient={() => push({ kind: "ambient" })}
        onCards={info && playlistScope === "server" ? () => push({ kind: "cards" }) : undefined}
        unread={unread}
        playlists={
          <PlaylistsPage
            key={playlistScope}
            scope={playlistScope}
            editable={playlistsEditable}
            mobile
            onOpen={openPlaylist}
          />
        }
      />
    ) : screen.kind === "cards" ? (
      withBack(screen, <CardsScreen android={android} narrow={narrow} onPrint={printCards} />)
    ) : screen.kind === "card-print" ? (
      withBack(screen, <CardPrintScreen initial={screen.cards} android={android} />)
    ) : screen.kind === "favourites" ? (
      withBack(
        screen,
        <FavouritesPage
          key={playlistScope}
          api={listening}
          picker={narrow ? null : picker}
          onPlay={actions.playTracks}
          onAlbum={goAlbum}
          onArtist={goArtist}
        />,
      )
    ) : screen.kind === "history" ? (
      withBack(
        screen,
        historyPage(
          "history",
          <HistoryPage
            key={playlistScope}
            api={listening}
            paused={historyPaused}
            onResume={resumeHistory}
            onPlay={actions.playTracks}
          />,
        ),
      )
    ) : screen.kind === "stats" ? (
      withBack(
        screen,
        historyPage(
          "stats",
          <StatsPage
            onRecap={playlistScope === "server" && status !== "offline" ? openRecap : undefined}
            key={playlistScope}
            api={listening}
            onPlay={actions.playTracks}
            onArtist={goArtist}
            onAlbum={goAlbum}
          />,
        ),
      )
    ) : screen.kind === "recap" ? (
      withBack(screen, <RecapScreen />)
    ) : screen.kind === "mixes" ? (
      withBack(
        screen,
        discoverPage(
          "mixes",
          <DiscoverPage
            key={playlistScope}
            api={listening}
            onOpen={openMixOf}
            onNewSmart={newSmart}
            radio={mixRadio}
            discover={discoverActions}
          />,
        ),
      )
    ) : screen.kind === "explore" ? (
      withBack(
        screen,
        discoverPage(
          "explore",
          <ExploreView
            key={playlistScope}
            api={listening?.discovery ?? null}
            device={playlistScope === "device"}
            kind={exploring}
            narrow={narrow}
            onKind={setExploring}
            onPlay={actions.playTracks}
            onArtist={openArtistById}
            onPerson={openPerson}
          />,
        ),
      )
    ) : screen.kind === "inbox" ? (
      withBack(
        screen,
        discoverPage(
          "inbox",
          <InboxPage
            key={playlistScope}
            scope={playlistScope}
            inbox={inbox}
            onSettings={openUpdates}
            currentId={currentId}
            onPlay={actions.playTracks}
            onQueue={actions.enqueue}
          />,
        ),
      )
    ) : screen.kind === "tags" ? (
      withBack(
        screen,
        discoverPage(
          "tags",
          <TagsPage key={playlistScope} scope={playlistScope} onOpen={openTag} />,
        ),
      )
    ) : screen.kind === "tag" ? (
      withBack(
        screen,
        <TagPage
          key={`${screen.scope}:${screen.tag.id}`}
          scope={screen.scope}
          tag={screen.tag}
          currentId={currentId}
          onPlay={actions.playTracks}
          onQueue={actions.enqueue}
          onAlbum={goAlbum}
          onPlaylist={openPlaylist}
          onGone={back}
        />,
      )
    ) : screen.kind === "builder" ? (
      withBack(
        screen,
        <BuilderScreen
          scope={screen.scope}
          connected={online}
          start={screen.start}
          narrow={narrow}
          onPlay={actions.playTracks}
          onSaved={(message) => {
            say(message);
            setDiscoverVersion((v) => v + 1);
          }}
        />,
      )
    ) : screen.kind === "station" ? (
      withBack(
        screen,
        online ? (
          <BroadcastScreen
            key={screen.id}
            id={screen.id}
            name={screen.name}
            blocked={joinBlocked}
            say={say}
            listening={serverListening}
            playlists={serverPlaylists}
            narrow={narrow}
            onGone={() => {
              setDiscoverVersion((v) => v + 1);
              back();
            }}
          />
        ) : (
          <Problem message="Scheduled stations need the server. Connect to it to open this one." />
        ),
      )
    ) : screen.kind === "provider" ? (
      withBack(
        screen,
        <ProviderPage
          key={JSON.stringify(screen.place)}
          place={screen.place}
          onOpen={openPlace}
          currentId={currentId}
          onPlay={actions.playTracks}
          onQueue={actions.enqueue}
        />,
      )
    ) : screen.kind === "mix" ? (
      withBack(
        screen,
        <MixPage
          key={`${screen.scope}:${screen.id}`}
          api={listening}
          id={screen.id}
          onPlay={actions.playTracks}
          onSave={saveMix}
          onEdit={editSmart}
          onDelete={deleteSmart}
        />,
      )
    ) : screen.kind === "playlists" ? (
      <PlaylistsPage
        key={playlistScope}
        scope={playlistScope}
        editable={playlistsEditable}
        mobile={narrow}
        picker={picker}
        onOpen={openPlaylist}
      />
    ) : screen.kind === "playlist" ? (
      <PlaylistPage
        key={`${screen.scope}:${screen.playlist.id}`}
        scope={screen.scope}
        summary={screen.playlist}
        editable={screen.scope === "device" || source.kind !== "offline"}
        offline={screen.scope === "server" && status === "offline"}
        mobile={narrow}
        onPlay={actions.playTracks}
        onBack={back}
      />
    ) : screen.kind === "downloads" ? (
      withBack(screen, <DownloadsPage android={android} onPlay={actions.playTracks} />)
    ) : screen.kind === "ambient" ? (
      withBack(
        screen,
        <AmbientScreen
          key={JSON.stringify(screen.preset ?? null)}
          initial={screen.preset}
          sleepTimer={sleepButton}
          onPlay={actions.playTracks}
          playing={ambientPlaying}
          castingTo={castingTo}
          narrow={narrow}
          current={p.current}
          dsd={dsd}
        />,
      )
    ) : screen.kind === "settings" ? (
      <Settings
        narrow={narrow}
        category={screen.category}
        highlight={screen.highlight}
        onCategory={openSettingsCategory}
        onBack={back}
        categories={[
          {
            id: "library",
            label: "Library",
            summary: info
              ? "Your server, music on this device and streaming services"
              : "Music on this device and connecting a server",
            icon: <Library size={18} />,
            keywords: "folders sources server account youtube tunein",
            content: (
              <div className="app-stacks">
                <div className="app-stack">
                  {info ? null : <ConnectServerSection onConnect={onConnect} />}
                  {narrow && info && (
                    <section className="app-account" aria-label="Server connection">
                      <span>
                        {info.username} · {info.url}
                      </span>
                      {!info.checkCertificate && (
                        <span className="app-account__warning">Certificate not checked</span>
                      )}
                      <Button icon={<LogOut size={16} />} onClick={onDisconnect}>
                        Disconnect
                      </Button>
                    </section>
                  )}
                  <DeviceFoldersSection />
                </div>
                {info && status !== "offline" && (
                  <StreamingSettings statuses={providers.list} onSaved={providers.refresh} />
                )}
              </div>
            ),
          },
          {
            id: "playback",
            label: "Playback",
            summary: "Crossfade, the end of the queue, listening scenes and Tonearm Connect",
            icon: <Disc3 size={18} />,
            keywords:
              "gapless a-b ab loop repeat passage marker glitch now playing smart fade scene schedule shortcut widget queue connect player remote lights lighting Govee LAN ambient reactive",
            content: (
              <div className="app-stacks">
                <div className="app-stack">
                  <CrossfadeSection phone={android}>
                    <QueueEndSetting signedIn={!!info} />
                  </CrossfadeSection>
                  <NowPlayingControls value={extras} desktop={desktop} onChange={chooseExtras} />
                </div>
                <div className="app-stack">
                  <SceneSettings narrow={narrow} />
                  <ConnectPreferences signedIn={!!info} />
                  <Glass as="section" className="app-playback-settings">
                    <LightingSettings
                      scope="app"
                      api={lighting}
                      targets={[
                        { value: "local", label: "This device · any output" },
                        ...lightOutputs.map((d) => ({ value: `output:${d.id}`, label: d.name })),
                        { value: "direct", label: "Any direct cast" },
                        ...(route.target?.kind === "direct"
                          ? [
                              {
                                value: `direct:${route.target.device.id}`,
                                label: `Direct · ${route.target.device.name}`,
                              },
                            ]
                          : []),
                      ]}
                    />
                  </Glass>
                </div>
              </div>
            ),
          },
          {
            id: "updates",
            label: "Library updates",
            summary: "The folders New music follows, and notifications",
            icon: <Inbox size={18} />,
            keywords: "new music inbox notify notification alert scan added folders",
            content: (
              <div className="app-stacks">
                {info && <LibraryUpdatesSection scope="server" title="Server library" />}
                <LibraryUpdatesSection scope="device" title="Music on this device" />
              </div>
            ),
          },
          ...(info
            ? [
                {
                  id: "downloads",
                  label: "Downloads",
                  summary: "Streaming quality, offline music and storage",
                  icon: <Download size={18} />,
                  keywords: "offline quality storage transcode",
                  content: <DownloadSettingsSection android={android} onManage={openDownloads} />,
                },
              ]
            : []),
          ...(info
            ? [
                {
                  id: "cards",
                  label: "Music cards",
                  summary: "Readers that play your cards in a room",
                  icon: <QrCode size={18} />,
                  keywords: "qr code nfc sticker scanner reader pair print raspberry",
                  content: (
                    <div className="app-stacks">
                      <CardReadersSection
                        url={info.url}
                        narrow={narrow}
                        onCards={() => (narrow ? push({ kind: "cards" }) : root({ kind: "cards" }))}
                      />
                    </div>
                  ),
                },
              ]
            : []),
          {
            id: "appearance",
            label: "Appearance",
            summary: "Theme, glass, grain and the cover glow",
            icon: <Palette size={18} />,
            keywords: "look dark light colour color transparency blur",
            content: (
              <MaterialSettings artUrl={track.artUrl} miniPlayer={desktop} playerBar={desktop} />
            ),
          },
          ...(desktop
            ? [
                {
                  id: "desktop",
                  label: "Desktop",
                  summary: "The window, the mini player and keyboard shortcuts",
                  icon: <AppWindow size={18} />,
                  keywords: "tray background close keys hotkeys",
                  content: (
                    <div className="app-stacks">
                      <DesktopSettingsSection os={os} onOpenMini={() => void windows.showMini()} />
                      <ShortcutSettings bindings={bindings} change={setBindings} />
                    </div>
                  ),
                },
              ]
            : []),
          ...(info || desktop
            ? [
                {
                  id: "integrations",
                  label: "Integrations",
                  summary: desktop
                    ? "ListenBrainz and Discord"
                    : "ListenBrainz: recommendations and sharing what you play",
                  icon: <Blocks size={18} />,
                  keywords: "listenbrainz discord scrobble share presence podcast link token",
                  content: (
                    <IntegrationSettings account={online ? account : null} desktop={desktop} />
                  ),
                },
              ]
            : []),
          {
            id: "privacy",
            label: "Privacy",
            summary: "What this device records about your listening",
            icon: <ShieldCheck size={18} />,
            keywords: "history plays stats",
            content: <HistorySection />,
          },
          {
            id: "diagnostics",
            label: "Diagnostics",
            summary: "What this device supports and a check that the app works",
            icon: <Activity size={18} />,
            keywords: "test buffers support timeline glitch report dropout",
            // It measures the app, so it runs only while it shows.
            content:
              !narrow && screen.category === "diagnostics" ? (
                <Diagnostics
                  key={account}
                  heading={false}
                  playback={route.target ? undefined : local}
                  outputName={outputName}
                />
              ) : (
                <Glass as="section" className="app-settings-more" aria-label="Diagnostics">
                  <h2 className="ta-title">Diagnostics</h2>
                  <p className="ta-secondary">
                    What this device supports, audio buffers, and a check that the app works.
                  </p>
                  <Button
                    icon={<Activity size={16} />}
                    onClick={() => push({ kind: "diagnostics" })}
                  >
                    Open diagnostics
                  </Button>
                </Glass>
              ),
          },
          {
            id: "about",
            label: "About",
            summary: "Versions, news about updates and the setup guide",
            icon: <Info size={18} />,
            keywords: "new release upgrade tutorial welcome help",
            content: <AboutSection onSetup={() => onSetup(true)} />,
          },
        ]}
      />
    ) : screen.kind === "diagnostics" ? (
      <>
        <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={back} className="app-back">
          Back
        </Button>
        <Diagnostics
          key={account}
          playback={route.target ? undefined : local}
          outputName={outputName}
        />
      </>
    ) : null;

  // The library stays mounted while hidden, so its scroll position, folder
  // and search survive opening an album or Now playing.
  const panes = (
    <>
      <div
        className="app-scroll app-scroll--library ta-enter"
        hidden={narrow ? !onLibrary : screen.kind !== "library"}
        inert={screen.kind !== "library"}
        aria-hidden={screen.kind !== "library"}
      >
        <ErrorBoundary title="The library stopped working" resetKey={source}>
          {libraryEl}
        </ErrorBoundary>
      </div>
      {narrow
        ? stack.map((entry, i) =>
            entry.kind === "library" ? null : (
              <div
                className="app-scroll--detail"
                key={`${i}-${pageOf(entry.kind)}`}
                ref={i === stack.length - 1 ? detailPane : undefined}
                inert={i !== stack.length - 1}
                aria-hidden={i !== stack.length - 1}
              >
                <div className="app-scroll">{guarded(entry, renderScreen(entry))}</div>
              </div>
            ),
          )
        : screen.kind !== "library" && (
            <div className="app-scroll ta-enter" key={stack.length}>
              {guarded(screen, renderScreen(screen))}
            </div>
          )}
    </>
  );

  const startStation = (source: StationSource) =>
    void defaultDiscovery().then((discovery) => actions.startRadio({ ...source, discovery }));
  const menuHandlers: MenuHandlers = {
    playTracks: actions.playTracks,
    radio: {
      ready: p.ready,
      blocked: inGroup,
      start: startStation,
      save: (source, name) =>
        void defaultDiscovery().then((discovery) =>
          setStationSaving({ kind: "save", source, name: `${name} radio`, discovery }),
        ),
      canSave: (library) => library === "device" || (!!info && status !== "offline"),
    },
    mix: {
      build: (source, name) =>
        openBuilder(
          { recipe: { sources: [source.seed] }, names: { [seedKey(source.seed)]: name } },
          source.library,
        ),
      canBuild: (library) => library === "device" || online,
    },
    ...(followingLive &&
      tunedTo && {
        following: {
          name: tunedTo.name,
          request: tunedTo.requests
            ? (t: Track) =>
                void broadcasts.request(tunedTo.id, t.id).then(
                  ({ startMs }) => say(`${t.title} plays ${whenText(startMs)}`),
                  (e: unknown) => say(`Couldn’t request ${t.title}: ${errorText(e)}`, true),
                )
            : undefined,
        },
      }),
    // Only the playing track's Signal Path says which levels are applied.
    replayGainApplied: (t) =>
      t.id === p.current?.id && normalizationSource(p.signalPath) === "replayGain",
    enqueue: actions.enqueue,
    ...(playlistActions && {
      addToPlaylist: playlistActions.addTracks,
      playlistTracks: playlistActions.tracks,
      editPlaylist: playlistActions.edit,
      deletePlaylist: playlistActions.remove,
      sharePlaylist: playlistActions.share,
      leavePlaylist: playlistActions.leave,
      movePlaylist: playlistActions.move,
      playlistHistory: playlistActions.history,
      exportPlaylist: playlistActions.export,
    }),
    ...(personal && {
      personal: {
        ready: (scope: PlaylistScope) => personal.api(scope) !== null,
        tag: personal.tag,
        marks: setMarksOf,
      },
    }),
    ...(openRoom &&
      info &&
      status !== "offline" && {
        room: {
          name: openRoom.name,
          request: (t: Track) =>
            void rooms.act(openRoom.id, { type: "request", trackId: t.id }).then(
              () =>
                notices?.show({ id: "room", message: `Requested ${t.title} in ${openRoom.name}` }),
              (e: unknown) =>
                notices?.show({
                  id: "room",
                  tone: "problem",
                  message: `Couldn’t request ${t.title}: ${errorText(e)}`,
                }),
            ),
        },
      }),
    openAlbum: goAlbum,
    openArtist: goArtist,
    openPerson,
    openProvider: openPlace,
    openAmbient: (t: Track) => push({ kind: "ambient", preset: editableOf(t) }),
    favourite: (kind, id) => favouriteOf(favouriteStore, kind, id),
    showFolder: (at) => {
      root({ kind: "library" });
      changeView("folders");
      if (trackSource(at.rootId) === source) changeFolder({ ...folders, at });
      else if (onDevice(at.rootId)) {
        setChoice("device");
        setDeviceFolders({ ...deviceFolders, at });
      } else {
        setChoice("server");
        setServerFolders({ ...serverFolders, at });
      }
    },
  };

  const stationApi =
    stationSaving?.kind === "save" &&
    stationsOf(stationSaving.source.library, !!info && status !== "offline");
  const toasts = (
    <>
      <Notices />
      <VersionNotices onDetails={openAbout} />
      {setup && (
        <SetupGuide
          device={!info}
          narrow={narrow}
          onOutput={() => setOutputVersion((v) => v + 1)}
          onShuffle={shuffleLibrary}
          onAmbient={() => root({ kind: "ambient" })}
          onClose={() => onSetup(false)}
        />
      )}
      {smartDialogs}
      {marksOf && (
        <MarksDialog
          key={marksOf.id}
          track={marksOf}
          positionMs={marksOf.id === currentId ? Math.round(p.seekTargetMs ?? p.positionMs) : null}
          canJump={!followingLive || marksOf.id !== currentId}
          sheet={narrow}
          onJump={(track, ms) => playFrom([track], 0, ms)}
          onClose={() => setMarksOf(null)}
        />
      )}
      {newStation && online && (
        <ScheduleEditor
          station={null}
          listening={serverListening}
          playlists={serverPlaylists}
          narrow={narrow}
          onClose={() => setNewStation(false)}
          onSaved={(saved) => {
            setNewStation(false);
            setDiscoverVersion((v) => v + 1);
            openStation(saved);
          }}
        />
      )}
      {stationSaving && stationApi && (
        <StationDialog
          api={stationApi}
          editing={stationSaving}
          onClose={() => setStationSaving(null)}
          onSaved={(saved) => {
            setStationSaving(null);
            setDiscoverVersion((v) => v + 1);
            notices?.show({ id: "station", message: `Saved ${saved.name} to Discover` });
          }}
        />
      )}
    </>
  );

  const queuePanel =
    followingLive && tunedTo ? (
      <LiveQueue
        key={tunedTo.id}
        id={tunedTo.id}
        name={tunedTo.name}
        onLeave={() => followed?.onLeave?.()}
        onOpen={() => openStation(tunedTo)}
      />
    ) : (
      <QueueList
        queue={p.queue}
        index={p.index}
        actions={actions}
        onSave={saveQueue}
        radio={p.radio}
        ready={p.ready}
        finite={inGroup}
        local={!route.target}
        narrow={narrow}
      />
    );

  const trackMenu = p.current && <TrackMenuButton track={p.current} />;
  const personalDetails = p.current && <TrackPersonal track={p.current} />;

  if (narrow) {
    const previous = p.queue[p.index - 1];
    const next = p.queue[p.index + 1];
    return withCards(
      <SourceProvider value={source}>
        <OpenReader.Provider value={openReader}>
          {roomView}
          {readerView}
          <DownloadsProvider onManage={openDownloads}>
            <ItemMenuHost narrow handlers={menuHandlers} trackSource={trackSource}>
              <AmbientBackdrop src={track.artUrl} />
              <div className="app-mobile-player">
                <MobileNowPlaying
                  viewActions={views}
                  loop={loop}
                  chapters={chapterStarts}
                  trackMenu={trackMenu}
                  detailsExtra={personalDetails}
                  follow={followed}
                  volume={volume?.kind === "receiver" && <VolumeSheetButton model={volume} />}
                  sleepTimer={sleepButton}
                  visualizer={room ? undefined : visualizer}
                  open={nowOpen}
                  shuffle={p.shuffle}
                  onShuffle={p.toggleShuffle}
                  repeat={p.repeat}
                  onRepeat={p.cycleRepeat}
                  queueIndex={p.index}
                  previousTrack={previous ? nowPlaying(previous) : null}
                  nextTrack={next ? nowPlaying(next) : null}
                  seeking={p.seekTargetMs !== null}
                  buffered={p.bufferedMs === null ? undefined : p.bufferedMs / 1000}
                  track={track}
                  favourite={p.current && !p.current.ambient ? currentHeart : undefined}
                  palette={palette}
                  playing={p.playing}
                  position={positionSec}
                  signalPath={p.signalPath}
                  lyrics={currentLyrics}
                  soundSettings={ambientNow || undefined}
                  details={{ ...trackDetails(p.current), ...analysisDetails(analysis) }}
                  onPerson={creditPerson}
                  queue={queuePanel}
                  onSeek={p.seek}
                  onPlayPause={p.playPause}
                  onStop={p.stop}
                  onPrevious={p.previous}
                  onSwipePrevious={() => p.jump(Math.max(0, p.index - 1))}
                  onNext={p.next}
                  onClose={() => toggleNow(false)}
                  artTransitionName="now-art"
                />
              </div>
              <div
                className="app-mobile"
                inert={nowOpen}
                aria-hidden={nowOpen}
                data-direction={direction}
                data-arriving={arriving || undefined}
              >
                <main
                  className="app-mobile__content app-mobile__content--panes"
                  {...(screen.kind !== "library" ? detailSwipe : {})}
                >
                  <BrowseCache.Provider value={browseCache}>{panes}</BrowseCache.Provider>
                </main>
                <div className="app-mobile__dock" ref={dock}>
                  {toasts}
                  <MiniPlayer
                    track={track}
                    playing={p.playing}
                    position={positionSec}
                    onPlayPause={p.playPause}
                    onStop={p.stop}
                    onExpand={() => toggleNow(true)}
                    signalPath={p.signalPath}
                    follow={followed}
                    artTransitionName="now-art"
                    volume={
                      volume?.kind === "receiver" && <VolumeSheetButton model={volume} compact />
                    }
                  />
                  <TabBar label="Main">
                    <TabItem
                      icon={<Library size={20} />}
                      label="Library"
                      active={onLibrary}
                      onSelect={() => root({ kind: "library" })}
                    />
                    <TabItem
                      icon={<UserRound size={20} />}
                      label="You"
                      active={stack[0]?.kind === "you" || stack[0]?.kind === "playlists"}
                      onSelect={() => root({ kind: "you" })}
                    />
                    <TabItem
                      icon={<Speaker size={20} />}
                      label="Output"
                      active={playbackScreen}
                      onSelect={() => root({ kind: "outputs" })}
                    />
                    <TabItem
                      icon={<SettingsIcon size={20} />}
                      label="Settings"
                      active={stack[0]?.kind === "settings"}
                      onSelect={() => root({ kind: "settings" })}
                    />
                  </TabBar>
                </div>
              </div>
            </ItemMenuHost>
          </DownloadsProvider>
        </OpenReader.Provider>
      </SourceProvider>,
    );
  }

  return withCards(
    <SourceProvider value={source}>
      <OpenReader.Provider value={openReader}>
        {roomView}
        {readerView}
        <DownloadsProvider onManage={openDownloads}>
          <ItemMenuHost narrow={false} handlers={menuHandlers} trackSource={trackSource}>
            <AmbientBackdrop src={track.artUrl} />
            <AppShell
              flush={!nowOpen}
              sidebar={
                <Sidebar
                  label="Main"
                  header={<span className="app-wordmark">Tonearm</span>}
                  footer={
                    <>
                      <NavItem
                        icon={<SettingsIcon size={18} />}
                        label="Settings"
                        active={!nowOpen && screen.kind === "settings"}
                        onSelect={() => root({ kind: "settings" })}
                      />
                      <AccountFooter
                        info={info}
                        onDisconnect={onDisconnect}
                        onConnect={onConnect}
                      />
                    </>
                  }
                >
                  <NavItem
                    icon={<Library size={18} />}
                    label="Library"
                    active={!nowOpen && onLibrary}
                    onSelect={() => root({ kind: "library" })}
                  />
                  <NavItem
                    icon={<Disc3 size={18} />}
                    label="Now playing"
                    active={nowOpen}
                    onSelect={() => toggleNow(!nowOpen)}
                  />
                  <NavItem
                    icon={<Speaker size={18} />}
                    label="Output"
                    active={!nowOpen && playbackScreen}
                    onSelect={() => root({ kind: "devices" })}
                  />
                  <NavSection title="You">
                    <NavItem
                      icon={<Sparkles size={18} />}
                      label="Discover"
                      meta={unread}
                      active={
                        !nowOpen &&
                        [
                          "mixes",
                          "mix",
                          "builder",
                          "station",
                          "explore",
                          "inbox",
                          "tags",
                          "tag",
                        ].includes(screen.kind)
                      }
                      onSelect={() => root({ kind: "mixes" })}
                    />
                    <NavItem
                      icon={<Heart size={18} />}
                      label="Favourites"
                      active={!nowOpen && screen.kind === "favourites"}
                      onSelect={() => root({ kind: "favourites" })}
                    />
                    <NavItem
                      icon={<HistoryIcon size={18} />}
                      label="History"
                      active={!nowOpen && ["history", "stats", "recap"].includes(screen.kind)}
                      onSelect={() => root({ kind: "history" })}
                    />
                    <NavItem
                      icon={<Waves size={18} />}
                      label="Ambient sound"
                      active={!nowOpen && screen.kind === "ambient"}
                      onSelect={() => root({ kind: "ambient" })}
                    />
                    {info && (
                      <NavItem
                        icon={<QrCode size={18} />}
                        label="Music cards"
                        active={!nowOpen && ["cards", "card-print"].includes(screen.kind)}
                        onSelect={() => root({ kind: "cards" })}
                      />
                    )}
                    <NavItem
                      icon={<ListMusic size={18} />}
                      label="Playlists"
                      active={!nowOpen && screen.kind === "playlists"}
                      onSelect={() => root({ kind: "playlists" })}
                    />
                  </NavSection>
                  {recentPlaylists.map((pl) => (
                    <NavItem
                      key={pl.id}
                      icon={<PlaylistArt playlist={pl} size={64} className="app-nav-art" />}
                      label={pl.name}
                      active={
                        !nowOpen && screen.kind === "playlist" && screen.playlist.id === pl.id
                      }
                      onSelect={() =>
                        navigate(() => {
                          setDirection("forward");
                          setStack([
                            { kind: "playlists" },
                            { kind: "playlist", scope: playlistScope, playlist: pl },
                          ]);
                          setNowOpen(false);
                        })
                      }
                    />
                  ))}
                </Sidebar>
              }
              player={
                <PlayerBar
                  glow={materials.glow !== "off" && materials.barGlow}
                  visualizer={room ? undefined : visualizer}
                  waveform={waveform}
                  loop={loop?.markers}
                  chapters={chapterStarts}
                  buffered={p.bufferedMs === null ? undefined : p.bufferedMs / 1000}
                  track={track}
                  favourite={p.current && !p.current.ambient ? currentHeart : undefined}
                  playing={p.playing}
                  shuffle={p.shuffle}
                  onShuffle={p.toggleShuffle}
                  repeat={p.repeat}
                  onRepeat={p.cycleRepeat}
                  onPlayPause={p.playPause}
                  onStop={p.stop}
                  onPrevious={p.previous}
                  onNext={p.next}
                  position={positionSec}
                  onSeek={p.seek}
                  follow={followed}
                  signalPath={p.signalPath}
                  onOpenSignalPath={() => setSignalOpen(true)}
                  outputName={route.target?.device.name ?? outputName}
                  casting={!!route.target}
                  volume={volume?.level}
                  onVolume={volume?.onLevel}
                  muted={volume?.muted}
                  onMuted={volume?.onMuted}
                  volumeLabel={volume?.label}
                  volumeDisabled={volume?.disabled}
                  onOpenOutput={openOutput}
                  onOpenNowPlaying={() => toggleNow(!nowOpen)}
                  onOpenMini={desktop ? () => void windows.showMini() : undefined}
                  artTransitionName={nowOpen ? undefined : "now-art"}
                />
              }
            >
              {nowOpen && (
                <NowPlayingView
                  follow={followed}
                  viewActions={views}
                  loop={loop}
                  trackMenu={trackMenu}
                  detailsExtra={personalDetails}
                  sleepTimer={sleepGlass}
                  visualizer={room ? undefined : visualizer}
                  track={track}
                  favourite={p.current && !p.current.ambient ? currentHeart : undefined}
                  palette={palette}
                  playing={p.playing}
                  position={positionSec}
                  signalPath={p.signalPath}
                  lyrics={currentLyrics}
                  soundSettings={ambientNow || undefined}
                  details={{ ...trackDetails(p.current), ...analysisDetails(analysis) }}
                  onPerson={creditPerson}
                  queue={queuePanel}
                  onSeek={p.seek}
                  onClose={() => toggleNow(false)}
                  tab={tab}
                  onTabChange={setTab}
                  artTransitionName="now-art"
                />
              )}
              <Glass
                level="thin"
                flat
                as="section"
                className="app-pane app-pane--panes"
                data-covered={nowOpen || undefined}
                aria-hidden={nowOpen}
                // Not `inert`: in WebKitGTK that restyles every card, half a second for a long list.
                onFocus={nowOpen ? (e) => skipFocus(e.currentTarget, e.nativeEvent) : undefined}
              >
                <BrowseCache.Provider value={browseCache}>{panes}</BrowseCache.Provider>
                {toasts}
              </Glass>
            </AppShell>
            <Dialog
              open={signalOpen}
              onClose={() => setSignalOpen(false)}
              title="Signal path"
              variant="sheet"
            >
              {signalOpen && <SignalPathPanel path={p.signalPath} hideLabel />}
            </Dialog>
            <Dialog
              open={outputOpen}
              onClose={() => setOutputOpen(false)}
              title="Output device"
              variant="sheet"
            >
              {outputOpen && <ScenesPanel narrow={narrow} onEdit={editScenes} />}
              {outputOpen && (
                <OutputList
                  dsd={dsd}
                  format={soundFormat}
                  compact={narrow}
                  castRoute={route}
                  onConnect={
                    info
                      ? () => {
                          setOutputOpen(false);
                          root({ kind: "connect" });
                        }
                      : undefined
                  }
                  android={android}
                  onChosen={() => {
                    setOutputVersion((v) => v + 1);
                    setOutputOpen(false);
                  }}
                  onReceivers={() => {
                    setOutputOpen(false);
                    root({ kind: "receivers" });
                  }}
                />
              )}
            </Dialog>
          </ItemMenuHost>
        </DownloadsProvider>
      </OpenReader.Provider>
    </SourceProvider>,
  );
}

const DEVICE_ONLY = "tonearm.deviceOnly";

/** Where a page's tab sits in the phone's tab bar, so changing tabs moves the way they're laid out. */
const TABS: Partial<Record<Screen["kind"], number>> = { library: 0, outputs: 2, settings: 3 };
const tabOf = (screen: Screen | undefined) => (screen && TABS[screen.kind]) ?? 1;

export function TonearmApp() {
  const [info, setInfo] = useState<ServerInfo | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [android, setAndroid] = useState(false);
  const [os, setOs] = useState("");
  const [deviceOnly, setDeviceOnly] = useState(() => remembered(DEVICE_ONLY, false));
  const [setup, setSetup] = useState(readSetup);
  const changeSetup = (next: typeof setup) => {
    setSetup(next);
    saveSetup(next);
  };
  // Within the welcome: the sign-in was chosen.
  const [signingIn, setSigningIn] = useState(false);
  const chooseDeviceOnly = (on: boolean) => {
    setDeviceOnly(on);
    remember(DEVICE_ONLY, on);
  };

  useEffect(() => {
    Promise.all([appInfo(), server.status()]).then(
      ([app, connection]) => {
        setAndroid(app?.os === "android");
        setOs(app?.os ?? "");
        document.documentElement.dataset.nativeOs = app?.os ?? "";
        if (app && app.os !== "android") startDesktopPrefs();
        setInfo(connection);
      },
      (e: unknown) => setError(errorText(e)),
    );
  }, []);

  useEffect(() => (android ? cardLink.start() : undefined), [android]);
  const { pending: scanned } = useCardLink();

  if (error) {
    return (
      <p className="app-error" role="alert">
        {error}
      </p>
    );
  }
  if (info === undefined) return null;
  const welcome = setup === "welcome";
  // A scanned music card needs the sign-in right away.
  if (info === null && !deviceOnly && welcome && !signingIn && !scanned)
    return (
      <Welcome
        onServer={() => setSigningIn(true)}
        onDevice={() => {
          changeSetup("guide");
          chooseDeviceOnly(true);
        }}
        onSkip={() => {
          changeSetup("done");
          chooseDeviceOnly(true);
        }}
      />
    );
  if (info === null && !deviceOnly)
    return (
      <Connect
        onConnected={(connected) => {
          if (welcome) changeSetup("guide");
          chooseDeviceOnly(false);
          setInfo(connected);
        }}
        onBack={welcome && signingIn ? () => setSigningIn(false) : undefined}
        onWithoutServer={() => {
          if (welcome) changeSetup("guide");
          chooseDeviceOnly(true);
        }}
        note={scanned ? "Sign in to open the music card you scanned." : undefined}
      />
    );
  return (
    <Stores
      key={info ? JSON.stringify([info.url, info.username]) : "device"}
      info={info}
      android={android}
      os={os}
      disconnect={() => {
        void server.disconnect().finally(() => setInfo(null));
      }}
      connect={() => chooseDeviceOnly(false)}
      setup={setup === "guide"}
      onSetup={(open) => changeSetup(open ? "guide" : "done")}
    />
  );
}

/** Downloads, server reachability and device folders for one signed-in account. */
function Stores({
  info,
  android,
  os,
  disconnect,
  connect,
  setup,
  onSetup,
}: {
  info: ServerInfo | null;
  android: boolean;
  /** Operating system from the app ("linux", "windows", "android"); empty outside Tauri. */
  os: string;
  disconnect: () => void;
  connect: () => void;
  setup: boolean;
  onSetup: (open: boolean) => void;
}) {
  const [store] = useState(
    () => new DownloadStore(info ? JSON.stringify([info.url, info.username]) : ""),
  );
  const [monitor] = useState(() =>
    info ? new ConnectionMonitor(undefined, undefined, info.offlineMode) : null,
  );
  const [device] = useState(() => new DeviceStore());
  const [notices] = useState(() => new NoticeStore());
  const [viaServer] = useState<Send>(
    () =>
      <T,>(method: SendMethod, path: string, body?: unknown) =>
        server
          .send<T>(method, path, body)
          .then((result) => {
            if (method !== "GET" && path.startsWith("favourites/"))
              void store.sync(false).catch((e: unknown) => monitor?.report(e));
            return result;
          })
          .catch((e: unknown) => {
            monitor?.report(e);
            throw e;
          }),
  );
  const account = info ? JSON.stringify([info.url, info.username]) : "device";
  const storage = typeof localStorage === "undefined" ? null : localStorage;
  const [playlists] = useState(
    () =>
      new PlaylistStore(
        { server: info ? makePlaylistApi(viaServer) : null, device: makePlaylistApi(deviceSend) },
        storage,
        `tonearm.playlists.${account}`,
      ),
  );
  const [favourites] = useState(
    () =>
      new FavouriteStore(
        {
          server: info ? makeListeningApi(viaServer) : null,
          device: makeListeningApi(deviceSend),
        },
        storage,
        `tonearm.favourites.${account}`,
        (message) => notices.show({ id: "favourite", message, tone: "problem" }),
      ),
  );
  useEffect(() => {
    void favourites.refresh("device").catch(() => undefined);
    if (!monitor) return;
    // The monitor also reports checks that start and end; only coming online needs a new copy.
    let before: string | null = null;
    const update = () => {
      const { status } = monitor.getSnapshot();
      if (status === before) return;
      before = status;
      favourites.setOffline(status === "offline" || status === "signedOut");
      if (status === "online") void favourites.refresh("server").catch(() => undefined);
    };
    update();
    return monitor.subscribe(update);
  }, [favourites, monitor]);
  useEffect(() => {
    if (!inTauri()) return;
    const stop = reportFavourites(favourites, (report) => {
      void media.favourites(report).catch(() => undefined);
    });
    const unlisten = media.onFavourites((scope) => {
      void favourites.refresh(scope).catch(() => undefined);
    });
    return () => {
      stop();
      void unlisten.then((u) => u());
    };
  }, [favourites]);
  const sheet = useMediaQuery(android && !window.__tonearmTV ? androidPhoneQuery : narrowQuery);
  useEffect(() => (info ? store.start() : undefined), [store, info]);
  useEffect(() => (monitor ? store.watch(monitor) : undefined), [monitor, store]);
  useEffect(() => monitor?.start(), [monitor]);
  useEffect(() => device.start(), [device]);
  return (
    <NoticeProvider value={notices}>
      <SceneNotices />
      <SoundProvider>
        <DownloadsStoreProvider value={store}>
          <ConnectionProvider value={monitor}>
            <DeviceStoreProvider value={device}>
              <PlaylistProvider value={playlists}>
                <FavouriteProvider value={favourites}>
                  <PersonalHost signedIn={!!info} sheet={sheet}>
                    <PlaylistActionsHost sheet={sheet}>
                      <Connected
                        info={info}
                        android={android}
                        os={os}
                        onDisconnect={disconnect}
                        onConnect={connect}
                        setup={setup}
                        onSetup={onSetup}
                      />
                    </PlaylistActionsHost>
                  </PersonalHost>
                </FavouriteProvider>
              </PlaylistProvider>
            </DeviceStoreProvider>
          </ConnectionProvider>
        </DownloadsStoreProvider>
      </SoundProvider>
    </NoticeProvider>
  );
}

/** Notices in a corner of the content: above the player on desktop, above the dock on phones. */
function Notices() {
  const items = useNotices();
  const store = useNoticeStore();
  return (
    <div className="app-toasts">
      <ToastRegion toasts={items} onDismiss={(id) => store?.dismiss(id)} />
    </div>
  );
}
