import { useCallback, useEffect, useState, type ReactNode } from "react";
import { FolderClosed, HardDrive, Music, Play, Shuffle, Search as SearchIcon } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Artwork,
  Breadcrumbs,
  Button,
  EmptyState,
  MenuButton,
  Segmented,
  SelectField,
  TextField,
} from "@tonearm/design";
import type { Album, Artist } from "../client";
import { useApp, useCompact } from "./app";
import { useData, usePages } from "./data";
import { useCollection } from "./Menu";
import { BackButton, Head, Loading, More, Problem, TrackRows } from "./parts";
import { count, formatBadge, length } from "./text";

const sections = [
  { value: "albums", label: "Albums" },
  { value: "artists", label: "Artists" },
  { value: "tracks", label: "Tracks" },
  { value: "folders", label: "Folders" },
  { value: "explore", label: "Explore" },
] as const;
type Section = (typeof sections)[number]["value"];

export function LibraryHead({
  section,
  total,
  tools,
}: {
  section: Section;
  total?: string | undefined;
  tools?: ReactNode;
}) {
  const { nav } = useApp();
  const compact = useCompact();
  const title = sections.find((s) => s.value === section)?.label ?? "Library";
  return (
    <>
      <Head title={compact ? "Library" : title} tools={!compact && tools}>
        {total && <p className="ta-secondary">{total}</p>}
      </Head>
      {compact && (
        <div className="player-sections">
          <Segmented
            label="Library section"
            options={sections}
            value={section}
            onChange={(page) => nav.go(page === "explore" ? { page, view: "map" } : { page })}
          />
          {tools}
        </div>
      )}
    </>
  );
}

function NoMusic() {
  return (
    <EmptyState
      icon={<Music size={24} />}
      title="No music yet"
      body="Music appears here once an admin adds a folder and scans it."
    />
  );
}

export function AlbumCards({
  albums,
  label,
  years,
}: {
  albums: Album[];
  label: string;
  /** Under one artist, the year says more than the name. */
  years?: boolean;
}) {
  const { nav, player, openMenu } = useApp();
  return (
    <AlbumGrid label={label}>
      {albums.map((a) => (
        <AlbumCard
          key={a.id}
          title={a.title}
          artist={years && a.year ? String(a.year) : a.artist.name}
          artUrl={player.api.art(a.artwork?.id, 512)}
          badge={formatBadge(a.format)}
          onOpen={() => nav.go({ page: "album", id: a.id })}
          onMenu={(at) => openMenu({ kind: "album", album: a }, at)}
        />
      ))}
    </AlbumGrid>
  );
}

export function ArtistCards({ artists, label }: { artists: Artist[]; label: string }) {
  const { nav, player, openMenu } = useApp();
  return (
    <AlbumGrid label={label}>
      {artists.map((a) => (
        <AlbumCard
          key={a.id}
          title={a.name}
          artist={a.albumCount ? count(a.albumCount, "album") : count(a.trackCount, "track")}
          artUrl={player.api.art(a.artworkId, 512)}
          onOpen={() => nav.go({ page: "artist", id: a.id })}
          onMenu={(at) => openMenu({ kind: "artist", artist: a }, at)}
        />
      ))}
    </AlbumGrid>
  );
}

const orders = [
  { value: "artist", label: "Artist" },
  { value: "title", label: "Title" },
  { value: "year", label: "Year" },
  { value: "added", label: "Recently added" },
] as const;
type Order = (typeof orders)[number]["value"];
const ORDER_KEY = "tonearm.player.albums";

function savedOrder(): Order {
  try {
    const saved = localStorage.getItem(ORDER_KEY);
    return orders.find((o) => o.value === saved)?.value ?? "artist";
  } catch {
    return "artist";
  }
}

export function Albums() {
  const { player } = useApp();
  const [sort, setSort] = useState(savedOrder);
  const fetch = useCallback(
    (page: { offset: number; limit: number }) => player.api.library.albums({ ...page, sort }),
    [player, sort],
  );
  const { data, error, moreError, done, next, reload } = usePages(`albums/${sort}`, fetch);
  return (
    <>
      <LibraryHead
        section="albums"
        total={data && count(data.total, "album")}
        tools={
          <SelectField
            label="Order"
            hideLabel
            className="player-order"
            options={[...orders]}
            value={sort}
            onChange={(e) => {
              setSort(e.target.value as Order);
              try {
                localStorage.setItem(ORDER_KEY, e.target.value);
              } catch {
                /* This visit only. */
              }
            }}
          />
        }
      />
      {error && <Problem message={error} onRetry={reload} />}
      {!data && !error && <Loading shape="covers">Loading albums…</Loading>}
      {data?.total === 0 && <NoMusic />}
      {data && data.total > 0 && (
        <>
          <AlbumCards albums={data.items} label="Albums" />
          <More done={done} error={moreError} onMore={() => void next()} />
        </>
      )}
    </>
  );
}

export function Artists() {
  const { player } = useApp();
  const { data, error, moreError, done, next, reload } = usePages(
    "artists",
    player.api.library.artists,
  );
  return (
    <>
      <LibraryHead section="artists" total={data && count(data.total, "artist")} />
      {error && <Problem message={error} onRetry={reload} />}
      {!data && !error && <Loading shape="covers">Loading artists…</Loading>}
      {data?.total === 0 && <NoMusic />}
      {data && data.total > 0 && (
        <>
          <ArtistCards artists={data.items} label="Artists" />
          <More done={done} error={moreError} onMore={() => void next()} />
        </>
      )}
    </>
  );
}

export function Tracks() {
  const { player } = useApp();
  const { data, error, moreError, done, next, reload } = usePages(
    "tracks",
    player.api.library.tracks,
  );
  return (
    <>
      <LibraryHead section="tracks" total={data && count(data.total, "track")} />
      {error && <Problem message={error} onRetry={reload} />}
      {!data && !error && <Loading shape="rows">Loading tracks…</Loading>}
      {data?.total === 0 && <NoMusic />}
      {data && data.total > 0 && (
        <>
          <TrackRows label="Tracks" tracks={data.items} total={data.total} covers />
          <More done={done} error={moreError} onMore={() => void next()} />
        </>
      )}
    </>
  );
}

export function Folders({ root, path }: { root?: number | undefined; path?: string | undefined }) {
  const { nav, player, openMenu } = useApp();
  const { tracksOf, busy } = useCollection();
  const { data, error, reload } = useData(`folder/${root ?? ""}/${path ?? ""}`, () =>
    player.api.library.folders(root, path),
  );
  const open = (f: { rootId: number; path: string }) =>
    nav.go({ page: "folders", root: f.rootId, path: f.path });
  const place = data?.folder ?? null;
  return (
    <>
      {place && data ? (
        <>
          <Breadcrumbs
            label="Folder"
            className="player-crumbs"
            items={[
              { label: "Folders", onSelect: () => nav.go({ page: "folders" }) },
              ...data.parents.map((p) => ({ label: p.name, onSelect: () => open(p) })),
              { label: place.name },
            ]}
          />
          <Head title={place.name}>
            <p className="ta-secondary">{count(data.folder?.trackCount ?? 0, "track")}</p>
            {data.folder?.settings?.description && (
              <p className="player-description">{data.folder.settings.description}</p>
            )}
            {!!data.folder?.trackCount && (
              <div className="player-actions">
                <Button
                  variant="primary"
                  icon={place.settings?.shuffle ? <Shuffle size={16} /> : <Play size={16} />}
                  disabled={busy}
                  onClick={() => tracksOf({ kind: "folder", folder: place }, "play")}
                >
                  {place.settings?.shuffle ? "Shuffle folder" : "Play folder"}
                </Button>
                {place.settings?.shuffle && (
                  <Button
                    variant="ghost"
                    disabled={busy}
                    onClick={() => tracksOf({ kind: "folder", folder: place }, "play", false)}
                  >
                    Play in order
                  </Button>
                )}
                <MenuButton
                  label={`More for ${place.name}`}
                  onMenu={(at) => openMenu({ kind: "folder", folder: place }, at)}
                />
              </div>
            )}
          </Head>
        </>
      ) : root === undefined ? (
        <LibraryHead section="folders" />
      ) : (
        <BackButton />
      )}
      {error && <Problem message={error} onRetry={reload} />}
      {!data && !error && <Loading shape="rows">Opening folder…</Loading>}
      {data && !place && data.folders.length === 0 && <NoMusic />}
      {data && data.folders.length > 0 && (
        <ul className="player-folders" aria-label="Folders">
          {data.folders.map((f) => (
            <li key={`${f.rootId}/${f.path}`}>
              <button type="button" className="player-folder" onClick={() => open(f)}>
                {f.artworkId === null ? (
                  <span className="player-folder__icon" aria-hidden="true">
                    {f.path ? <FolderClosed size={20} /> : <HardDrive size={20} />}
                  </span>
                ) : (
                  <Artwork src={player.api.art(f.artworkId, 192)} seed={f.name} alt="" size={44} />
                )}
                <span className="player-folder__text">
                  <span>{f.name}</span>
                  <span className="ta-secondary">{count(f.trackCount, "track")}</span>
                </span>
              </button>
              <MenuButton
                label={`More for ${f.name}`}
                onMenu={(at) => openMenu({ kind: "folder", folder: f }, at)}
              />
            </li>
          ))}
        </ul>
      )}
      {data && data.tracks.length > 0 && (
        <TrackRows label="Tracks in this folder" tracks={data.tracks} covers />
      )}
      {place && data?.folders.length === 0 && data.tracks.length === 0 && (
        <p className="ta-secondary">This folder has no music.</p>
      )}
    </>
  );
}

export function AlbumPage({ id }: { id: number }) {
  const { nav, player, play, enqueue, openMenu } = useApp();
  const { data: a, error, reload } = useData(`album/${id}`, () => player.api.library.album(id));
  const discs = new Map<number, { from: number; tracks: NonNullable<typeof a>["tracks"] }>();
  a?.tracks.forEach((t, i) => {
    const disc = discs.get(t.discNumber ?? 1);
    if (disc) disc.tracks.push(t);
    else discs.set(t.discNumber ?? 1, { from: i, tracks: [t] });
  });
  return (
    <>
      <BackButton />
      {error && <Problem message={error} onRetry={reload} />}
      {!a && !error && <Loading shape="rows">Opening album…</Loading>}
      {a && (
        <>
          <header className="player-album">
            <Artwork
              className="player-album__art"
              src={player.api.art(a.artwork?.id, 512)}
              seed={`${a.artist.name} — ${a.title}`}
              alt=""
            />
            <div className="player-album__text">
              <span className="ta-label">Album</span>
              <h1 className="ta-headline">{a.title}</h1>
              <p className="ta-secondary">
                <button
                  type="button"
                  className="player-link"
                  onClick={() => nav.go({ page: "artist", id: a.artist.id })}
                >
                  {a.artist.name}
                </button>
                {[
                  "",
                  a.year,
                  count(a.trackCount, "track"),
                  length(a.durationMs),
                  formatBadge(a.format),
                ]
                  .filter((part, i) => i === 0 || part)
                  .join(" · ")}
              </p>
              <div className="player-actions">
                <Button
                  variant="primary"
                  icon={<Play size={16} />}
                  disabled={!a.tracks.length}
                  onClick={() => play(a.tracks)}
                >
                  Play album
                </Button>
                <Button
                  variant="ghost"
                  disabled={!a.tracks.length}
                  onClick={() => enqueue(a.tracks, false, a.title)}
                >
                  Add to queue
                </Button>
                <MenuButton
                  label={`More for ${a.title}`}
                  onMenu={(at) => openMenu({ kind: "album", album: a }, at)}
                />
              </div>
            </div>
          </header>
          {[...discs].map(([disc, part]) => (
            <section key={disc} className="player-disc">
              {discs.size > 1 && <h2 className="ta-label">Disc {disc}</h2>}
              <TrackRows
                label={discs.size > 1 ? `Disc ${disc}` : `Tracks on ${a.title}`}
                tracks={part.tracks}
                queue={{ tracks: a.tracks, from: part.from }}
                numbered
              />
            </section>
          ))}
        </>
      )}
    </>
  );
}

export function ArtistPage({ id }: { id: number }) {
  const { player, openMenu } = useApp();
  const { tracksOf, busy } = useCollection();
  const { data: a, error, reload } = useData(`artist/${id}`, () => player.api.library.artist(id));
  return (
    <>
      <BackButton />
      {error && <Problem message={error} onRetry={reload} />}
      {!a && !error && <Loading shape="covers">Opening artist…</Loading>}
      {a && (
        <>
          <Head label="Artist" title={a.name}>
            <p className="ta-secondary">
              {count(a.albumCount, "album")} · {count(a.trackCount, "track")}
            </p>
            <div className="player-actions">
              <Button
                variant="primary"
                icon={<Play size={16} />}
                disabled={busy || !a.trackCount}
                onClick={() => tracksOf({ kind: "artist", artist: a }, "play")}
              >
                Play all
              </Button>
              <MenuButton
                label={`More for ${a.name}`}
                onMenu={(at) => openMenu({ kind: "artist", artist: a }, at)}
              />
            </div>
          </Head>
          {a.albums.length > 0 && (
            <AlbumCards albums={a.albums} label={`Albums by ${a.name}`} years />
          )}
        </>
      )}
    </>
  );
}

function Results({ q }: { q: string }) {
  const { player } = useApp();
  const { data, error, reload } = useData(`search/${q}`, () => player.api.library.search(q));
  if (error && !data) return <Problem message={error} onRetry={reload} />;
  if (!data) return <Loading>Searching…</Loading>;
  const { artists, albums, tracks } = data;
  if (!artists.length && !albums.length && !tracks.length)
    return (
      <EmptyState
        icon={<SearchIcon size={24} />}
        title={`Nothing matches “${q}”`}
        body="Check the spelling, or try fewer words."
      />
    );
  return (
    <div className="player-results">
      {artists.length > 0 && (
        <section>
          <h2 className="ta-title">Artists</h2>
          <ArtistCards artists={artists} label="Artists" />
        </section>
      )}
      {albums.length > 0 && (
        <section>
          <h2 className="ta-title">Albums</h2>
          <AlbumCards albums={albums} label="Albums" />
        </section>
      )}
      {tracks.length > 0 && (
        <section>
          <h2 className="ta-title">Tracks</h2>
          <TrackRows label="Tracks" tracks={tracks} covers />
        </section>
      )}
    </div>
  );
}

export function Search({ q }: { q: string }) {
  const { nav } = useApp();
  const [text, setText] = useState(q);
  // Back and Forward change what's searched for from outside.
  const [applied, setApplied] = useState(q);
  if (applied !== q) {
    setApplied(q);
    if (text.trim() !== q) setText(q);
  }
  useEffect(() => {
    const next = text.trim();
    if (next === q) return;
    const timer = setTimeout(() => nav.replace({ page: "search", q: next }), 250);
    return () => clearTimeout(timer);
  }, [text, q, nav]);
  return (
    <>
      <Head title="Search" />
      <form
        role="search"
        className="player-search"
        onSubmit={(e) => {
          e.preventDefault();
          nav.replace({ page: "search", q: text.trim() });
        }}
      >
        <TextField
          label="Search the library"
          hideLabel
          type="search"
          placeholder="Artists, albums and tracks"
          autoFocus
          autoComplete="off"
          enterKeyHint="search"
          maxLength={200}
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
      </form>
      {q ? (
        <Results key={q} q={q} />
      ) : (
        <p className="ta-secondary">Type a name or a title to search the whole library.</p>
      )}
    </>
  );
}
