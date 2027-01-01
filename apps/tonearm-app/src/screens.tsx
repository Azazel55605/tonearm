/** Screens of the app when connected to a server. */
import { SoundSection } from "./SoundSettings";
import { tvTextField } from "./tvRemote";
import { AndroidOutputSettings } from "./AndroidAudio";
import type { CastRoute } from "./useCastPlayer";
import { ItemHero } from "./ItemHero";
import { OtherEditions } from "./OtherEditions";
import { AlbumCredits, type PersonRef } from "./AlbumCredits";
import { DiscogsEdition } from "./DiscogsEdition";
import { ReaderButton } from "./AlbumReader";
import { AlbumExtras } from "./KeepMaterials";
import { readerAlbum } from "./reader";
import { NotesSection } from "./Notes";
import { scopeOf, usePersonal } from "./personalTools";
import { ItemTags } from "./Tags";
import { filterChips, hasFilters, noFilters, type TrackFilters } from "./trackQuery";
import { FilterSheet, TrackSearch } from "./TrackSearch";
import { folderQueue, useItemMenu, type MenuApi } from "./ItemMenu";
import {
  downloadKey,
  folderSaved,
  useDownloadMarks,
  useOpenDownloads,
  type DownloadMarks,
} from "./downloads";
import {
  createContext,
  memo,
  useCallback,
  useContext,
  useId,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type FormEvent,
  type ReactNode,
} from "react";
import {
  ArrowLeft,
  ChevronRight,
  Download,
  FolderOpen,
  ListPlus,
  ListStart,
  Folder,
  MoreHorizontal,
  LayoutGrid,
  List,
  Play,
  Search as SearchIcon,
  SlidersHorizontal,
  X,
  ListFilter,
  Server,
  Radio,
  Shuffle,
  HardDrive,
} from "lucide-react";
import {
  type AudioFormat,
  AlbumCard,
  FavouriteButton,
  DownloadedMark,
  MenuButton,
  useMenuTrigger,
  type MenuPoint,
  AlbumGrid,
  ArtMosaic,
  Breadcrumbs,
  Artwork,
  Button,
  Checkbox,
  EmptyState,
  DeviceDrawing,
  deviceKind,
  Dialog,
  Glass,
  IconButton,
  Segmented,
  SelectField,
  TabList,
  Tabs,
  useSwipe,
  type TabDefinition,
  TextField,
  TrackList,
  TrackRow,
  AlbumGridSkeleton,
  AlbumWindow,
  TrackListSkeleton,
} from "@tonearm/design";
import {
  artUrl,
  trackArt,
  errorText,
  formatBadge,
  outputs,
  server,
  type Album,
  type Artist,
  type Folder as FolderEntry,
  type FolderRef,
  type OutputDevice,
  type Page,
  type SearchResults,
  type ServerInfo,
  type Track,
} from "./bridge";
import { favouriteOf, useFavourites, type FavouriteStore } from "./listening";

import {
  BrowseCache,
  folderKey,
  parentFolders,
  useBrowseRevision,
  useLibraryData,
} from "./useLibraryData";
import { useLibrarySource } from "./sources";
import { ViewTitle } from "./Views";

/** An empty library says what fills it, which depends on where its music comes from. */
function LibraryEmpty({ what }: { what: "albums" | "artists" }) {
  const { kind } = useLibrarySource();
  if (kind === "offline")
    return (
      <EmptyState
        icon={<Download size={24} />}
        title="Nothing downloaded yet"
        body="The server can't be reached, so only downloads show here. Keep an album or playlist offline while you're connected."
      />
    );
  return (
    <EmptyState
      icon={<FolderOpen size={24} />}
      title={`No ${what} yet`}
      body={
        kind === "device"
          ? "Add a music folder on this device in Settings, under Library."
          : "Add a music folder on the server's admin page, then scan it."
      }
    />
  );
}

export function Problem({ message }: { message: string }) {
  const marks = useDownloadMarks();
  const open = useOpenDownloads();
  return (
    <>
      <p className="app-error" role="alert">
        {message}
      </p>
      {open && marks.tracks.size > 0 && message.startsWith("Can't reach the server") && (
        <Button onClick={open}>Open downloads</Button>
      )}
    </>
  );
}

export function Head({
  label,
  title,
  children,
}: {
  label?: string | undefined;
  title: string;
  children?: ReactNode;
}) {
  return (
    <header className="app-head">
      {label && <span className="ta-label">{label}</span>}
      <h1 className="ta-headline">{title}</h1>
      {children}
    </header>
  );
}

export function trackRows(
  tracks: Track[],
  currentId: number | null,
  onPlay: (index: number) => void,
  numbered: (t: Track, i: number) => number,
  onQueue?: PlayProps["onQueue"],
  tiles = false,
  menu: MenuApi | null = null,
  marks: DownloadMarks | null = null,
  favourites: FavouriteStore | null = null,
  /** Said after the artist, such as someone's part in the recording. */
  note?: (t: Track) => string,
  /** A line under a row, such as the lyric a search matched. */
  below?: (t: Track, index: number) => ReactNode,
) {
  return tracks.map((t, i) => (
    <TrackRow
      key={`${t.id}`}
      artwork={
        tiles && (
          <Artwork
            className="app-track-cover"
            src={trackArt(t, 192)}
            seed={`${t.albumArtist.name} — ${t.album.name}`}
            alt=""
          />
        )
      }
      index={numbered(t, i)}
      title={t.title}
      artist={[t.artist.name, note?.(t)].filter(Boolean).join(" · ")}
      // Podcast feeds don't always give a length.
      durationSec={t.provider && !t.durationMs ? null : t.durationMs / 1000}
      format={formatBadge(t.format)}
      current={t.id === currentId}
      onPlay={() => onPlay(i)}
      favourite={favouriteOf(favourites, "track", t.id)}
      downloaded={marks?.tracks.has(t.id) ?? false}
      below={below?.(t, i)}
      onMenu={
        menu
          ? (at) => menu.open({ kind: "track", track: t, list: tracks, index: i }, at)
          : undefined
      }
      trailing={
        (onQueue || menu) && (
          <span className="app-row-actions">
            {onQueue && !menu?.narrow && (
              <span className="ta-row-quick">
                <IconButton
                  size="sm"
                  label={`Play ${t.title} next`}
                  icon={<ListStart size={16} />}
                  onClick={() => onQueue([t], "next")}
                />
                <IconButton
                  size="sm"
                  label={`Add ${t.title} to the queue`}
                  icon={<ListPlus size={16} />}
                  onClick={() => onQueue([t], "end")}
                />
              </span>
            )}
            {menu && (
              <MenuButton
                label={`More for ${t.title}`}
                reveal={!menu.narrow}
                onMenu={(at) => menu.open({ kind: "track", track: t, list: tracks, index: i }, at)}
              />
            )}
          </span>
        )
      }
    />
  ));
}

// Connect --------------------------------------------------------------------

export function Connect({
  onConnected,
  onWithoutServer,
  onBack,
  note,
}: {
  /** Returns to the first question of the setup. */
  onBack?: (() => void) | undefined;
  /** What is waiting for the sign-in, e.g. a scanned card. */
  note?: string | undefined;
  onConnected: (s: ServerInfo) => void;
  /** Opens the library of music on this device instead. */
  onWithoutServer?: () => void;
}) {
  const [url, setUrl] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [skipCheck, setSkipCheck] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      onConnected(await server.connect(url, username, password, !skipCheck));
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <main className="app-connect">
      <Glass
        level="thick"
        as="section"
        className="app-connect__card"
        aria-labelledby="connect-title"
      >
        {onBack && (
          <Button
            variant="ghost"
            icon={<ArrowLeft size={16} />}
            onClick={onBack}
            className="app-back"
          >
            Back
          </Button>
        )}
        <span className="app-wordmark">Tonearm</span>
        <h1 id="connect-title" className="ta-title">
          Connect to your server
        </h1>
        <p className="ta-secondary">
          The address is shown in the server&apos;s admin page, for example nas.local:8350.
        </p>
        {note && <p role="status">{note}</p>}
        <p className="app-tv-help">
          Use ↑ and ↓ to move. Press OK to type or select.
          {window.__tonearmTVInput && " Choose Done to save."}
        </p>
        <form className="app-form" onSubmit={(e) => void submit(e)}>
          <TextField
            label="Server address"
            placeholder="nas.local:8350"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            autoComplete="url"
            {...tvTextField("address", url, setUrl)}
            required
          />
          <TextField
            label="Username"
            value={username}
            onChange={(e) => setUsername(e.target.value)}
            autoComplete="username"
            {...tvTextField("username", username, setUsername)}
            required
          />
          <TextField
            label="Password"
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            autoComplete="current-password"
            {...tvTextField("password", password, setPassword)}
            required
          />
          <Checkbox
            checked={skipCheck}
            onChange={(e) => setSkipCheck(e.target.checked)}
            label="Accept a self-signed certificate"
            hint="For HTTPS servers with a certificate you made yourself. The connection stays encrypted, but the app can't confirm it reaches your server."
          />
          {error && <Problem message={error} />}
          <Button
            type="submit"
            variant="primary"
            icon={<Server size={16} />}
            aria-busy={busy}
            disabled={busy || !url.trim() || !username.trim() || !password}
          >
            {busy ? "Connecting…" : "Connect"}
          </Button>
        </form>
        {onWithoutServer && (
          <div className="app-connect__alt">
            <p className="ta-secondary">
              No server? Play music stored on this device. You can connect one later in Settings.
            </p>
            <Button icon={<HardDrive size={16} />} onClick={onWithoutServer}>
              Use without a server
            </Button>
          </div>
        )}
      </Glass>
    </main>
  );
}

// Library ----------------------------------------------------------------------

export type LibraryView = "albums" | "artists" | "folders";
export type LibraryTool = "search" | "filters" | null;
interface MobileLibraryTools {
  open: LibraryTool;
  select: (tool: LibraryTool) => void;
}
export type FolderLayout = "tiles" | "list";
export type TrackOrder = "number" | "title" | "file";

/** Where the folder view is and how it looks; kept by the app across screens. */
export interface FolderPlace {
  at: FolderRef | null;
  layout: FolderLayout;
  order: TrackOrder;
}

interface PlayProps {
  currentId: number | null;
  onPlay: (tracks: Track[], start: number) => void;
  /** Queue tracks after the current one (`next`) or at the end (`end`). */
  onQueue?: ((tracks: Track[], where: "next" | "end") => void) | undefined;
}

export const LibraryScreen = memo(function LibraryScreen({
  view,
  onView,
  folders,
  onFolders,
  onOpenAlbum,
  onOpenArtist,
  query,
  onQuery,
  mobileTools,
  onShuffleLibrary,
  shuffleLabel = "Shuffle library",
  downloadsButton,
  sourceLabel = "Server",
  sourcePicker,
  connection,
  notice,
  empty,
  onSearchStreaming,
  filters,
  onFilters,
  onPlayFrom,
  ...play
}: PlayProps & {
  view: LibraryView;
  onView: (v: LibraryView) => void;
  folders: FolderPlace;
  onFolders: (f: FolderPlace) => void;
  onOpenAlbum: (a: Album) => void;
  onOpenArtist: (a: Artist) => void;
  query: string;
  onQuery: (q: string) => void;
  mobileTools?: MobileLibraryTools | undefined;
  /** Plays the whole library in random order. */
  onShuffleLibrary?: (() => void) | undefined;
  shuffleLabel?: string;
  /** The Downloads button for the header. */
  downloadsButton?: ReactNode;
  /** Names the library above its title on desktop. */
  sourceLabel?: string;
  /** Server · This device. */
  sourcePicker?: ReactNode;
  /** The Offline pill on phones. */
  connection?: ReactNode;
  /** A line under the header: scan progress, Back online. */
  notice?: ReactNode;
  /** Replaces the tabs when the library has nothing to show yet. */
  empty?: ReactNode;
  /** Filters of the track search; leave out where it can't run. */
  filters?: TrackFilters | undefined;
  onFilters?: ((f: TrackFilters) => void) | undefined;
  /** Starts a found track at a line of its lyrics. */
  onPlayFrom?: ((tracks: Track[], start: number, positionMs: number) => void) | undefined;
  /** Repeats the search in the Streaming library; files are never sent to a service. */
  onSearchStreaming?: (() => void) | undefined;
}) {
  const [sort, setSort] = useState<AlbumSort>(() => {
    try {
      return (localStorage.getItem("tonearm.library.albumSort") as AlbumSort | null) ?? "added";
    } catch {
      return "added";
    }
  });
  const chooseSort = (next: AlbumSort) => {
    setSort(next);
    try {
      localStorage.setItem("tonearm.library.albumSort", next);
    } catch {
      /* Optional preference. */
    }
  };
  const [mode, setMode] = useState<"quick" | "tracks">("quick");
  const [filtering, setFiltering] = useState(false);
  const source = useLibrarySource();
  const scope = source.kind === "device" ? "device" : "server";
  // Downloads are searched on this device, which knows neither lyrics nor tags.
  const trackSearch =
    !!usePersonal()?.api(scope) && source.kind !== "offline" && filters && onFilters
      ? { filters, onFilters }
      : null;
  const used = trackSearch ? filterChips(trackSearch.filters).length : 0;
  const searching = !!query.trim() || used > 0;
  const field = (
    <TextField
      label="Search the library"
      hideLabel
      type="search"
      className="app-library-search"
      placeholder="Artists, albums and tracks"
      value={query}
      onChange={(e) => onQuery(e.target.value)}
    />
  );
  const search = trackSearch ? (
    <div className="app-search-bar">
      {field}
      <IconButton
        label={used ? `Filter tracks, ${used} in use` : "Filter tracks"}
        icon={<ListFilter size={18} />}
        aria-haspopup="dialog"
        aria-pressed={used > 0}
        onClick={() => setFiltering(true)}
      />
    </div>
  ) : (
    field
  );
  const tabs = [
    {
      id: "albums" as const,
      label: "Albums",
      content: (
        <AlbumPages
          key={sort}
          sort={sort}
          onSort={chooseSort}
          onOpen={onOpenAlbum}
          filtersOpen={!mobileTools}
          active={view === "albums" && !searching}
        />
      ),
    },
    {
      id: "artists" as const,
      label: "Artists",
      content: <ArtistsView active={view === "artists" && !searching} onOpen={onOpenArtist} />,
    },
    {
      id: "folders" as const,
      label: "Folders",
      content: (
        <FoldersView place={folders} onPlace={onFolders} mobileTools={mobileTools} {...play} />
      ),
    },
  ];
  const results = searching ? (
    <>
      {trackSearch && (
        <div className="app-search-mode">
          <Segmented
            label="Search in"
            options={[
              { value: "quick", label: "Everything" },
              { value: "tracks", label: "Tracks and lyrics" },
            ]}
            // Filters only work on tracks.
            value={used ? "tracks" : mode}
            onChange={(m) => {
              setMode(m);
              if (m === "quick" && used) trackSearch.onFilters(noFilters);
            }}
          />
        </div>
      )}
      {trackSearch && (used > 0 || mode === "tracks") ? (
        <TrackSearch
          scope={scope}
          text={query}
          filters={trackSearch.filters}
          onFilters={trackSearch.onFilters}
          onPlayFrom={onPlayFrom}
          {...play}
        />
      ) : (
        <SearchResults
          query={query}
          onOpenAlbum={onOpenAlbum}
          onOpenArtist={onOpenArtist}
          {...play}
        />
      )}
      {onSearchStreaming && query.trim() && (
        <Button
          variant="ghost"
          icon={<Radio size={16} />}
          className="app-search-elsewhere"
          onClick={onSearchStreaming}
        >
          Search streaming services for “{query.trim()}”
        </Button>
      )}
    </>
  ) : null;
  const filterSheet = filtering && trackSearch && (
    <FilterSheet
      scope={scope}
      filters={trackSearch.filters}
      sheet={!!mobileTools}
      onApply={(f) => {
        trackSearch.onFilters(f);
        if (hasFilters(f)) setMode("tracks");
        setFiltering(false);
      }}
      onClose={() => setFiltering(false)}
    />
  );
  if (mobileTools)
    return (
      <MobileLibrary
        dialogs={filterSheet}
        tabs={tabs}
        view={view}
        onView={onView}
        folders={folders}
        onFolders={onFolders}
        tools={mobileTools}
        downloadsButton={downloadsButton}
        sourcePicker={sourcePicker}
        connection={connection}
        notice={notice}
        empty={empty}
        search={search}
        results={results}
        filters={
          <>
            {view === "albums" && (
              <div className="app-filter-setting">
                <span className="ta-label" id="app-album-sort">
                  Sort by
                </span>
                <div className="app-filter-options" role="group" aria-labelledby="app-album-sort">
                  {albumSorts.map((o) => (
                    <Button
                      key={o.value}
                      size="sm"
                      variant="ghost"
                      aria-pressed={o.value === sort}
                      onClick={() => chooseSort(o.value)}
                    >
                      {o.label}
                    </Button>
                  ))}
                </div>
              </div>
            )}
            {view === "folders" && (
              <div className="app-filter-setting">
                <div className="app-filter-options" role="group" aria-label="Folder layout">
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<LayoutGrid size={16} />}
                    aria-pressed={folders.layout === "tiles"}
                    onClick={() => onFolders({ ...folders, layout: "tiles" })}
                  >
                    Tiles
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<List size={16} />}
                    aria-pressed={folders.layout === "list"}
                    onClick={() => onFolders({ ...folders, layout: "list" })}
                  >
                    List
                  </Button>
                </div>
                {folders.at && (
                  <>
                    <span className="ta-label" id="app-track-sort">
                      Order tracks by
                    </span>
                    <div
                      className="app-filter-options"
                      role="group"
                      aria-labelledby="app-track-sort"
                    >
                      {trackOrders.map((o) => (
                        <Button
                          key={o.value}
                          size="sm"
                          variant="ghost"
                          aria-pressed={o.value === folders.order}
                          onClick={() => onFolders({ ...folders, order: o.value })}
                        >
                          {o.label}
                        </Button>
                      ))}
                    </div>
                  </>
                )}
              </div>
            )}
          </>
        }
      />
    );
  return (
    <>
      <div className="app-library-head">
        <div className="app-library-head__title">
          {/* The switch beside the title already says which library this is. */}
          <Head label={sourcePicker ? undefined : sourceLabel} title="Library" />
          {sourcePicker}
        </div>
        <div className="app-library-head__tools">
          {downloadsButton}
          {onShuffleLibrary && !empty && (
            <Button icon={<Shuffle size={16} />} onClick={onShuffleLibrary}>
              {shuffleLabel}
            </Button>
          )}
          {!empty && search}
        </div>
      </div>
      {notice}
      {empty ?? results ?? (
        <Tabs<LibraryView>
          label="Browse by"
          className="app-library-tabs"
          value={view}
          onChange={onView}
          tabs={tabs}
        />
      )}
      {filterSheet}
    </>
  );
});

/** The folder being swiped away (its key), so its parent can be drawn behind it. */
const FolderPeek = createContext<string | null>(null);
/** Comfortably longer than the folder layers' transitions. */
const FOLDER_SETTLE_MS = 500;

function MobileLibrary({
  tabs,
  view,
  onView,
  folders,
  onFolders,
  tools,
  downloadsButton,
  sourcePicker,
  connection,
  notice,
  empty,
  search,
  results,
  filters,
  dialogs,
}: {
  tabs: TabDefinition<LibraryView>[];
  view: LibraryView;
  onView: (view: LibraryView) => void;
  folders: FolderPlace;
  onFolders: (place: FolderPlace) => void;
  tools: MobileLibraryTools;
  downloadsButton?: ReactNode;
  sourcePicker?: ReactNode;
  connection?: ReactNode;
  notice?: ReactNode;
  empty?: ReactNode;
  search: ReactNode;
  results: ReactNode;
  filters: ReactNode;
  dialogs?: ReactNode;
}) {
  const base = useId();
  const root = useRef<HTMLDivElement>(null);
  const searchField = useRef<HTMLDivElement>(null);
  const rail = useRef<HTMLDivElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const folderPanel = useRef<HTMLDivElement>(null);
  const cache = useContext(BrowseCache);
  const scrollPositions = useRef(new Map<string, number>());
  // While swiping back, the key of the folder whose parent shows behind it.
  const [peek, setPeek] = useState<string | null>(null);
  const peekTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(peekTimer.current), []);
  const [visited, setVisited] = useState<LibraryView[]>([view]);
  if (!visited.includes(view)) setVisited([...visited, view]);
  const index = tabs.findIndex((t) => t.id === view);
  const previous = tabs[index - 1],
    next = tabs[index + 1];
  const inFolder = view === "folders" && !!folders.at;
  const searchOpen = tools.open === "search";
  const filtersOpen = tools.open === "filters";

  const location = folderKey(folders.at);
  const shown = useRef(location);
  useLayoutEffect(() => {
    const panel = folderPanel.current;
    if (!panel || view !== "folders") return;
    panel.scrollTop = scrollPositions.current.get(location) ?? 0;
    // The folder being left stays where it was on screen while it fades.
    const left = scrollPositions.current.get(shown.current) ?? 0;
    const leaving = panel.querySelector<HTMLElement>('.app-folder-contents[data-role="leaving"]');
    if (leaving) leaving.style.top = `${panel.scrollTop - left}px`;
    shown.current = location;
  }, [location, view]);
  useLayoutEffect(() => {
    if (searchOpen) searchField.current?.querySelector("input")?.focus({ preventScroll: true });
  }, [searchOpen]);

  const choose = (v: LibraryView) => {
    if (tools.open) tools.select(null);
    onView(v);
  };
  const dragTabs = (dx: number, width: number) => {
    const target = dx < 0 ? next : previous;
    if (dx && target && !visited.includes(target.id))
      setVisited((seen) => (seen.includes(target.id) ? seen : [...seen, target.id]));
    const progress = width ? Math.max(-1, Math.min(1, dx / width)) : 0;
    const el = root.current;
    if (!el) return;
    el.toggleAttribute("data-dragging", width > 0);
    if (rail.current)
      rail.current.style.transform = dx ? `translate3d(${100 * (progress - index)}%, 0, 0)` : "";
    bar.current
      ?.querySelector<HTMLElement>(".ta-tabs__indicator")
      ?.style.setProperty("--ta-tab-drag", `${-100 * progress}%`);
  };
  const tabActions = {
    scope: view,
    left: next ? () => choose(next.id) : undefined,
    right: previous ? () => choose(previous.id) : undefined,
    onSlide: dragTabs,
  };
  const tabSwipe = useSwipe({ ...tabActions, tapSelector: "[role=tab]" });
  const pageSwipe = useSwipe({
    ...tabActions,
    scope: `${view}/${location}/${tools.open}`,
    tapSelector: "[data-browse-link]",
    ...(searchOpen || inFolder
      ? {
          left: undefined,
          right: () => {
            if (searchOpen) tools.select(null);
            else onFolders({ ...folders, at: parentFolders(folders.at, cache).at(-1) ?? null });
          },
          onSlide: (dx: number, width: number) => {
            const pull = Math.max(0, dx);
            root.current?.toggleAttribute("data-pulling-back", width > 0);
            const progress = width ? Math.min(1, pull / (width * 0.6)) : 0;
            // Only a few layers move. A CSS variable on the library would restyle every row.
            const layer = (selector: string) =>
              root.current?.querySelector<HTMLElement>(selector) ?? null;
            const set = (el: HTMLElement | null, opacity?: number, slide = false) => {
              if (!el) return;
              el.style.opacity = width && opacity !== undefined ? opacity.toFixed(3) : "";
              el.style.translate = width && slide ? `${pull}px 0` : "";
            };
            if (searchOpen) {
              set(layer(".app-search-results"), undefined, true);
              return;
            }
            const behind = layer('.app-folder-contents[data-role="behind"]');
            set(layer('.app-folder-contents[data-role="current"]'), 1 - 0.75 * progress, true);
            set(behind, progress);
            set(layer(".app-folder-focus"), 1 - progress * progress);
            clearTimeout(peekTimer.current);
            if (width > 0) {
              const panel = folderPanel.current;
              const parent = parentFolders(folders.at, cache).at(-1) ?? null;
              const rest = scrollPositions.current.get(folderKey(parent)) ?? 0;
              if (panel && behind) behind.style.top = `${panel.scrollTop - rest}px`;
              setPeek(location);
            } else peekTimer.current = setTimeout(() => setPeek(null), FOLDER_SETTLE_MS);
          },
        }
      : {}),
  });

  return (
    <div
      className="app-library-mobile"
      ref={root}
      style={{ "--browse-index": index } as CSSProperties}
    >
      <div className="app-library-head">
        <Head title={empty ? "Library" : results ? "Search" : (tabs[index]?.label ?? "Albums")} />
        <div className="app-library-actions">
          {connection}
          {downloadsButton}
          {!empty && !results && view !== "artists" && (
            <IconButton
              label="Library filters"
              icon={<SlidersHorizontal size={20} />}
              aria-haspopup="dialog"
              aria-expanded={filtersOpen}
              onClick={() => tools.select("filters")}
            />
          )}
          {!empty && (
            <IconButton
              label={searchOpen ? "Close search" : "Search the library"}
              icon={searchOpen ? <X size={20} /> : <SearchIcon size={20} />}
              aria-expanded={searchOpen}
              onClick={() => tools.select(searchOpen ? null : "search")}
            />
          )}
        </div>
        <div
          className="app-tool-reveal"
          data-open={searchOpen}
          inert={!searchOpen}
          aria-hidden={!searchOpen}
          ref={searchField}
        >
          <div>{search}</div>
        </div>
      </div>
      {sourcePicker && <div className="app-source-row">{sourcePicker}</div>}
      {notice}
      {empty}
      {/* Results come from the whole library, so the tabs say nothing about them. */}
      <div className="app-browse-tabs" ref={bar} hidden={!!empty || !!results} {...tabSwipe}>
        <TabList base={base} label="Browse by" value={view} onChange={choose} tabs={tabs} />
      </div>
      <div className="app-browse-viewport" hidden={!!empty} {...pageSwipe}>
        <div className="app-browse-rail" ref={rail} hidden={!!results}>
          {tabs.map((t) => (
            <div
              key={t.id}
              role="tabpanel"
              className="app-browse-page"
              ref={t.id === "folders" ? folderPanel : undefined}
              onScroll={
                t.id === "folders" && t.id === view
                  ? (e) => scrollPositions.current.set(location, e.currentTarget.scrollTop)
                  : undefined
              }
              id={`${base}-panel-${t.id}`}
              aria-labelledby={`${base}-tab-${t.id}`}
              aria-hidden={t.id !== view}
              inert={t.id !== view}
              tabIndex={t.id === view ? 0 : -1}
            >
              {visited.includes(t.id) && (
                <FolderPeek.Provider value={peek}>{t.content}</FolderPeek.Provider>
              )}
            </div>
          ))}
        </div>
        {results && <div className="app-search-results">{results}</div>}
      </div>
      <Dialog
        title="Library filters"
        open={filtersOpen}
        onClose={() => tools.select(null)}
        variant="sheet"
        swipeToClose
      >
        <div className="app-filter-panel">{filters}</div>
      </Dialog>
      {dialogs}
    </div>
  );
}

const albumSorts = [
  { value: "added", label: "Recently added" },
  { value: "title", label: "Title" },
  { value: "artist", label: "Artist" },
  { value: "year", label: "Year" },
] as const;
const trackOrders = [
  { value: "number", label: "Track number" },
  { value: "title", label: "Title" },
  { value: "file", label: "File name" },
] as const;
type AlbumSort = (typeof albumSorts)[number]["value"];
const PAGE = 120;

function useGridPages<T extends { id: number }>(
  group: string,
  active: boolean,
  fetchPage: (offset: number) => Promise<Page<T>>,
) {
  const cache = useContext(BrowseCache);
  const [pages, setPages] = useState(1);
  // Keep the entire visible window together when a scan inserts items ahead of
  // page two. Its current cards stay mounted until the updated pages are ready.
  const { data, error } = useLibraryData(
    `${group}/pages/${pages}`,
    async () => {
      const items = new Map<number, T>();
      let offset = 0;
      let total = 0;
      for (let i = 0; i < pages; i++) {
        const read = () => fetchPage(offset);
        const page = await (cache ? cache.load(`${group}/offset/${offset}`, read) : read());
        for (const item of page.items) items.set(item.id, item);
        offset += page.items.length;
        total = page.total;
        if (!page.items.length || offset >= total) break;
      }
      return { items: [...items.values()], total, more: offset < total && offset > 0, pages };
    },
    group,
  );
  const loading = data?.pages !== pages;
  const more = data?.more ?? false;
  const sentinel = useRef<HTMLDivElement>(null);

  const loadMore = useCallback(() => {
    if (!loading && more) setPages(pages + 1);
  }, [loading, more, pages]);
  useEffect(() => {
    const el = sentinel.current;
    if (!el || !active || !more || loading || typeof IntersectionObserver === "undefined") return;
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) loadMore();
      },
      { rootMargin: "800px" },
    );
    io.observe(el);
    return () => io.disconnect();
  }, [active, more, loading, loadMore]);

  const moreButton = data && more && (
    <div ref={sentinel} className="app-more">
      <Button variant="ghost" disabled={loading} onClick={loadMore}>
        {loading
          ? "Loading…"
          : `Show more (${(data.total - data.items.length).toLocaleString()} left)`}
      </Button>
    </div>
  );
  return { data, error, moreButton };
}

/** Albums loaded a page at a time as the end of the grid comes into view. */
function AlbumPages({
  sort,
  onSort,
  onOpen,
  filtersOpen,
  active,
}: {
  sort: AlbumSort;
  filtersOpen: boolean;
  active: boolean;
  onSort: (s: AlbumSort) => void;
  onOpen: (a: Album) => void;
}) {
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const library = useLibrarySource();
  const { data, error, moreButton } = useGridPages(`albums/${sort}`, active, (offset) =>
    library.albums(sort, offset, PAGE),
  );
  const albums = data?.items ?? [];
  const total = data?.total ?? null;
  if (error) return <Problem message={error} />;
  if (!data) return <AlbumGridSkeleton label="Loading albums…" />;
  if (total === 0) {
    return <LibraryEmpty what="albums" />;
  }
  return (
    <>
      <div className="app-toolbar">
        <p className="ta-secondary">
          {total !== null && (
            <>
              <span className="ta-data">{total.toLocaleString()}</span>{" "}
              {total === 1 ? "album" : "albums"}
            </>
          )}
        </p>
        {filtersOpen && (
          <SelectField
            label="Sort by"
            className="app-order"
            value={sort}
            onChange={(e) => onSort(e.target.value as AlbumSort)}
            options={[...albumSorts]}
          />
        )}
      </div>
      <AlbumWindow items={albums} label="Albums" arrive={`albums-${library.kind}`}>
        {(a, position) => (
          <AlbumCard
            key={a.id}
            position={position}
            title={a.title}
            artist={a.artist.name}
            artUrl={artUrl(a.artwork?.id, 384)}
            badge={formatBadge(a.format)}
            onOpen={() => onOpen(a)}
            onMenu={menu ? (at) => menu.open({ kind: "album", album: a }, at) : undefined}
            onPlay={menu ? () => menu.play({ kind: "album", album: a }) : undefined}
            downloaded={marks.done.has(downloadKey({ kind: "album", album: a }))}
          />
        )}
      </AlbumWindow>
      {moreButton}
    </>
  );
}

function plural(n: number, one: string, many: string) {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}

function ArtistsView({ onOpen, active }: { onOpen: (a: Artist) => void; active: boolean }) {
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const library = useLibrarySource();
  const { data, error, moreButton } = useGridPages("artists", active, (offset) =>
    library.artists(offset, PAGE),
  );
  if (error) return <Problem message={error} />;
  if (!data) return <AlbumGridSkeleton label="Loading artists…" />;
  if (data.items.length === 0) {
    return <LibraryEmpty what="artists" />;
  }
  return (
    <>
      <AlbumWindow items={data.items} label="Artists" arrive={`artists-${library.kind}`}>
        {(a, position) => (
          <AlbumCard
            key={a.id}
            position={position}
            title={a.name}
            artist={plural(a.albumCount, "album", "albums")}
            artUrl={artUrl(a.artworkId, 384)}
            onOpen={() => onOpen(a)}
            onMenu={menu ? (at) => menu.open({ kind: "artist", artist: a }, at) : undefined}
            onPlay={menu ? () => menu.play({ kind: "artist", artist: a }) : undefined}
            downloaded={marks.done.has(downloadKey({ kind: "artist", artist: a }))}
          />
        )}
      </AlbumWindow>
      {moreButton}
    </>
  );
}

/** One artist: their albums. */
export const ArtistScreen = memo(function ArtistScreen({
  artist,
  onOpenAlbum,
  onBack,
}: {
  artist: Artist;
  onOpenAlbum: (a: Album) => void;
  onBack: () => void;
}) {
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const library = useLibrarySource();
  const { data, error } = useLibraryData(`artist/${artist.id}`, () => library.artist(artist.id));
  const summary = data ?? artist;
  const favourites = useFavourites();
  const artistHeart = favouriteOf(favourites, "artist", summary.id);
  const play = menu ? () => menu.play({ kind: "artist", artist: summary }) : undefined;
  // Nobody keeps pictures of artists, so their records stand in for them. Until those are
  // known, the one cover that is.
  const covers = (data?.albums ?? []).flatMap((a) => (a.artwork ? [a.artwork.id] : [])).slice(0, 4);
  if (!covers.length && summary.artworkId !== null) covers.push(summary.artworkId);
  return (
    <>
      <ItemHero
        label="Artist"
        title={summary.name}
        art={
          <ArtMosaic
            urls={covers.map((id) => artUrl(id, covers.length < 4 ? 384 : 256))}
            seed={summary.name}
          />
        }
        colours={artUrl(covers[0], 96)}
        seed={summary.name}
        round
        playLabel={`Play ${summary.name}`}
        onPlay={play}
        onBack={onBack}
      >
        <p className="ta-secondary">
          {plural(summary.albumCount, "album", "albums")} ·{" "}
          {plural(summary.trackCount, "track", "tracks")}
        </p>
        <div>
          {play && (
            <Button variant="primary" icon={<Play size={16} />} onClick={play}>
              Play all
            </Button>
          )}
          {artistHeart && <FavouriteButton {...artistHeart} />}
          {menu && (
            <MenuButton
              label={`More for ${summary.name}`}
              onMenu={(at) => menu.open({ kind: "artist", artist: summary }, at)}
            />
          )}
        </div>
      </ItemHero>
      {error && <Problem message={error} />}
      {!data && !error && <AlbumGridSkeleton label="Loading albums…" />}
      <AlbumGrid label={`Albums by ${summary.name}`}>
        {data?.albums.map((a) => (
          <AlbumCard
            key={a.id}
            title={a.title}
            artist={a.year ? String(a.year) : a.artist.name}
            artUrl={artUrl(a.artwork?.id, 384)}
            badge={formatBadge(a.format)}
            onOpen={() => onOpenAlbum(a)}
            onMenu={menu ? (at) => menu.open({ kind: "album", album: a }, at) : undefined}
            onPlay={menu ? () => menu.play({ kind: "album", album: a }) : undefined}
            downloaded={marks.done.has(downloadKey({ kind: "album", album: a }))}
          />
        ))}
      </AlbumGrid>
    </>
  );
});

const byText = (a: string, b: string) =>
  a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });

/** Tracks in the chosen order. `number` keeps the server's album, disc and track order. */
export function orderTracks(tracks: Track[], order: TrackOrder): Track[] {
  if (order === "title") return [...tracks].sort((a, b) => byText(a.title, b.title));
  if (order === "file") return [...tracks].sort((a, b) => byText(a.fileName, b.fileName));
  return tracks;
}

function lengthLabel(tracks: Track[]) {
  const minutes = Math.round(tracks.reduce((sum, t) => sum + t.durationMs, 0) / 60000);
  return minutes < 1 ? "under a minute" : `${minutes} min`;
}

function tracksLabel(n: number) {
  return plural(n, "track", "tracks");
}

function FolderPath({
  folder,
  parents,
  go,
  mobile,
}: {
  folder: FolderRef | null;
  parents: FolderRef[];
  go: (f: FolderRef | null) => void;
  mobile: boolean;
}) {
  const [pathOpen, setPathOpen] = useState(false);
  if (mobile) {
    const current = folder?.name ?? "All folders";
    return (
      <>
        <nav aria-label="Folder path" className="app-crumbs" data-no-swipe="">
          <ol>
            {folder && (
              <li>
                <button
                  type="button"
                  className="app-crumb-icon"
                  aria-label="All folders"
                  onClick={() => go(null)}
                >
                  <Folder size={17} aria-hidden="true" />
                </button>
                <ChevronRight size={14} aria-hidden="true" />
              </li>
            )}
            {parents.length > 1 && (
              <li>
                <button
                  type="button"
                  className="app-crumb-icon"
                  aria-label="Show parent folders"
                  aria-haspopup="dialog"
                  onClick={() => setPathOpen(true)}
                >
                  <MoreHorizontal size={18} />
                </button>
                <ChevronRight size={14} aria-hidden="true" />
              </li>
            )}
            {parents.slice(-1).map((parent) => (
              <li className="app-crumb-parent" key={parent.path}>
                <button
                  type="button"
                  className="app-link"
                  title={parent.name}
                  onClick={() => go(parent)}
                >
                  {parent.name}
                </button>
                <ChevronRight size={14} aria-hidden="true" />
              </li>
            ))}
            <li aria-current="page" className="app-crumbs__here" title={current}>
              {!folder && <Folder size={16} />}
              <span>{current}</span>
            </li>
          </ol>
        </nav>
        <Dialog
          open={pathOpen}
          title="Folder path"
          variant="sheet"
          swipeToClose
          onClose={() => setPathOpen(false)}
        >
          <ol className="app-parent-folders" aria-label="Parent folders" data-no-swipe="">
            {[null, ...parents].map((parent) => (
              <li key={parent?.path ?? "/"}>
                <button
                  type="button"
                  onClick={() => {
                    setPathOpen(false);
                    go(parent);
                  }}
                >
                  <Folder size={16} />
                  {parent?.name ?? "All folders"}
                </button>
              </li>
            ))}
            <li aria-current="page">{current}</li>
          </ol>
        </Dialog>
      </>
    );
  }
  return (
    <Breadcrumbs
      label="Folder path"
      className="app-breadcrumbs"
      items={[
        ...(folder ? [null, ...parents] : []).map((c) => ({
          label: c?.name ?? "All folders",
          icon: c ? undefined : <Folder size={15} aria-hidden="true" />,
          onSelect: () => go(c),
        })),
        {
          label: folder?.name ?? "All folders",
          icon: folder ? undefined : <Folder size={15} aria-hidden="true" />,
        },
      ]}
    />
  );
}

/** A folder in the list layout; right-click, long-press or "⋯" opens its menu. */
function FolderRow({ folder: f, onOpen }: { folder: FolderEntry; onOpen: () => void }) {
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const onMenu = menu ? (at: MenuPoint) => menu.open({ kind: "folder", folder: f }, at) : undefined;
  const trigger = useMenuTrigger(onMenu);
  return (
    <li className="app-folder-item">
      <button
        type="button"
        className="app-folder"
        data-browse-link=""
        onClick={onOpen}
        {...trigger}
      >
        {f.artworkId != null ? (
          <img className="app-folder__art" src={artUrl(f.artworkId, 96)} alt="" />
        ) : (
          <span className="app-folder__art app-folder__art--empty" aria-hidden="true">
            <Folder size={18} />
          </span>
        )}
        <span className="app-folder__name">{f.name}</span>
        {folderSaved(marks, f) && <DownloadedMark />}
        <span className="ta-data ta-tertiary">{tracksLabel(f.trackCount)}</span>
      </button>
      {onMenu && !menu?.narrow && (
        <MenuButton label={`More for ${f.name}`} reveal onMenu={onMenu} />
      )}
    </li>
  );
}

function FoldersView({
  place,
  onPlace,
  mobileTools,
  ...play
}: PlayProps & {
  place: FolderPlace;
  onPlace: (p: FolderPlace) => void;
  mobileTools?: MobileLibraryTools | undefined;
}) {
  const library = useLibrarySource();
  const { data } = useLibraryData(folderKey(place.at), () =>
    library.folders(place.at ?? undefined),
  );
  const cache = useContext(BrowseCache);
  const go = (at: FolderRef | null) => onPlace({ ...place, at });
  const tracks = data ? orderTracks(data.tracks, place.order) : [];
  const parents = data?.parents ?? parentFolders(place.at, cache);
  const layers = useFolderLayers(place.at, parents.at(-1) ?? null, !!mobileTools);

  return (
    <div className="app-folders-view">
      <div className="app-toolbar">
        <FolderPath
          folder={data?.folder ?? place.at}
          parents={parents}
          go={go}
          mobile={!!mobileTools}
        />
        {!mobileTools && (
          <div className="app-toolbar__tools" data-no-swipe="">
            {tracks.length > 1 && (
              <SelectField
                label="Order tracks by"
                className="app-order"
                value={place.order}
                onChange={(e) => onPlace({ ...place, order: e.target.value as TrackOrder })}
                options={[...trackOrders]}
              />
            )}
            <div className="app-segmented" role="group" aria-label="Show folders as">
              <IconButton
                label="Tiles"
                icon={<LayoutGrid size={16} />}
                pressed={place.layout === "tiles"}
                onClick={() => onPlace({ ...place, layout: "tiles" })}
              />
              <IconButton
                label="List"
                icon={<List size={16} />}
                pressed={place.layout === "list"}
                onClick={() => onPlace({ ...place, layout: "list" })}
              />
            </div>
          </div>
        )}
      </div>

      <div className="app-folder-layers">
        {layers.flatMap(({ at, role, enter }, i) => [
          // Between the parent and the folder in front of it: blurs the parent until it is open.
          i > 0 && (
            <div
              key="focus"
              className="app-folder-focus"
              data-open={role === "leaving"}
              data-enter={layers[0]?.enter}
              aria-hidden="true"
            />
          ),
          <FolderContents
            key={folderKey(at)}
            at={at}
            view={place}
            onPlace={onPlace}
            role={role}
            enter={enter}
            mobile={!!mobileTools}
            {...play}
          />,
        ])}
      </div>
    </div>
  );
}

interface FolderLayer {
  at: FolderRef | null;
  /** The parent waiting behind a swipe, the open folder, or the one just left. */
  role: "behind" | "current" | "leaving";
  /** How the open folder arrived: from behind a swipe it is already in place. */
  enter?: "focus" | "revealed" | undefined;
}

const isParent = (at: FolderRef | null, of: FolderRef | null) =>
  !!of &&
  (!at ||
    (at.rootId === of.rootId && (at.path === "" ? !!of.path : of.path.startsWith(`${at.path}/`))));

/**
 * On phones, going up a folder shifts focus: the parent sharpens behind the
 * folder while that one blurs away. Layers keep their key as they change role,
 * so a parent revealed by a swipe becomes the open folder without remounting.
 */
function useFolderLayers(at: FolderRef | null, parent: FolderRef | null, mobile: boolean) {
  const peek = useContext(FolderPeek);
  const key = folderKey(at);
  const [last, setLast] = useState<{
    at: FolderRef | null;
    left?: FolderRef | null;
    enter?: FolderLayer["enter"];
  }>({ at });
  if (folderKey(last.at) !== key) {
    setLast(
      mobile && isParent(at, last.at)
        ? { at, left: last.at, enter: peek === folderKey(last.at) ? "revealed" : "focus" }
        : { at },
    );
  }
  const left = last.left;
  useEffect(() => {
    if (!left) return;
    const timer = setTimeout(() => setLast(({ at, enter }) => ({ at, enter })), FOLDER_SETTLE_MS);
    return () => clearTimeout(timer);
  }, [left]);

  const layers: FolderLayer[] = [{ at, role: "current", enter: last.enter }];
  if (mobile && at && peek === key) layers.unshift({ at: parent, role: "behind" });
  if (left) layers.push({ at: left, role: "leaving" });
  return layers;
}

/** Memoised: starting a swipe adds the parent without rendering a long open folder again. */
const FolderContents = memo(function FolderContents({
  at,
  view,
  onPlace,
  role,
  enter,
  mobile,
  currentId,
  onPlay,
  onQueue,
}: PlayProps & {
  at: FolderRef | null;
  /** The layout and order to show it in. */
  view: FolderPlace;
  onPlace: (p: FolderPlace) => void;
  role: FolderLayer["role"];
  enter: FolderLayer["enter"];
  mobile: boolean;
}) {
  const place = { ...view, at };
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const favourites = useFavourites();
  const library = useLibrarySource();
  const { data, error } = useLibraryData(folderKey(place.at), () =>
    library.folders(place.at ?? undefined),
  );
  const problem = error ? (
    <Problem message={error} />
  ) : !data && role === "current" ? (
    <TrackListSkeleton label="Loading folder…" />
  ) : null;
  const tracks = data ? orderTracks(data.tracks, place.order) : [];
  const trackTiles = mobile && place.layout === "tiles";
  const settings = library.kind === "server" ? data?.folder?.settings : undefined;
  const canPlayFolder = tracks.length > 0 || (!!settings?.recursive && !!data?.folder?.trackCount);
  const [playError, setPlayError] = useState<string | null>(null);
  const playFolder = (folder: FolderEntry, shuffle?: boolean) => {
    setPlayError(null);
    folderQueue(folder, library, shuffle).then(
      (queue) =>
        queue.length ? onPlay(queue, 0) : setPlayError("There's nothing to play in this folder."),
      (e: unknown) => setPlayError(errorText(e)),
    );
  };
  const open = (f: FolderEntry) =>
    onPlace({ ...place, at: { rootId: f.rootId, path: f.path, name: f.name } });

  return (
    <div
      className="app-folder-contents"
      data-role={role}
      data-enter={enter}
      inert={role !== "current"}
      aria-hidden={role !== "current"}
    >
      {problem}
      {data && (
        <>
          {data.folders.length === 0 && tracks.length === 0 && (
            <EmptyState
              icon={<FolderOpen size={22} />}
              title="No music here"
              body="Nothing in this folder has been indexed yet."
            />
          )}

          {data.folders.length > 0 &&
            (place.layout === "tiles" ? (
              <AlbumGrid label="Folders">
                {data.folders.map((f) => (
                  <AlbumCard
                    key={`${f.rootId}:${f.path}`}
                    title={f.name}
                    artist={tracksLabel(f.trackCount)}
                    artUrl={artUrl(f.artworkId, 384)}
                    onOpen={() => open(f)}
                    onMenu={menu ? (at) => menu.open({ kind: "folder", folder: f }, at) : undefined}
                    onPlay={menu ? () => menu.play({ kind: "folder", folder: f }) : undefined}
                    downloaded={folderSaved(marks, f)}
                  />
                ))}
              </AlbumGrid>
            ) : (
              <ul className="app-folders" aria-label="Folders">
                {data.folders.map((f) => (
                  <FolderRow key={`${f.rootId}:${f.path}`} folder={f} onOpen={() => open(f)} />
                ))}
              </ul>
            ))}

          {(tracks.length > 0 || settings) && (
            <section className="app-section" aria-label="Tracks in this folder">
              {data.folder && (
                <header className="app-album app-album--folder">
                  {data.folder.artworkId != null ? (
                    <img
                      className="app-album__art"
                      src={artUrl(data.folder.artworkId, 384)}
                      alt=""
                    />
                  ) : (
                    <div className="app-album__art" aria-hidden="true" />
                  )}
                  <div className="app-album__text">
                    <span className="ta-label">Folder</span>
                    <h2 className="ta-headline">{data.folder.name}</h2>
                    <p className="ta-secondary">
                      {tracks.length > 0
                        ? `${tracksLabel(tracks.length)} · ${lengthLabel(tracks)}`
                        : tracksLabel(data.folder.trackCount)}
                    </p>
                    {settings?.description && (
                      <p className="app-folder-description">{settings.description}</p>
                    )}
                    {playError && <p role="alert">{playError}</p>}
                    <div>
                      <Button
                        variant="primary"
                        disabled={!canPlayFolder}
                        icon={settings?.shuffle ? <Shuffle size={16} /> : <Play size={16} />}
                        onClick={() =>
                          settings && data.folder ? playFolder(data.folder) : onPlay(tracks, 0)
                        }
                      >
                        {settings?.shuffle ? "Shuffle folder" : "Play folder"}
                      </Button>
                      {canPlayFolder && settings?.shuffle && data.folder && (
                        <Button
                          variant="ghost"
                          onClick={() => data.folder && playFolder(data.folder, false)}
                        >
                          Play in order
                        </Button>
                      )}
                      {menu && (
                        <MenuButton
                          label={`More for ${data.folder.name}`}
                          onMenu={(at) =>
                            data.folder && menu.open({ kind: "folder", folder: data.folder }, at)
                          }
                        />
                      )}
                    </div>
                  </div>
                </header>
              )}
              {tracks.length > 0 && (
                <TrackList
                  label="Tracks in this folder"
                  className={trackTiles ? "app-track-tiles" : undefined}
                >
                  {trackRows(
                    tracks,
                    currentId,
                    (i) => onPlay(tracks, i),
                    (t, i) => (place.order === "number" ? (t.trackNumber ?? i + 1) : i + 1),
                    onQueue,
                    trackTiles,
                    menu,
                    marks,
                    favourites,
                  )}
                </TrackList>
              )}
            </section>
          )}
        </>
      )}
    </div>
  );
});

export const AlbumScreen = memo(function AlbumScreen({
  album,
  mobile,
  currentId,
  onPlay,
  onQueue,
  onBack,
  onOpenAlbum,
  onPerson,
}: PlayProps & {
  album: Album;
  mobile: boolean;
  onBack: () => void;
  onOpenAlbum: (album: Album) => void;
  onPerson?: ((person: PersonRef) => void) | undefined;
}) {
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const favourites = useFavourites();
  const library = useLibrarySource();
  const { data, error } = useLibraryData(`album/${album.id}`, () => library.album(album.id));
  const a = data ?? album;
  const tracks = data?.tracks ?? [];
  const albumHeart = favouriteOf(favourites, "album", a.id);
  const minutes = Math.round(a.durationMs / 60000);
  const length = minutes < 1 ? "under a minute" : `${minutes} min`;
  return (
    <>
      <ItemHero
        label="Album"
        title={a.title}
        art={
          <Artwork
            src={artUrl(a.artwork?.id, mobile ? 384 : 512)}
            seed={`${a.artist.name} — ${a.title}`}
            alt=""
          />
        }
        colours={artUrl(a.artwork?.id, 96)}
        seed={`${a.artist.name} — ${a.title}`}
        playLabel="Play album"
        onPlay={tracks.length ? () => onPlay(tracks, 0) : undefined}
        onBack={onBack}
      >
        <p className="ta-secondary">
          {a.artist.name}
          {a.year ? ` · ${a.year}` : ""} · {a.trackCount} tracks · {length}
          {formatBadge(a.format) ? ` · ${formatBadge(a.format)}` : ""}
        </p>
        <div>
          <Button
            variant="primary"
            icon={<Play size={16} />}
            onClick={() => onPlay(tracks, 0)}
            disabled={tracks.length === 0}
          >
            Play album
          </Button>
          {mobile && <ReaderButton album={readerAlbum(a)} compact />}
          {onQueue && mobile && (
            <IconButton
              label="Add to queue"
              icon={<ListPlus size={20} />}
              onClick={() => onQueue(tracks, "end")}
              disabled={tracks.length === 0}
            />
          )}
          {onQueue && !mobile && (
            <Button
              variant="ghost"
              icon={<ListPlus size={16} />}
              onClick={() => onQueue(tracks, "end")}
              disabled={tracks.length === 0}
            >
              Add to queue
            </Button>
          )}
          {!mobile && <ReaderButton album={readerAlbum(a)} />}
          {albumHeart && <FavouriteButton {...albumHeart} />}
          {menu && (
            <MenuButton
              label={`More for ${a.title}`}
              onMenu={(at) => menu.open({ kind: "album", album: a }, at)}
            />
          )}
        </div>
      </ItemHero>
      <ItemTags item={{ kind: "album", id: a.id }} scope={scopeOf(a.id)} title={a.title} />
      {error && <Problem message={error} />}
      {!data && !error && <TrackListSkeleton label="Loading tracks…" />}
      <TrackList label={`Tracks on ${a.title}`}>
        {trackRows(
          tracks,
          currentId,
          (i) => onPlay(tracks, i),
          (t, i) => t.trackNumber ?? i + 1,
          onQueue,
          false,
          menu,
          marks,
          favourites,
        )}
      </TrackList>
      {library.kind !== "device" && (
        <AlbumExtras albumId={a.id} title={a.title} trackIds={tracks.map((t) => t.id)} />
      )}
      <NotesSection item={{ kind: "album", id: a.id }} title={a.title} />
      <AlbumCredits tracks={tracks} onPerson={onPerson} />
      {library.kind === "server" && (
        <DiscogsEdition key={`discogs-${album.id}`} albumId={album.id} />
      )}
      {library.kind === "server" && (
        <OtherEditions key={album.id} albumId={album.id} mobile={mobile} onOpen={onOpenAlbum} />
      )}
    </>
  );
});

// Search ---------------------------------------------------------------------

/** Results for a query typed in the Library's search field. */
export function SearchResults({
  query,
  currentId,
  onPlay,
  onQueue,
  onOpenAlbum,
  onOpenArtist,
}: PlayProps & {
  query: string;
  onOpenAlbum: (a: Album) => void;
  onOpenArtist: (a: Artist) => void;
}) {
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const favourites = useFavourites();
  const library = useLibrarySource();
  const [results, setResults] = useState<SearchResults | null>(null);
  const revision = useBrowseRevision();
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const q = query.trim();
    if (!q) return;
    let live = true;
    const t = setTimeout(() => {
      library.search(q).then(
        (r) => {
          if (!live) return;
          setResults(r);
          setError(null);
        },
        (e: unknown) => {
          if (live) setError(errorText(e));
        },
      );
    }, 200);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [library, query, revision]);

  if (error) return <Problem message={error} />;
  if (!results) return null;
  if (results.artists.length + results.albums.length + results.tracks.length === 0) {
    return (
      <EmptyState
        icon={<SearchIcon size={22} />}
        title="Nothing found"
        body="Try fewer words, or part of a name."
      />
    );
  }
  return (
    <div className="app-results">
      {results.artists.length > 0 && (
        <section className="app-section" aria-label="Artists">
          <h2 className="ta-title">Artists</h2>
          <AlbumGrid label="Artists found">
            {results.artists.map((a) => (
              <AlbumCard
                key={a.id}
                title={a.name}
                artist={plural(a.albumCount, "album", "albums")}
                artUrl={artUrl(a.artworkId, 384)}
                onOpen={() => onOpenArtist(a)}
                onMenu={menu ? (at) => menu.open({ kind: "artist", artist: a }, at) : undefined}
                onPlay={menu ? () => menu.play({ kind: "artist", artist: a }) : undefined}
                downloaded={marks.done.has(downloadKey({ kind: "artist", artist: a }))}
              />
            ))}
          </AlbumGrid>
        </section>
      )}
      {results.albums.length > 0 && (
        <section className="app-section" aria-label="Albums">
          <h2 className="ta-title">Albums</h2>
          <AlbumGrid label="Albums found">
            {results.albums.map((a) => (
              <AlbumCard
                key={a.id}
                title={a.title}
                artist={a.artist.name}
                artUrl={artUrl(a.artwork?.id, 384)}
                badge={formatBadge(a.format)}
                onOpen={() => onOpenAlbum(a)}
                onMenu={menu ? (at) => menu.open({ kind: "album", album: a }, at) : undefined}
                onPlay={menu ? () => menu.play({ kind: "album", album: a }) : undefined}
                downloaded={marks.done.has(downloadKey({ kind: "album", album: a }))}
              />
            ))}
          </AlbumGrid>
        </section>
      )}
      {results.tracks.length > 0 && (
        <section className="app-section" aria-label="Tracks">
          <h2 className="ta-title">Tracks</h2>
          <TrackList label="Tracks found">
            {trackRows(
              results.tracks,
              currentId,
              (i) => onPlay(results.tracks, i),
              (_, i) => i + 1,
              onQueue,
              false,
              menu,
              marks,
              favourites,
            )}
          </TrackList>
        </section>
      )}
    </div>
  );
}

// Devices --------------------------------------------------------------------

export function DevicesScreen({
  scenes,
  sync,
  android = false,
  dsd = false,
  format,
  compact = false,
  castRoute,
}: {
  /** Listening scenes, above the outputs. */
  scenes?: ReactNode;
  /** Synchronized audio, after the settings of the output in use. */
  sync?: ReactNode;
  android?: boolean;
  dsd?: boolean;
  format?: AudioFormat | undefined;
  compact?: boolean;
  castRoute?: CastRoute;
}) {
  return (
    <>
      <ViewTitle title="Output device" />
      {scenes}
      <OutputList
        android={android}
        dsd={dsd}
        format={format}
        compact={compact}
        castRoute={castRoute}
        sync={sync}
      />
    </>
  );
}

/**
 * Mobile: the Output tab chooses between this device's outputs and receivers,
 * so neither list has to scroll past the other.
 */
export function OutputHub({
  scenes,
  onConnect,
  outputName,
  receiversText,
  onDevice,
  onReceivers,
}: {
  /** Listening scenes, above the destinations. */
  scenes?: ReactNode;
  outputName: string;
  receiversText: string;
  /** Opens Tonearm Connect; left out when not signed in to a server. */
  onConnect?: (() => void) | undefined;
  onDevice: () => void;
  onReceivers: () => void;
}) {
  return (
    <>
      <Head title="Output" />
      {scenes}
      <ul className="app-devices app-output-hub" aria-label="Output">
        <li>
          <button type="button" className="app-device" onClick={onDevice}>
            <DeviceDrawing kind={deviceKind(outputName)} />
            <span className="app-device__text">
              <span>This device</span>
              <span className="ta-tertiary">{outputName}</span>
            </span>
            <ChevronRight size={16} aria-hidden="true" />
          </button>
        </li>
        <li>
          <button type="button" className="app-device" onClick={onReceivers}>
            <DeviceDrawing kind="network" />
            <span className="app-device__text">
              <span>Receivers</span>
              <span className="ta-tertiary">{receiversText}</span>
            </span>
            <ChevronRight size={16} aria-hidden="true" />
          </button>
        </li>
        {onConnect && (
          <li>
            <button type="button" className="app-device" onClick={onConnect}>
              <DeviceDrawing kind="computer" />
              <span className="app-device__text">
                <span>Tonearm Connect</span>
                <span className="ta-tertiary">Your other phones and computers</span>
              </span>
              <ChevronRight size={16} aria-hidden="true" />
            </button>
          </li>
        )}
      </ul>
    </>
  );
}

/** The output devices to choose from; `onChosen` runs after a switch. */
export function OutputList({
  onConnect,
  onChosen,
  castRoute,
  sync,
  android = false,
  dsd = false,
  format,
  compact = false,
  onReceivers,
}: {
  onChosen?: (id: string) => void;
  castRoute?: CastRoute | undefined;
  /** Synchronized audio, left out where only an output is picked. */
  sync?: ReactNode;
  /** Opens Tonearm Connect; left out when not signed in to a server. */
  onConnect?: (() => void) | undefined;
  android?: boolean;
  dsd?: boolean;
  format?: AudioFormat | undefined;
  compact?: boolean;
  /** Adds a row that opens the Receivers screen. */
  onReceivers?: (() => void) | undefined;
}) {
  const [list, setList] = useState<{
    devices: OutputDevice[];
    selected: string;
    soundKeys?: string[];
    maxRate?: number;
  } | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    const refresh = () => {
      void outputs.list().then(
        (result) => {
          if (active) setList(result);
        },
        (e: unknown) => {
          if (active) setError(errorText(e));
        },
      );
    };
    const listener = android ? outputs.onAndroidChange(refresh) : outputs.onDesktopChange(refresh);
    refresh();
    return () => {
      active = false;
      void listener?.then((off) => off());
    };
  }, [android]);

  const [choosing, setChoosing] = useState<string | null>(null);
  // Phones: the list opens in a sheet.
  const [picking, setPicking] = useState(false);
  const choose = async (id: string) => {
    setChoosing(id);
    setError(null);
    try {
      await outputs.select(id);
      await castRoute?.leave();
      setList(await outputs.list());
      onChosen?.(id);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setChoosing(null);
    }
  };

  const selectedId = castRoute?.target ? null : (list?.selected ?? null);
  const inUse = list?.devices.find((d) => d.id === list.selected);
  const row = (d: OutputDevice) => {
    const selected = d.id === selectedId;
    return (
      <li key={d.id}>
        <button
          type="button"
          className="app-device"
          aria-pressed={selected}
          disabled={choosing !== null || castRoute?.busy}
          onClick={() => {
            setPicking(false);
            void choose(d.id);
          }}
        >
          <DeviceDrawing kind={deviceKind(`${d.name} ${d.id}`)} active={selected} />
          <span className="app-device__text">
            <span>{d.name}</span>
            <span className="ta-data ta-tertiary">{d.id}</span>
          </span>
          {android && (
            <span className="ta-tertiary">
              {d.id.startsWith("usb-host:")
                ? "USB exclusive"
                : d.direct
                  ? "USB mixer available"
                  : undefined}
            </span>
          )}
          {choosing === d.id ? (
            <span className="app-device__selected" role="status">
              {d.id.startsWith("usb-host:") ? "Connecting to USB…" : "Switching…"}
            </span>
          ) : (
            selected && <span className="app-device__selected">In use</span>
          )}
        </button>
      </li>
    );
  };
  // Desktops can list a dozen outputs; grouping them by how they play keeps the choice short.
  const groups = android
    ? [{ id: "all", title: "", hint: "", devices: list?.devices ?? [] }]
    : [
        {
          id: "direct",
          title: "Direct",
          hint: "Bit-perfect when sound processing is off. Other apps can’t play through it while Tonearm uses it.",
          devices: list?.devices.filter((d) => d.direct) ?? [],
        },
        {
          id: "shared",
          title: "Shared",
          hint: "Through the system mixer, alongside other apps.",
          devices: list?.devices.filter((d) => !d.direct) ?? [],
        },
      ];
  const deviceList = list && (
    <div className="app-output__groups">
      {groups
        .filter((g) => g.devices.length)
        .map((g) =>
          g.title ? (
            <section key={g.id} className="app-output__group" aria-labelledby={`output-${g.id}`}>
              <header>
                <h3 id={`output-${g.id}`} className="ta-label">
                  {g.title} · {g.devices.length}
                </h3>
                <p className="ta-tertiary">{g.hint}</p>
              </header>
              <ul className="app-devices">{g.devices.map(row)}</ul>
            </section>
          ) : (
            <ul key={g.id} className="app-devices" aria-label="Output devices">
              {g.devices.map(row)}
            </ul>
          ),
        )}
    </div>
  );
  const androidIntro = android && (
    <p className="ta-secondary app-measure">
      Tonearm selects connected headphones and DACs automatically and remembers their playback
      settings. Choose USB exclusive for direct DAC access, or Android system output to use the
      system route until the next connection.
    </p>
  );

  const sound = list && (list.selected !== "silent" || castRoute?.target) && (
    <SoundSection
      key={list.soundKeys?.[0] ?? list.selected}
      outputId={list.soundKeys?.[0] ?? list.selected}
      fallbackId={list.soundKeys?.[1]}
      outputName={inUse?.name ?? list.selected}
      casting={Boolean(castRoute?.target)}
      dsd={dsd}
      format={format}
      compact={android || compact}
    />
  );
  const rateLimit = !android &&
    list?.maxRate !== undefined &&
    list.selected !== "silent" &&
    !castRoute?.target && (
      <SelectField
        label="Maximum sample rate for this output"
        value={String(list.maxRate)}
        options={[
          { value: "0", label: "No limit" },
          ...[44100, 48000, 88200, 96000, 176400, 192000, 352800, 384000].map((rate) => ({
            value: String(rate),
            label: `${rate / 1000} kHz`,
          })),
        ]}
        onChange={(e) => {
          const rate = Number(e.target.value);
          void outputs
            .desktopLimit(list.selected, rate)
            .then(() => outputs.list())
            .then(setList)
            .catch((err: unknown) => setError(errorText(err)));
        }}
      />
    );
  const settings = (
    <>
      {rateLimit}
      {sound}
      {android && list && list.selected !== "silent" && (
        <AndroidOutputSettings selectedId={list.selected} />
      )}
    </>
  );
  const links = (onReceivers || onConnect) && (
    <div className="app-output__links">
      {onReceivers && (
        <button type="button" className="app-device app-receivers-link" onClick={onReceivers}>
          <DeviceDrawing kind="network" />
          <span className="app-device__text">
            <span>Receivers</span>
            <span className="ta-tertiary">Chromecast and UPnP / DLNA devices</span>
          </span>
          <ChevronRight size={16} aria-hidden="true" />
        </button>
      )}
      {onConnect && (
        <button type="button" className="app-device app-connect-link" onClick={onConnect}>
          <DeviceDrawing kind="computer" />
          <span className="app-device__text">
            <span>Tonearm Connect</span>
            <span className="ta-tertiary">Your other phones and computers</span>
          </span>
          <ChevronRight size={16} aria-hidden="true" />
        </button>
      )}
    </div>
  );
  const problem = error && <Problem message={error} />;
  const playingOn = castRoute?.target
    ? `Playing on ${castRoute.target.device.name}`
    : (inUse?.name ?? "No output");
  const kind = castRoute?.target
    ? "Receiver"
    : android
      ? undefined
      : inUse && (inUse.direct ? "Direct" : "Shared");

  // The output picker opened from the player: the list, then this output's settings.
  if (onChosen) {
    return (
      <div className="app-output__stack">
        {androidIntro}
        {problem}
        {deviceList}
        {settings}
        {links}
      </div>
    );
  }

  // Phones: the output in use, with the full list a tap away.
  if (compact) {
    return (
      <div className="app-output__stack">
        {androidIntro}
        {problem}
        {list && (
          <Glass as="section" className="app-output__current" aria-label="Output in use">
            <DeviceDrawing
              kind={deviceKind(castRoute?.target?.device.name ?? inUse?.name ?? "")}
              active
            />
            <span className="app-device__text">
              <span>{playingOn}</span>
              {kind && <span className="ta-tertiary">{kind}</span>}
            </span>
            <Button size="sm" onClick={() => setPicking(true)}>
              Change
            </Button>
          </Glass>
        )}
        <Dialog
          open={picking}
          onClose={() => setPicking(false)}
          title="Choose an output"
          variant="sheet"
        >
          {picking && deviceList}
        </Dialog>
        {settings}
        {sync}
      </div>
    );
  }

  // Wide windows: every output on the left, scrolling on its own; what the one in use does
  // on the right, so a long list never pushes its settings out of sight.
  return (
    <>
      {problem}
      <div className="app-output">
        <div className="app-output__devices">{deviceList}</div>
        <div className="app-output__settings">
          {list && (
            <header className="app-output__in-use">
              <span className="ta-label">In use</span>
              <h2 className="ta-title">{playingOn}</h2>
              {kind && <p className="ta-tertiary">{kind}</p>}
            </header>
          )}
          {settings}
          {sync}
        </div>
      </div>
    </>
  );
}

/** The small cover that stands in for the number in lists from many albums. */
export function TrackCover({ track }: { track: Track }) {
  return (
    <Artwork
      src={trackArt(track, 96)}
      seed={`${track.albumArtist.name} — ${track.album.name}`}
      alt=""
      size={40}
      loading="lazy"
    />
  );
}
