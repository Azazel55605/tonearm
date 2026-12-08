/** Screens of the app when connected to a server. */
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import {
  ArrowLeft,
  ChevronRight,
  Folder,
  LayoutGrid,
  List,
  Play,
  Search as SearchIcon,
  Server,
  Speaker,
} from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Button,
  EmptyState,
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
  type AlbumDetail,
  type Artist,
  type ArtistDetail,
  type Folder as FolderEntry,
  type FolderListing,
  type FolderRef,
  type OutputDevice,
  type SearchResults,
  type ServerInfo,
  type Track,
} from "./bridge";

/** Loads data for a screen; `null` while loading. */
function useLoad<T>(load: () => Promise<T>, deps: unknown[]) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    load().then(
      (d) => {
        if (!live) return;
        setData(d);
        setError(null);
      },
      (e: unknown) => {
        if (live) setError(errorText(e));
      },
    );
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
  return { data, error };
}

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
) {
  return tracks.map((t, i) => (
    <TrackRow
      key={`${t.id}`}
      index={numbered(t, i)}
      title={t.title}
      artist={t.artist.name}
      durationSec={t.durationMs / 1000}
      format={formatBadge(t.format)}
      current={t.id === currentId}
      onPlay={() => onPlay(i)}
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
          <label className="app-check">
            <input
              type="checkbox"
              checked={skipCheck}
              onChange={(e) => setSkipCheck(e.target.checked)}
            />
            <span>
              <span>Accept a self-signed certificate</span>
              <span className="ta-tertiary app-check__hint">
                For HTTPS servers with a certificate you made yourself. The connection stays
                encrypted, but the app can&apos;t confirm it reaches your server.
              </span>
            </span>
          </label>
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
}

export function LibraryScreen({
  view,
  onView,
  folders,
  onFolders,
  onOpenAlbum,
  onOpenArtist,
  ...play
}: PlayProps & {
  view: LibraryView;
  onView: (v: LibraryView) => void;
  folders: FolderPlace;
  onFolders: (f: FolderPlace) => void;
  onOpenAlbum: (a: Album) => void;
  onOpenArtist: (a: Artist) => void;
}) {
  return (
    <>
      <Head label="Server" title="Library" />
      <Tabs<LibraryView>
        label="Browse by"
        className="app-library-tabs"
        value={view}
        onChange={onView}
        tabs={[
          { id: "albums", label: "Albums", content: <AlbumsView onOpen={onOpenAlbum} /> },
          { id: "artists", label: "Artists", content: <ArtistsView onOpen={onOpenArtist} /> },
          {
            id: "folders",
            label: "Folders",
            content: <FoldersView place={folders} onPlace={onFolders} {...play} />,
          },
        ]}
      />
    </>
  );
}

function AlbumsView({ onOpen }: { onOpen: (a: Album) => void }) {
  const { data, error } = useLoad(() => library.albums("added"), []);
  if (error) return <Problem message={error} />;
  if (!data) return null;
  if (data.items.length === 0) {
    return (
      <EmptyState
        title="No albums yet"
        body="Add a music folder in the server's admin page and scan it."
      />
    );
  }
  return (
    <>
      <AlbumGrid label="Albums">
        {data.items.map((a) => (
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
      {data.total > data.items.length && (
        <p className="ta-secondary">
          Showing the {data.items.length} most recently added of {data.total.toLocaleString()}{" "}
          albums. Search finds the rest.
        </p>
      )}
    </>
  );
}

function plural(n: number, one: string, many: string) {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}

function ArtistsView({ onOpen }: { onOpen: (a: Artist) => void }) {
  const { data, error } = useLoad(() => library.artists(), []);
  if (error) return <Problem message={error} />;
  if (!data) return null;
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
export function ArtistScreen({
  id,
  onOpenAlbum,
  onBack,
}: {
  id: number;
  onOpenAlbum: (a: Album) => void;
  onBack: () => void;
}) {
  const { data, error } = useLoad<ArtistDetail>(() => library.artist(id), [id]);
  if (error) return <Problem message={error} />;
  if (!data) return null;
  return (
    <>
      <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={onBack} className="app-back">
        Back
      </Button>
      <Head label="Artist" title={data.name}>
        <p className="ta-secondary">
          {plural(data.albumCount, "album", "albums")} ·{" "}
          {plural(data.trackCount, "track", "tracks")}
        </p>
      </Head>
      <AlbumGrid label={`Albums by ${data.name}`}>
        {data.albums.map((a) => (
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
}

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

function FoldersView({
  place,
  onPlace,
  currentId,
  onPlay,
}: PlayProps & { place: FolderPlace; onPlace: (p: FolderPlace) => void }) {
  const { data, error } = useLoad<FolderListing>(
    () => library.folders(place.at ?? undefined),
    [place.at?.rootId, place.at?.path],
  );
  const go = (at: FolderRef | null) => onPlace({ ...place, at });
  if (error) return <Problem message={error} />;
  if (!data) return null;

  const crumbs: (FolderRef | null)[] = [null, ...data.parents];
  const tracks = orderTracks(data.tracks, place.order);
  const open = (f: FolderEntry) => go({ rootId: f.rootId, path: f.path, name: f.name });

  return (
    <div className="app-folders-view">
      <div className="app-toolbar">
        <nav aria-label="Folder path" className="app-crumbs">
          <ol>
            {data.folder &&
              crumbs.map((c) => (
                <li key={c ? `${c.rootId}:${c.path}` : "top"}>
                  <button type="button" className="app-link" onClick={() => go(c)}>
                    {c ? c.name : "All folders"}
                  </button>
                  <ChevronRight size={14} aria-hidden="true" />
                </li>
              ))}
            <li aria-current="page" className="app-crumbs__here">
              {data.folder?.name ?? "All folders"}
            </li>
          </ol>
        </nav>
        <div className="app-toolbar__tools">
          {tracks.length > 1 && (
            <SelectField
              label="Order tracks by"
              className="app-order"
              value={place.order}
              onChange={(e) => onPlace({ ...place, order: e.target.value as TrackOrder })}
              options={[
                { value: "number", label: "Track number" },
                { value: "title", label: "Title" },
                { value: "file", label: "File name" },
              ]}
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
                <button type="button" className="app-folder" onClick={() => open(f)}>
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
          <TrackList label="Tracks in this folder">
            {trackRows(
              tracks,
              currentId,
              (i) => onPlay(tracks, i),
              (t, i) => (place.order === "number" ? (t.trackNumber ?? i + 1) : i + 1),
            )}
          </TrackList>
        </section>
      )}
    </div>
  );
}

export function AlbumScreen({
  id,
  currentId,
  onPlay,
  onBack,
}: PlayProps & { id: number; onBack: () => void }) {
  const { data, error } = useLoad<AlbumDetail>(() => library.album(id), [id]);
  if (error) return <Problem message={error} />;
  if (!data) return null;
  const a = data;
  const minutes = Math.round(a.durationMs / 60000);
  const length = minutes < 1 ? "under a minute" : `${minutes} min`;
  return (
    <>
      <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={onBack} className="app-back">
        Back
      </Button>
      <header className="app-album">
        {a.artwork ? (
          <img className="app-album__art" src={artUrl(a.artwork.id, 512)} alt="" />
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
              onClick={() => onPlay(data.tracks, 0)}
              disabled={data.tracks.length === 0}
            >
              Play album
            </Button>
          </div>
        </div>
      </header>
      <TrackList label={`Tracks on ${a.title}`}>
        {trackRows(
          data.tracks,
          currentId,
          (i) => onPlay(data.tracks, i),
          (t, i) => t.trackNumber ?? i + 1,
        )}
      </TrackList>
    </>
  );
}

// Search ---------------------------------------------------------------------

export function SearchScreen({
  currentId,
  onPlay,
  onOpenAlbum,
}: {
  currentId: number | null;
  onPlay: (tracks: Track[], start: number) => void;
  onOpenAlbum: (a: Album) => void;
}) {
  const [q, setQ] = useState("");
  const [results, setResults] = useState<SearchResults | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const query = q.trim();
    if (!query) return;
    let live = true;
    const t = setTimeout(() => {
      library.search(query).then(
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
  }, [q]);

  const shown = q.trim() ? results : null;
  return (
    <>
      <Head label="Library" title="Search" />
      <TextField
        label="Search"
        placeholder="Artists, albums and tracks"
        value={q}
        onChange={(e) => setQ(e.target.value)}
        autoFocus
      />
      {error && <Problem message={error} />}
      {shown && shown.albums.length + shown.tracks.length === 0 && (
        <EmptyState
          icon={<SearchIcon size={22} />}
          title="Nothing found"
          body="Try fewer words, or part of a name."
        />
      )}
      {shown && shown.albums.length > 0 && (
        <section className="app-section" aria-label="Albums">
          <h2 className="ta-title">Albums</h2>
          <AlbumGrid label="Albums found">
            {shown.albums.map((a) => (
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
      {shown && shown.tracks.length > 0 && (
        <section className="app-section" aria-label="Tracks">
          <h2 className="ta-title">Tracks</h2>
          <TrackList label="Tracks found">
            {trackRows(
              shown.tracks,
              currentId,
              (i) => onPlay(shown.tracks, i),
              (_, i) => i + 1,
            )}
          </TrackList>
        </section>
      )}
    </>
  );
}

// Devices --------------------------------------------------------------------

export function DevicesScreen() {
  const [list, setList] = useState<{ devices: OutputDevice[]; selected: string } | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    outputs.list().then(setList, (e: unknown) => setError(errorText(e)));
  }, []);

  const choose = async (id: string) => {
    try {
      await outputs.select(id);
      setList((l) => (l ? { ...l, selected: id } : l));
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <>
      <Head label="Playback" title="Output device" />
      <p className="ta-secondary app-measure">
        Devices marked <strong>Direct</strong> get the audio untouched and bit-perfect, but other
        apps can&apos;t play sound through them while Tonearm uses them. Shared devices go through
        the system mixer. Changing the device stops playback.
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
