import { useEffect, useRef, useState } from "react";
import {
  BookOpen,
  Folder as FolderIcon,
  ListEnd,
  ListStart,
  Play,
  Radio as RadioIcon,
  Shuffle,
} from "lucide-react";
import { Artwork } from "@tonearm/design";
import { errorText, type Folder, type Track } from "../bridge";
import { useTrackMenu, useTv } from "./context";
import { tvArt, tvCollection, tvLibrary, type TvCollection, type TvPage } from "./library";
import { tvId, type TvHeader } from "./nav";
import { startTvRadio, tvStation } from "./TvRadio";
import { TvEditions } from "./TvEditions";
import { TvReader } from "./TvReader";
import {
  TRACK_ROW_HEIGHT,
  TvError,
  TvRow,
  TvTile,
  TvTrackRow,
  useTvLoad,
  useTvWindow,
} from "./parts";

const PAGE = 32;

type Row =
  { kind: "folder"; folder: Folder } | { kind: "track"; track: Track; playable: number } | null;

function rowAt(pages: Map<number, TvPage>, row: number): Row {
  const page = pages.get(Math.floor(row / PAGE));
  if (!page) return null;
  const local = row - page.offset;
  const folder = page.folders[local];
  if (folder) return { kind: "folder", folder };
  const at = local - page.folders.length;
  const track = page.tracks[at];
  return track ? { kind: "track", track, playable: tvCollection.trackIndex(page, at) } : null;
}

function describe(page: TvPage | undefined) {
  if (!page) return "";
  const parts = [];
  if (page.folderCount)
    parts.push(`${page.folderCount} ${page.folderCount === 1 ? "folder" : "folders"}`);
  if (page.trackCount)
    parts.push(`${page.trackCount} ${page.trackCount === 1 ? "track" : "tracks"}`);
  if (page.unavailable) parts.push(`${page.unavailable} unavailable`);
  return parts.join(" · ");
}

/** An artist's albums above their tracks. Paged by the library, not the open collection. */
function ArtistAlbums({ artistId }: { artistId: number }) {
  const { scope, push } = useTv();
  const { data } = useTvLoad(
    () => tvLibrary(scope).albums("year", 0, 24, artistId),
    `${scope}-${artistId}`,
  );
  if (!data?.items.length) return null;
  return (
    <TvRow title="Albums" id="tv-artist-albums">
      {data.items.map((album) => (
        <TvTile
          key={album.id}
          id={tvId("artist-album", album.id)}
          title={album.title}
          subtitle={album.year ? String(album.year) : undefined}
          artworkId={album.artwork?.id}
          onSelect={() =>
            push({
              name: "collection",
              collection: { kind: "album", id: album.id },
              header: {
                title: album.title,
                subtitle: album.artist.name,
                artworkId: album.artwork?.id,
              },
            })
          }
        />
      ))}
    </TvRow>
  );
}

/**
 * One detail page for albums, artists, folders, favourites, playlists and mixes.
 * Rust keeps the open collection; this page holds only the pages it has shown.
 */
export function TvCollectionPage({
  collection,
  header,
  embedded = false,
}: {
  collection: TvCollection;
  header?: TvHeader;
  /** Inside the Library's Folders tab: no cover column. */
  embedded?: boolean;
}) {
  const tv = useTv();
  const { scope, push, remember, say } = tv;
  const [pages, setPages] = useState(() => new Map<number, TvPage>());
  const [handle, setHandle] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const requested = useRef(new Set<number>());
  const scroller = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [menu, openMenu] = useTrackMenu();
  const startRow = useRef(tv.offset);
  const [reading, setReading] = useState(false);

  // Open on selection (this page mounting), close when leaving it.
  useEffect(() => {
    let live = true;
    let opened: number | null = null;
    const block = Math.floor(startRow.current / PAGE);
    requested.current = new Set([block]);
    tvLibrary(scope)
      .open(collection, block * PAGE, PAGE)
      .then(
        (page) => {
          opened = page.handle;
          if (!live) {
            void tvCollection.close(page.handle).catch(() => {});
            return;
          }
          setPages(new Map([[block, page]]));
          setHandle(page.handle);
          setError(null);
        },
        (e: unknown) => live && setError(errorText(e)),
      );
    return () => {
      live = false;
      if (opened !== null) void tvCollection.close(opened).catch(() => {});
    };
    // The descriptor's identity changes on every render; its JSON says what to open.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scope, JSON.stringify(collection), attempt]);

  const first = pages.values().next().value as TvPage | undefined;
  const total = first ? first.folderCount + first.trackCount : 0;
  const visible = useTvWindow(scroller, list, TRACK_ROW_HEIGHT, total, 4);

  // Restore the scroll position once the first page is in.
  useEffect(() => {
    const el = scroller.current;
    if (!first || !el || !startRow.current) return;
    el.scrollTop = (list.current?.offsetTop ?? 0) + startRow.current * TRACK_ROW_HEIGHT;
    startRow.current = 0;
  }, [first]);

  // Fetch the pages the window needs and remember the first visible row for Back.
  useEffect(() => {
    if (handle === null || !total) return;
    remember(visible.top);
    for (let block = Math.floor(visible.first / PAGE); block * PAGE < visible.last; block++) {
      if (requested.current.has(block)) continue;
      requested.current.add(block);
      tvCollection.page(handle, block * PAGE, PAGE).then(
        (page) => setPages((p) => new Map(p).set(block, page)),
        (e: unknown) => {
          requested.current.delete(block);
          setError(errorText(e));
        },
      );
    }
  }, [handle, total, visible.first, visible.last, visible.top, remember]);

  const settings = scope === "server" && !embedded ? first?.folderSettings : null;
  const start = async (action: "play" | "next" | "end") => {
    if (handle === null) return;
    if (settings) return tvCollection.folder(handle, action);
    return action === "play" ? tvCollection.play(handle) : tvCollection.enqueue(handle, action);
  };
  const ready = handle !== null;

  const station = tvStation(collection, scope);
  const run = (action: Promise<unknown>, done: string) =>
    action.then(
      () => say(done),
      (e: unknown) => say(errorText(e)),
    );

  // Albums and lists show their actions while the first page loads so the cursor can start
  // on Play; the actions wait for the handle. A folder may hold only folders, so its actions
  // wait for the page, and without tracks the cursor starts on the first row instead.
  const playable =
    collection.kind === "folder"
      ? !!first && (first.trackCount > 0 || (!!settings?.recursive && first.folderCount > 0))
      : !first || first.trackCount > 0;
  const rows = [];
  for (let row = visible.first; row < visible.last; row++) {
    const item = rowAt(pages, row);
    const id = tvId("row", row);
    const style = { transform: `translateY(${row * TRACK_ROW_HEIGHT}px)` };
    if (!item) {
      rows.push(<div key={row} className="tv-list__row tv-list__row--loading" style={style} />);
    } else if (item.kind === "folder") {
      const { folder } = item;
      rows.push(
        <div key={row} className="tv-list__row" style={style}>
          <button
            type="button"
            id={id}
            className="tv-track__main"
            data-tv-default={row === 0 && (embedded || !playable) ? true : undefined}
            onClick={() =>
              push({
                name: "collection",
                collection: { kind: "folder", rootId: folder.rootId, path: folder.path },
                header: { title: folder.name, artworkId: folder.artworkId },
              })
            }
          >
            <span className="tv-track__number">
              <FolderIcon aria-hidden="true" size={20} />
            </span>
            <span className="tv-track__text">
              <span className="tv-track__title">{folder.name}</span>
              <span className="tv-track__artist">
                {folder.trackCount} {folder.trackCount === 1 ? "track" : "tracks"}
              </span>
            </span>
          </button>
        </div>,
      );
    } else {
      const { track } = item;
      rows.push(
        <div key={row} className="tv-list__row" style={style}>
          <TvTrackRow
            id={id}
            track={track}
            number={collection.kind === "album" ? (track.trackNumber ?? "") : undefined}
            cover={collection.kind !== "album"}
            current={tv.playback?.current?.id === track.id}
            onPlay={() =>
              handle !== null && run(tvCollection.play(handle, item.playable), "Playing")
            }
            onMore={() => openMenu([track], track.title)}
          />
        </div>,
      );
    }
  }

  const body = error ? (
    <TvError
      message={error}
      retry={() => {
        setError(null);
        setPages(new Map());
        setHandle(null);
        setAttempt((a) => a + 1);
      }}
    />
  ) : first && !total ? (
    <p className="tv-empty">
      {collection.kind === "downloads"
        ? "No downloaded tracks on this TV yet."
        : "Nothing here yet."}
    </p>
  ) : (
    <div
      ref={list}
      className="tv-list"
      style={{ blockSize: total * TRACK_ROW_HEIGHT }}
      aria-busy={!first}
      role="list"
    >
      {rows}
    </div>
  );

  if (embedded) {
    return (
      <div className="tv-scroll tv-collection__rows" ref={scroller}>
        {body}
        {menu}
      </div>
    );
  }

  const title = header?.title ?? "";
  return (
    <div className="tv-collection">
      <aside className="tv-collection__head">
        <Artwork
          src={tvArt(header?.artworkId, "tile")}
          seed={`${header?.subtitle ?? ""} — ${title}`}
          alt=""
          className="tv-collection__art"
        />
        <h1 className="tv-collection__title">{title}</h1>
        {header?.subtitle && <p className="tv-collection__subtitle">{header.subtitle}</p>}
        <p className="tv-collection__meta">{describe(first)}</p>
        {settings?.description && (
          <p className="tv-collection__description">{settings.description}</p>
        )}
        {playable && (
          <div className="tv-collection__actions">
            <button
              type="button"
              id="tv-collection-play"
              className="tv-pill tv-pill--primary"
              data-tv-default
              onClick={() => ready && void run(start("play"), "Playing")}
            >
              {settings?.shuffle ? (
                <Shuffle aria-hidden="true" size={20} />
              ) : (
                <Play aria-hidden="true" size={20} />
              )}
              {settings?.shuffle ? "Shuffle" : "Play"}
            </button>
            <button
              type="button"
              className="tv-pill"
              onClick={() => ready && void run(start("next"), "Playing next")}
            >
              <ListStart aria-hidden="true" size={20} />
              Play next
            </button>
            <button
              type="button"
              className="tv-pill"
              onClick={() => ready && void run(start("end"), "Added to the queue")}
            >
              <ListEnd aria-hidden="true" size={20} />
              Add to queue
            </button>
            {station && (
              <button
                type="button"
                className="tv-pill"
                onClick={() => void run(startTvRadio(station), "Starting radio")}
              >
                <RadioIcon aria-hidden="true" size={20} />
                Start radio
              </button>
            )}
            {collection.kind === "album" && (
              <button
                type="button"
                id="tv-collection-reader"
                className="tv-pill"
                onClick={() => setReading(true)}
              >
                <BookOpen aria-hidden="true" size={20} />
                Artwork &amp; booklet
              </button>
            )}
            {scope === "server" && collection.kind === "album" && (
              <TvEditions key={collection.id} albumId={collection.id} />
            )}
          </div>
        )}
      </aside>
      <div className="tv-scroll tv-collection__rows" ref={scroller}>
        {collection.kind === "artist" && <ArtistAlbums artistId={collection.id} />}
        {collection.kind === "artist" && first?.trackCount ? (
          <h2 className="tv-row__title">Tracks</h2>
        ) : null}
        {body}
      </div>
      {menu}
      {reading && collection.kind === "album" && (
        <TvReader
          key={collection.id}
          album={{
            id: collection.id,
            title,
            artist: header?.subtitle ?? "",
            artworkId: header?.artworkId ?? null,
          }}
          onClose={() => setReading(false)}
        />
      )}
    </div>
  );
}
