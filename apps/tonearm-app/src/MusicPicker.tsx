/** Choosing music for a mix, a request or a station cover: search, playlists and folders. */
import { useEffect, useId, useState, type ReactNode } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { Artwork, Button, Dialog, IconButton, Segmented, TextField } from "@tonearm/design";
import {
  artUrl,
  errorText,
  trackArt,
  type Album,
  type Folder,
  type FolderListing,
  type FolderRef,
  type LibraryApi,
  type SearchResults,
  type Track,
} from "./bridge";
import { usePlaylists, type PlaylistScope } from "./playlists";
import type { RadioSeed } from "./radio";

/** A search that waits for a pause in typing and drops late replies. */
export function useSearch(library: LibraryApi, query: string) {
  const [state, setState] = useState<{
    query: string;
    data: SearchResults | null;
    error: string | null;
  }>({ query: "", data: null, error: null });
  const text = query.trim();
  useEffect(() => {
    if (!text) return;
    let live = true;
    const timer = setTimeout(() => {
      library.search(text).then(
        (data) => live && setState({ query: text, data, error: null }),
        (e: unknown) => live && setState({ query: text, data: null, error: errorText(e) }),
      );
    }, 250);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [library, text]);
  const current = text && state.query === text;
  return {
    data: current ? state.data : null,
    error: current ? state.error : null,
    searching: !!text && !current,
  };
}

function Row({
  title,
  detail,
  art,
  label,
  onPick,
  picked = false,
  open,
}: {
  title: string;
  detail: string;
  art?: string | undefined;
  /** What choosing it does, e.g. "Add". */
  label: string;
  onPick: () => void;
  picked?: boolean;
  /** Folders: look inside. */
  open?: (() => void) | undefined;
}) {
  return (
    <li className="app-stations__row">
      <Artwork src={art} seed={`${detail} — ${title}`} alt="" size={40} loading="lazy" />
      <span className="app-stations__text">
        <span>{title}</span>
        <span className="ta-secondary">{detail}</span>
      </span>
      {open && (
        <IconButton label={`Open ${title}`} icon={<ChevronRight size={18} />} onClick={open} />
      )}
      <Button
        size="sm"
        disabled={picked}
        aria-label={picked ? `${title} added` : `${label} ${title}`}
        onClick={onPick}
      >
        {picked ? "Added" : label}
      </Button>
    </li>
  );
}

function Group({ title, children }: { title: string; children: ReactNode[] }) {
  const id = useId();
  if (!children.length) return null;
  return (
    <section aria-labelledby={id} className="app-picker__group">
      <h3 id={id} className="ta-label">
        {title}
      </h3>
      <ul className="app-stations__list">{children}</ul>
    </section>
  );
}

const sameSeed = (a: RadioSeed, b: RadioSeed) => JSON.stringify(a) === JSON.stringify(b);

function Folders({
  library,
  pick,
  has,
}: {
  library: LibraryApi;
  pick: (seed: RadioSeed, name: string) => void;
  has: (seed: RadioSeed) => boolean;
}) {
  const [at, setAt] = useState<FolderRef | null>(null);
  const [state, setState] = useState<{
    at: FolderRef | null;
    list: FolderListing | null;
    error: string | null;
  } | null>(null);
  useEffect(() => {
    let live = true;
    library.folders(at ?? undefined).then(
      (list) => live && setState({ at, list, error: null }),
      (e: unknown) => live && setState({ at, list: null, error: errorText(e) }),
    );
    return () => {
      live = false;
    };
  }, [library, at]);
  const shown = state?.at === at ? state : null;
  const seed = (f: Folder): RadioSeed => ({ kind: "folder", rootId: f.rootId, path: f.path });
  return (
    <div className="app-picker__results" aria-busy={!shown}>
      {at && (
        <Button
          size="sm"
          variant="ghost"
          icon={<ChevronLeft size={16} />}
          onClick={() => setAt(shown?.list?.parents.at(-1) ?? null)}
        >
          Up from {at.name || at.path}
        </Button>
      )}
      {shown?.error && <p className="app-error">{shown.error}</p>}
      {shown?.list && !shown.list.folders.length && (
        <p className="ta-secondary">No folders in here.</p>
      )}
      <Group title={at ? at.name || at.path : "Music folders"}>
        {(shown?.list?.folders ?? []).map((f) => (
          <Row
            key={`${f.rootId}/${f.path}`}
            title={f.name}
            detail={`${f.trackCount.toLocaleString()} ${f.trackCount === 1 ? "track" : "tracks"}`}
            art={artUrl(f.artworkId, 96)}
            label="Add"
            picked={has(seed(f))}
            onPick={() => pick(seed(f), f.name)}
            open={() => setAt(f)}
          />
        ))}
      </Group>
    </div>
  );
}

const TABS = [
  { value: "search", label: "Search" },
  { value: "playlists", label: "Playlists" },
  { value: "folders", label: "Folders" },
] as const;

/** Adds sources to a mix. Stays open, so several can be added in one go. */
export function SourceDialog({
  library,
  scope,
  sources,
  limit,
  onAdd,
  onClose,
}: {
  library: LibraryApi;
  scope: PlaylistScope;
  sources: RadioSeed[];
  limit: number;
  onAdd: (seed: RadioSeed, name: string) => void;
  onClose: () => void;
}) {
  const [tab, setTab] = useState<(typeof TABS)[number]["value"]>("search");
  const [query, setQuery] = useState("");
  const results = useSearch(library, query);
  const playlists = usePlaylists(scope).list ?? [];
  const full = sources.length >= limit;
  const has = (seed: RadioSeed) => sources.some((s) => sameSeed(s, seed));
  const pick = (seed: RadioSeed, name: string) => {
    if (!full && !has(seed)) onAdd(seed, name);
  };
  const { data } = results;
  const none = data && !data.tracks.length && !data.albums.length && !data.artists.length;
  return (
    <Dialog
      open
      onClose={onClose}
      title="Add music to the mix"
      className="app-picker"
      actions={
        <Button variant="primary" onClick={onClose}>
          Done
        </Button>
      }
    >
      <Segmented label="Find music by" options={TABS} value={tab} onChange={setTab} />
      {full && <p role="status">A mix can start from up to {limit} sources.</p>}
      {tab === "search" && (
        <>
          <TextField
            label="Search tracks, albums and artists"
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          <div className="app-picker__results" aria-busy={results.searching}>
            {results.error && <p className="app-error">{results.error}</p>}
            {none && <p className="ta-secondary">Nothing found for “{query.trim()}”.</p>}
            <Group title="Artists">
              {(data?.artists ?? []).slice(0, 8).map((a) => (
                <Row
                  key={a.id}
                  title={a.name}
                  detail="Artist"
                  art={artUrl(a.artworkId, 96)}
                  label="Add"
                  picked={has({ kind: "artist", id: a.id })}
                  onPick={() => pick({ kind: "artist", id: a.id }, a.name)}
                />
              ))}
            </Group>
            <Group title="Albums">
              {(data?.albums ?? []).slice(0, 12).map((a) => (
                <Row
                  key={a.id}
                  title={a.title}
                  detail={a.artist.name}
                  art={artUrl(a.artwork?.id, 96)}
                  label="Add"
                  picked={has({ kind: "album", id: a.id })}
                  onPick={() => pick({ kind: "album", id: a.id }, a.title)}
                />
              ))}
            </Group>
            <Group title="Tracks">
              {(data?.tracks ?? [])
                .filter((t) => !t.provider)
                .slice(0, 20)
                .map((t) => (
                  <Row
                    key={t.id}
                    title={t.title}
                    detail={t.artist.name}
                    art={trackArt(t, 96)}
                    label="Add"
                    picked={has({ kind: "track", id: t.id })}
                    onPick={() => pick({ kind: "track", id: t.id }, t.title)}
                  />
                ))}
            </Group>
          </div>
        </>
      )}
      {tab === "playlists" && (
        <div className="app-picker__results">
          {!playlists.length && <p className="ta-secondary">No playlists in this library.</p>}
          <Group title="Playlists">
            {playlists.map((p) => (
              <Row
                key={p.id}
                title={p.name}
                detail={`${p.trackCount.toLocaleString()} ${p.trackCount === 1 ? "track" : "tracks"}`}
                art={artUrl(p.artworkIds[0], 96)}
                label="Add"
                picked={has({ kind: "playlist", id: p.id })}
                onPick={() => pick({ kind: "playlist", id: p.id }, p.name)}
              />
            ))}
          </Group>
        </div>
      )}
      {tab === "folders" && <Folders library={library} pick={pick} has={has} />}
    </Dialog>
  );
}

/** Picks one track or album by searching, e.g. for a request or a station's cover. */
export function SearchDialog({
  kind,
  title,
  note,
  library,
  label,
  error,
  busy = false,
  onTrack,
  onAlbum,
  onClose,
}: {
  kind: "track" | "album";
  title: string;
  note?: string;
  library: LibraryApi;
  label: string;
  error?: string | null;
  busy?: boolean;
  onTrack?: (track: Track) => void;
  onAlbum?: (album: Album) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const { data, error: failed, searching } = useSearch(library, query);
  const tracks =
    kind === "track" ? (data?.tracks ?? []).filter((t) => t.id > 0 && !t.provider) : [];
  const albums = kind === "album" ? (data?.albums ?? []).filter((a) => a.artwork) : [];
  return (
    <Dialog
      open
      onClose={onClose}
      title={title}
      className="app-picker"
      actions={<Button onClick={onClose}>Close</Button>}
    >
      {note && <p className="ta-secondary">{note}</p>}
      <TextField
        label={kind === "track" ? "Search tracks" : "Search albums"}
        type="search"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      {(error ?? failed) && (
        <p className="app-error" role="alert">
          {error ?? failed}
        </p>
      )}
      <div className="app-picker__results" aria-busy={searching || busy}>
        {data && !tracks.length && !albums.length && (
          <p className="ta-secondary">Nothing found for “{query.trim()}”.</p>
        )}
        <ul className="app-stations__list" aria-label="Results">
          {tracks.slice(0, 30).map((t) => (
            <Row
              key={t.id}
              title={t.title}
              detail={`${t.artist.name} · ${t.album.name}`}
              art={trackArt(t, 96)}
              label={label}
              onPick={() => !busy && onTrack?.(t)}
            />
          ))}
          {albums.slice(0, 30).map((a) => (
            <Row
              key={a.id}
              title={a.title}
              detail={a.artist.name}
              art={artUrl(a.artwork?.id, 96)}
              label={label}
              onPick={() => onAlbum?.(a)}
            />
          ))}
        </ul>
      </div>
    </Dialog>
  );
}
