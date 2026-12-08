/** Screens of the app when connected to a server. */
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { ChevronRight, Folder, Play, Search as SearchIcon, Server, Speaker } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Button,
  EmptyState,
  Glass,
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
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      onConnected(await server.connect(url, username, password));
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

// Albums ---------------------------------------------------------------------

export function AlbumsScreen({ onOpen }: { onOpen: (a: Album) => void }) {
  const { data, error } = useLoad(() => library.albums("added"), []);
  if (error) return <Problem message={error} />;
  if (!data) return null;
  return (
    <>
      <Head label="Library" title="Albums" />
      {data.items.length === 0 ? (
        <EmptyState
          title="No albums yet"
          body="Add a music folder in the server's admin page and scan it."
        />
      ) : (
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
      )}
      {data.total > data.items.length && (
        <p className="ta-secondary">
          Showing the {data.items.length} most recently added of {data.total.toLocaleString()}{" "}
          albums. Search finds the rest.
        </p>
      )}
    </>
  );
}

export function AlbumScreen({
  id,
  currentId,
  onPlay,
}: {
  id: number;
  currentId: number | null;
  onPlay: (tracks: Track[], start: number) => void;
}) {
  const { data, error } = useLoad<AlbumDetail>(() => library.album(id), [id]);
  if (error) return <Problem message={error} />;
  if (!data) return null;
  const a = data;
  const minutes = Math.round(a.durationMs / 60000);
  const length = minutes < 1 ? "under a minute" : `${minutes} min`;
  return (
    <>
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

// Folders --------------------------------------------------------------------

export function FoldersScreen({
  currentId,
  onPlay,
}: {
  currentId: number | null;
  onPlay: (tracks: Track[], start: number) => void;
}) {
  const [at, setAt] = useState<FolderRef | null>(null);
  const { data, error } = useLoad<FolderListing>(() => library.folders(at ?? undefined), [at]);
  if (error) return <Problem message={error} />;
  if (!data) return null;
  const crumbs: (FolderRef | null)[] = [null, ...data.parents];
  return (
    <>
      <Head label="Library" title={data.folder?.name ?? "Folders"}>
        <nav aria-label="Folder path" className="app-crumbs">
          <ol>
            {data.folder &&
              crumbs.map((c) => (
                <li key={c ? `${c.rootId}:${c.path}` : "top"}>
                  <button type="button" className="app-link" onClick={() => setAt(c)}>
                    {c ? c.name : "All folders"}
                  </button>
                  <ChevronRight size={14} aria-hidden="true" />
                </li>
              ))}
          </ol>
        </nav>
      </Head>
      {data.folders.length === 0 && data.tracks.length === 0 && (
        <EmptyState title="No music here" body="Nothing in this folder has been indexed yet." />
      )}
      {data.folders.length > 0 && (
        <ul className="app-folders" aria-label="Folders">
          {data.folders.map((f) => (
            <li key={`${f.rootId}:${f.path}`}>
              <button
                type="button"
                className="app-folder"
                onClick={() => setAt({ rootId: f.rootId, path: f.path, name: f.name })}
              >
                <Folder size={18} aria-hidden="true" />
                <span className="app-folder__name">{f.name}</span>
                <span className="ta-data ta-tertiary">
                  {f.trackCount.toLocaleString()} {f.trackCount === 1 ? "track" : "tracks"}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {data.tracks.length > 0 && (
        <TrackList label="Tracks in this folder">
          {trackRows(
            data.tracks,
            currentId,
            (i) => onPlay(data.tracks, i),
            (t, i) => t.trackNumber ?? i + 1,
          )}
        </TrackList>
      )}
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
