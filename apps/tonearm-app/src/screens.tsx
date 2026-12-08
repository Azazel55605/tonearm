/** Screens of the app when connected to a server. */
import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import {
  ArrowLeft,
  ChevronRight,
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
  Server,
  Speaker,
} from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Artwork,
  Button,
  Checkbox,
  EmptyState,
  Dialog,
  Glass,
  IconButton,
  SelectField,
  Tabs,
  TextField,
  TrackList,
  TrackRow,
} from "@tonearm/design";
import {
  artUrl,
  errorText,
  formatBadge,
  library,
  outputs,
  server,
  type Album,
  type Artist,
  type Folder as FolderEntry,
  type FolderListing,
  type FolderRef,
  type OutputDevice,
  type SearchResults,
  type ServerInfo,
  type Track,
} from "./bridge";

import { folderKey, useLibraryData } from "./useLibraryData";

function Problem({ message }: { message: string }) {
  return (
    <p className="app-error" role="alert">
      {message}
    </p>
  );
}

function Head({ label, title, children }: { label?: string; title: string; children?: ReactNode }) {
  return (
    <header className="app-head">
      {label && <span className="ta-label">{label}</span>}
      <h1 className="ta-headline">{title}</h1>
      {children}
    </header>
  );
}

function trackRows(
  tracks: Track[],
  currentId: number | null,
  onPlay: (index: number) => void,
  numbered: (t: Track, i: number) => number,
  onQueue?: PlayProps["onQueue"],
  tiles = false,
) {
  return tracks.map((t, i) => (
    <TrackRow
      key={`${t.id}`}
      artwork={
        tiles && (
          <Artwork
            className="app-track-cover"
            src={artUrl(t.artworkId, 192)}
            seed={`${t.albumArtist.name} — ${t.album.name}`}
            alt=""
          />
        )
      }
      index={numbered(t, i)}
      title={t.title}
      artist={t.artist.name}
      durationSec={t.durationMs / 1000}
      format={formatBadge(t.format)}
      current={t.id === currentId}
      onPlay={() => onPlay(i)}
      trailing={
        onQueue && (
          <span className="app-row-actions">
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
        )
      }
    />
  ));
}

// Connect --------------------------------------------------------------------

export function Connect({ onConnected }: { onConnected: (s: ServerInfo) => void }) {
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
        <span className="app-wordmark">Tonearm</span>
        <h1 id="connect-title" className="ta-title">
          Connect to your server
        </h1>
        <p className="ta-secondary">
          The address is shown in the server&apos;s admin page, for example nas.local:8350.
        </p>
        <form className="app-form" onSubmit={(e) => void submit(e)}>
          <TextField
            label="Server address"
            placeholder="nas.local:8350"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            autoComplete="url"
            required
          />
          <TextField
            label="Username"
            value={username}
            onChange={(e) => setUsername(e.target.value)}
            autoComplete="username"
            required
          />
          <TextField
            label="Password"
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            autoComplete="current-password"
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
            disabled={busy || !url.trim() || !username.trim() || !password}
          >
            {busy ? "Connecting…" : "Connect"}
          </Button>
        </form>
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
}) {
  const compact = !!mobileTools;
  const searchOpen = !mobileTools || mobileTools.open === "search";
  const filtersOpen = mobileTools?.open === "filters";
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
  const searchField = useRef<HTMLDivElement>(null);
  const page = useRef<HTMLDivElement>(null);
  const scrollPositions = useRef(new Map<string, number>());
  const location = view === "folders" ? folderKey(folders.at) : view;
  const searching = !!query.trim();
  useLayoutEffect(() => {
    const scroll = page.current?.closest<HTMLElement>(".app-scroll");
    if (!scroll || !compact || searching) return;
    scroll.scrollTop = scrollPositions.current.get(location) ?? 0;
    const save = () => scrollPositions.current.set(location, scroll.scrollTop);
    scroll.addEventListener("scroll", save, { passive: true });
    return () => scroll.removeEventListener("scroll", save);
  }, [compact, location, searching]);
  useLayoutEffect(() => {
    if (compact && searchOpen)
      searchField.current?.querySelector("input")?.focus({ preventScroll: true });
  }, [compact, searchOpen]);
  const search = (
    <TextField
      label="Search the library"
      type="search"
      className="app-library-search"
      placeholder="Artists, albums and tracks"
      value={query}
      onChange={(e) => onQuery(e.target.value)}
    />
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
        />
      ),
    },
    { id: "artists" as const, label: "Artists", content: <ArtistsView onOpen={onOpenArtist} /> },
    {
      id: "folders" as const,
      label: "Folders",
      content: (
        <FoldersView place={folders} onPlace={onFolders} mobileTools={mobileTools} {...play} />
      ),
    },
  ];
  const selected = tabs.find((t) => t.id === view) ?? tabs[0];
  return (
    <>
      <div className="app-library-head">
        {mobileTools ? (
          <>
            <Head title={query.trim() ? "Search" : (selected?.label ?? "Albums")} />
            <div className="app-library-actions">
              <IconButton
                label="Library filters"
                icon={<SlidersHorizontal size={20} />}
                aria-expanded={filtersOpen}
                onClick={() => mobileTools.select(filtersOpen ? null : "filters")}
              />
              <IconButton
                label={searchOpen ? "Close search" : "Search the library"}
                icon={searchOpen ? <X size={20} /> : <SearchIcon size={20} />}
                aria-expanded={searchOpen}
                onClick={() => mobileTools.select(searchOpen ? null : "search")}
              />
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
            <div
              className="app-tool-reveal"
              data-open={filtersOpen}
              inert={!filtersOpen}
              aria-hidden={!filtersOpen}
            >
              <div>
                <Glass
                  level="thin"
                  className="app-filter-panel"
                  as="section"
                  aria-label="Library filters"
                  data-no-swipe=""
                >
                  <div className="app-filter-options" role="group" aria-label="Browse by">
                    {tabs.map((t) => (
                      <Button
                        key={t.id}
                        size="sm"
                        variant="ghost"
                        aria-pressed={t.id === view}
                        onClick={() => onView(t.id)}
                      >
                        {t.label}
                      </Button>
                    ))}
                  </div>
                  {view === "albums" && (
                    <div className="app-filter-setting">
                      <span className="ta-label" id="app-album-sort">
                        Sort by
                      </span>
                      <div
                        className="app-filter-options"
                        role="group"
                        aria-labelledby="app-album-sort"
                      >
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
                </Glass>
              </div>
            </div>
          </>
        ) : (
          <>
            <Head label="Server" title="Library" />
            {search}
          </>
        )}
      </div>
      {query.trim() ? (
        <SearchResults
          query={query}
          onOpenAlbum={onOpenAlbum}
          onOpenArtist={onOpenArtist}
          {...play}
        />
      ) : mobileTools ? (
        <div className="app-browse-page" key={location} ref={page}>
          {selected?.content}
        </div>
      ) : (
        <Tabs<LibraryView>
          label="Browse by"
          className="app-library-tabs"
          value={view}
          onChange={onView}
          tabs={tabs}
        />
      )}
    </>
  );
});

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

/** Albums loaded a page at a time as the end of the grid comes into view. */
function AlbumPages({
  sort,
  onSort,
  onOpen,
  filtersOpen,
}: {
  sort: AlbumSort;
  filtersOpen: boolean;
  onSort: (s: AlbumSort) => void;
  onOpen: (a: Album) => void;
}) {
  const { data: first, error: firstError } = useLibraryData(`albums/${sort}`, () =>
    library.albums(sort, 0, PAGE),
  );
  const [extra, setExtra] = useState<Album[]>([]);
  const albums = first ? (extra.length ? [...first.items, ...extra] : first.items) : [];
  const total = first?.total ?? null;
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const sentinel = useRef<HTMLDivElement>(null);

  const pending = useRef(false);
  const loadMore = useCallback(() => {
    if (pending.current) return;
    pending.current = true;
    setLoading(true);
    library
      .albums(sort, albums.length, PAGE)
      .then(
        (page) => setExtra((items) => [...items, ...page.items]),
        (e: unknown) => setError(errorText(e)),
      )
      .finally(() => {
        pending.current = false;
        setLoading(false);
      });
  }, [sort, albums.length]);
  const more = total !== null && albums.length < total;
  useEffect(() => {
    const el = sentinel.current;
    if (!el || !more || loading || typeof IntersectionObserver === "undefined") return;
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) loadMore();
      },
      { rootMargin: "800px" },
    );
    io.observe(el);
    return () => io.disconnect();
  }, [more, loading, loadMore]);

  const problem = error ?? firstError;
  if (problem) return <Problem message={problem} />;
  if (!first)
    return (
      <p role="status" className="ta-secondary">
        Loading albums…
      </p>
    );
  if (total === 0) {
    return (
      <EmptyState
        title="No albums yet"
        body="Add a music folder in the server's admin page and scan it."
      />
    );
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
      <AlbumGrid label="Albums">
        {albums.map((a) => (
          <AlbumCard
            key={a.id}
            title={a.title}
            artist={a.artist.name}
            artUrl={artUrl(a.artwork?.id, 384)}
            badge={formatBadge(a.format)}
            onOpen={() => onOpen(a)}
          />
        ))}
      </AlbumGrid>
      {more && (
        <div ref={sentinel} className="app-more">
          <Button variant="ghost" disabled={loading} onClick={loadMore}>
            {loading ? "Loading…" : `Show more (${(total - albums.length).toLocaleString()} left)`}
          </Button>
        </div>
      )}
    </>
  );
}

function plural(n: number, one: string, many: string) {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}

function ArtistsView({ onOpen }: { onOpen: (a: Artist) => void }) {
  const { data, error } = useLibraryData("artists", () => library.artists());
  if (error) return <Problem message={error} />;
  if (!data)
    return (
      <p role="status" className="ta-secondary">
        Loading artists…
      </p>
    );
  if (data.items.length === 0) {
    return <EmptyState title="No artists yet" body="Scan a music folder on the server first." />;
  }
  return (
    <AlbumGrid label="Artists">
      {data.items.map((a) => (
        <AlbumCard
          key={a.id}
          title={a.name}
          artist={plural(a.albumCount, "album", "albums")}
          artUrl={artUrl(a.artworkId, 384)}
          onOpen={() => onOpen(a)}
        />
      ))}
    </AlbumGrid>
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
  const { data, error } = useLibraryData(`artist/${artist.id}`, () => library.artist(artist.id));
  const summary = data ?? artist;
  return (
    <>
      <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={onBack} className="app-back">
        Back
      </Button>
      <Head label="Artist" title={summary.name}>
        <p className="ta-secondary">
          {plural(summary.albumCount, "album", "albums")} ·{" "}
          {plural(summary.trackCount, "track", "tracks")}
        </p>
      </Head>
      {error && <Problem message={error} />}
      {!data && !error && (
        <p role="status" className="ta-secondary">
          Loading albums…
        </p>
      )}
      <AlbumGrid label={`Albums by ${summary.name}`}>
        {data?.albums.map((a) => (
          <AlbumCard
            key={a.id}
            title={a.title}
            artist={a.year ? String(a.year) : a.artist.name}
            artUrl={artUrl(a.artwork?.id, 384)}
            badge={formatBadge(a.format)}
            onOpen={() => onOpenAlbum(a)}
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
  data,
  go,
  mobile,
}: {
  data: FolderListing;
  go: (f: FolderRef | null) => void;
  mobile: boolean;
}) {
  const nav = useRef<HTMLElement>(null);
  const [pathOpen, setPathOpen] = useState(false);
  useLayoutEffect(() => {
    if (mobile && nav.current) nav.current.scrollLeft = nav.current.scrollWidth;
  }, [mobile, data.folder?.rootId, data.folder?.path]);
  if (mobile) {
    const parents = data.parents;
    const current = data.folder?.name ?? "All folders";
    return (
      <>
        <nav ref={nav} aria-label="Folder path" className="app-crumbs" data-no-swipe="">
          <ol>
            {data.folder && (
              <li>
                <button
                  type="button"
                  className="app-crumb-icon"
                  aria-label="All folders"
                  onClick={() => go(null)}
                >
                  <Folder size={17} />
                </button>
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
              </li>
            )}
            {parents.slice(-1).map((parent) => (
              <li key={parent.path}>
                <button type="button" className="app-link" onClick={() => go(parent)}>
                  {parent.name}
                </button>
                <ChevronRight size={14} aria-hidden="true" />
              </li>
            ))}
            <li aria-current="page" className="app-crumbs__here" title={current}>
              {!data.folder && <Folder size={16} />}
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
    <nav ref={nav} aria-label="Folder path" className="app-crumbs" data-no-swipe="">
      <ol>
        {data.folder &&
          [null, ...data.parents].map((c) => (
            <li key={c ? `${c.rootId}:${c.path}` : "top"}>
              <button
                type="button"
                className="app-link"
                onClick={() => go(c)}
                title={c?.name ?? "All folders"}
              >
                {c?.name ?? "All folders"}
              </button>
              <ChevronRight size={14} aria-hidden="true" />
            </li>
          ))}
        <li aria-current="page" className="app-crumbs__here">
          {data.folder?.name ?? "All folders"}
        </li>
      </ol>
    </nav>
  );
}

function FoldersView({
  place,
  onPlace,
  currentId,
  onPlay,
  onQueue,
  mobileTools,
}: PlayProps & {
  place: FolderPlace;
  onPlace: (p: FolderPlace) => void;
  mobileTools?: MobileLibraryTools | undefined;
}) {
  const { data, error } = useLibraryData(folderKey(place.at), () =>
    library.folders(place.at ?? undefined),
  );
  const go = (at: FolderRef | null) => onPlace({ ...place, at });
  if (error) return <Problem message={error} />;
  if (!data)
    return (
      <div>
        <Head title={place.at?.name ?? "All folders"} />
        <p role="status" className="ta-secondary">
          Loading folder…
        </p>
      </div>
    );

  const tracks = orderTracks(data.tracks, place.order);
  const trackTiles = !!mobileTools && place.layout === "tiles";
  const open = (f: FolderEntry) => go({ rootId: f.rootId, path: f.path, name: f.name });

  return (
    <div className="app-folders-view">
      <div className="app-toolbar">
        <FolderPath data={data} go={go} mobile={!!mobileTools} />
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

      {data.folders.length === 0 && tracks.length === 0 && (
        <EmptyState title="No music here" body="Nothing in this folder has been indexed yet." />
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
              />
            ))}
          </AlbumGrid>
        ) : (
          <ul className="app-folders" aria-label="Folders">
            {data.folders.map((f) => (
              <li key={`${f.rootId}:${f.path}`}>
                <button
                  type="button"
                  className="app-folder"
                  data-browse-link=""
                  onClick={() => open(f)}
                >
                  {f.artworkId != null ? (
                    <img className="app-folder__art" src={artUrl(f.artworkId, 96)} alt="" />
                  ) : (
                    <span className="app-folder__art app-folder__art--empty" aria-hidden="true">
                      <Folder size={18} />
                    </span>
                  )}
                  <span className="app-folder__name">{f.name}</span>
                  <span className="ta-data ta-tertiary">{tracksLabel(f.trackCount)}</span>
                </button>
              </li>
            ))}
          </ul>
        ))}

      {tracks.length > 0 && (
        <section className="app-section" aria-label="Tracks in this folder">
          {data.folder && (
            <header className="app-album app-album--folder">
              {data.folder.artworkId != null ? (
                <img className="app-album__art" src={artUrl(data.folder.artworkId, 384)} alt="" />
              ) : (
                <div className="app-album__art" aria-hidden="true" />
              )}
              <div className="app-album__text">
                <span className="ta-label">Folder</span>
                <h2 className="ta-headline">{data.folder.name}</h2>
                <p className="ta-secondary">
                  {tracksLabel(tracks.length)} · {lengthLabel(tracks)}
                </p>
                <div>
                  <Button
                    variant="primary"
                    icon={<Play size={16} />}
                    onClick={() => onPlay(tracks, 0)}
                  >
                    Play folder
                  </Button>
                </div>
              </div>
            </header>
          )}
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
            )}
          </TrackList>
        </section>
      )}
    </div>
  );
}

export const AlbumScreen = memo(function AlbumScreen({
  album,
  mobile,
  currentId,
  onPlay,
  onQueue,
  onBack,
}: PlayProps & { album: Album; mobile: boolean; onBack: () => void }) {
  const { data, error } = useLibraryData(`album/${album.id}`, () => library.album(album.id));
  const a = data ?? album;
  const tracks = data?.tracks ?? [];
  const minutes = Math.round(a.durationMs / 60000);
  const length = minutes < 1 ? "under a minute" : `${minutes} min`;
  return (
    <>
      <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={onBack} className="app-back">
        Back
      </Button>
      <header className="app-album">
        {a.artwork ? (
          <img className="app-album__art" src={artUrl(a.artwork.id, mobile ? 384 : 512)} alt="" />
        ) : (
          <div className="app-album__art" aria-hidden="true" />
        )}
        <div className="app-album__text">
          <span className="ta-label">Album</span>
          <h1 className="ta-headline">{a.title}</h1>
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
            {onQueue && (
              <Button
                variant="ghost"
                icon={<ListPlus size={16} />}
                onClick={() => onQueue(tracks, "end")}
                disabled={tracks.length === 0}
              >
                Add to queue
              </Button>
            )}
          </div>
        </div>
      </header>
      {error && <Problem message={error} />}
      {!data && !error && (
        <p role="status" className="ta-secondary">
          Loading tracks…
        </p>
      )}
      <TrackList label={`Tracks on ${a.title}`}>
        {trackRows(
          tracks,
          currentId,
          (i) => onPlay(tracks, i),
          (t, i) => t.trackNumber ?? i + 1,
          onQueue,
        )}
      </TrackList>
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
  const [results, setResults] = useState<SearchResults | null>(null);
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
  }, [query]);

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
            )}
          </TrackList>
        </section>
      )}
    </div>
  );
}

// Devices --------------------------------------------------------------------

export function DevicesScreen({ android = false }: { android?: boolean }) {
  return (
    <>
      <Head label="Playback" title="Output device" />
      <OutputList android={android} />
    </>
  );
}

/** The output devices to choose from; `onChosen` runs after a switch. */
export function OutputList({
  onChosen,
  android = false,
}: {
  onChosen?: (id: string) => void;
  android?: boolean;
}) {
  const [list, setList] = useState<{ devices: OutputDevice[]; selected: string } | null>(null);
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
    const listener = android ? outputs.onAndroidChange(refresh) : null;
    refresh();
    return () => {
      active = false;
      void listener?.then((off) => off());
    };
  }, [android]);

  const choose = async (id: string) => {
    try {
      await outputs.select(id);
      setList((l) => (l ? { ...l, selected: id } : l));
      onChosen?.(id);
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <>
      <p className="ta-secondary app-measure">
        {android ? (
          "System output follows your phone’s audio route. Select a connected USB DAC to request bit-perfect playback on Android 14 or later. Signal path shows the mode used for each track."
        ) : (
          <>
            Devices marked <strong>Direct</strong> get the audio untouched and bit-perfect, but
            other apps can&apos;t play sound through them while Tonearm uses them. Shared devices go
            through the system mixer. Playback carries on where it was on the new device.
          </>
        )}
      </p>
      {error && <Problem message={error} />}
      {list && (
        <ul className="app-devices" aria-label="Output devices">
          {list.devices.map((d) => {
            const selected = d.id === list.selected;
            return (
              <li key={d.id}>
                <button
                  type="button"
                  className="app-device"
                  aria-pressed={selected}
                  onClick={() => void choose(d.id)}
                >
                  <Speaker size={18} aria-hidden="true" />
                  <span className="app-device__text">
                    <span>{d.name}</span>
                    <span className="ta-data ta-tertiary">{d.id}</span>
                  </span>
                  <span className="ta-tertiary">{d.direct ? "Direct" : "Shared"}</span>
                  {selected && <span className="app-device__selected">In use</span>}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </>
  );
}
