import { useEffect, useRef, useState, type ReactNode } from "react";
import { Heart } from "lucide-react";
import { deviceSend, errorText, server, type Page, type ServerInfo } from "../bridge";
import { makeListeningApi } from "../listening";
import { makePlaylistApi } from "../playlists";
import { useDevice } from "../device";
import { useTv } from "./context";
import { tvDownloads, tvLibrary } from "./library";
import { tvId } from "./nav";
import { TvError, TvTile, useTvLoad, useTvWindow } from "./parts";
import { TvCollectionPage } from "./TvCollection";

type Tab = "albums" | "artists" | "folders" | "playlists" | "downloads";
const tabs: { id: Tab; label: string }[] = [
  { id: "albums", label: "Albums" },
  { id: "artists", label: "Artists" },
  { id: "folders", label: "Folders" },
  { id: "playlists", label: "Playlists" },
  { id: "downloads", label: "Downloads" },
];

// Kept for the session so Back and the rail return to the same tab.
let lastTab: Tab = "albums";
const keepTab = (tab: Tab) => {
  lastTab = tab;
};

const COLUMNS = 5;
/** Matches `.tv-grid__row` in tv.css: a tile and its two lines of text. */
export const GRID_ROW_HEIGHT = 216;
const PAGE = 30;

/** A grid that mounts only the visible rows and loads 30 items at a time. */
function TvGrid<T>({
  name,
  load,
  tile,
}: {
  name: string;
  load: (offset: number, limit: number) => Promise<Page<T>>;
  tile: (item: T, id: string, index: number) => ReactNode;
}) {
  const { remember, offset } = useTv();
  const [items, setItems] = useState<(T | undefined)[]>([]);
  const [total, setTotal] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const requested = useRef(new Set<number>());
  const scroller = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const startRow = useRef(offset);
  const rows = total === null ? 0 : Math.ceil(total / COLUMNS);
  const visible = useTvWindow(scroller, list, GRID_ROW_HEIGHT, rows, 2);

  const fetch = (block: number) => {
    if (requested.current.has(block)) return;
    requested.current.add(block);
    load(block * PAGE, PAGE).then(
      (page) => {
        setTotal(page.total);
        setItems((all) => {
          const next = all.slice();
          page.items.forEach((item, i) => (next[block * PAGE + i] = item));
          return next;
        });
      },
      (e: unknown) => {
        requested.current.delete(block);
        setError(errorText(e));
      },
    );
  };

  useEffect(() => {
    fetch(Math.floor((startRow.current * COLUMNS) / PAGE));
    // Load once per grid; later pages follow the window below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const el = scroller.current;
    if (total === null || !el || !startRow.current) return;
    el.scrollTop = startRow.current * GRID_ROW_HEIGHT;
    startRow.current = 0;
  }, [total]);

  useEffect(() => {
    if (total === null) return;
    remember(visible.top);
    const from = Math.floor((visible.first * COLUMNS) / PAGE);
    const to = Math.floor((Math.min(total, visible.last * COLUMNS) - 1) / PAGE);
    for (let block = from; block <= to; block++) fetch(block);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [total, visible.first, visible.last, visible.top]);

  if (error) {
    return (
      <TvError
        message={error}
        retry={() => {
          setError(null);
          requested.current.clear();
          fetch(Math.floor((visible.first * COLUMNS) / PAGE));
        }}
      />
    );
  }
  if (total === 0) return <p className="tv-empty">Nothing here yet.</p>;

  const mounted = [];
  for (let row = visible.first; row < visible.last; row++) {
    const cells = [];
    for (let col = 0; col < COLUMNS; col++) {
      const index = row * COLUMNS + col;
      if (total === null || index >= total) break;
      const item = items[index];
      cells.push(
        item === undefined ? (
          <span key={index} className="tv-tile tv-tile--loading" aria-hidden="true" />
        ) : (
          <span key={index} className="tv-grid__cell">
            {tile(item, tvId(name, index), index)}
          </span>
        ),
      );
    }
    mounted.push(
      <div
        key={row}
        className="tv-grid__row"
        style={{ transform: `translateY(${row * GRID_ROW_HEIGHT}px)` }}
      >
        {cells}
      </div>,
    );
  }
  return (
    <div className="tv-scroll tv-grid" ref={scroller}>
      <div
        ref={list}
        className="tv-grid__rows"
        style={{ blockSize: rows * GRID_ROW_HEIGHT }}
        aria-busy={total === null}
      >
        {mounted}
      </div>
    </div>
  );
}

function Playlists() {
  const { scope, push } = useTv();
  const send = scope === "server" ? server.send : deviceSend;
  const { data, error } = useTvLoad(
    () =>
      Promise.all([
        makePlaylistApi(send).list(),
        // Mixes come from listening history on the server; a device may have none.
        makeListeningApi(send)
          .mixes()
          .catch(() => []),
      ]),
    scope,
  );
  if (error) return <TvError message={error} />;
  const [playlists = [], mixes = []] = data ?? [];
  return (
    <div className="tv-scroll tv-wrap">
      <button
        type="button"
        id="tv-favourites"
        className="tv-tile"
        data-tv-default
        onClick={() =>
          push({
            name: "collection",
            collection: { kind: "favourites" },
            header: { title: "Favourite tracks" },
          })
        }
      >
        <span className="tv-tile__art tv-tile__art--icon">
          <Heart aria-hidden="true" size={40} />
        </span>
        <span className="tv-tile__title">Favourite tracks</span>
      </button>
      {playlists.map((p) => (
        <TvTile
          key={p.id}
          id={tvId("playlist", p.id)}
          title={p.name}
          subtitle={`${p.trackCount} ${p.trackCount === 1 ? "track" : "tracks"}`}
          artworkId={p.artworkIds[0]}
          onSelect={() =>
            push({
              name: "collection",
              collection: { kind: "playlist", id: p.id },
              header: { title: p.name, subtitle: p.description, artworkId: p.artworkIds[0] },
            })
          }
        />
      ))}
      {mixes.map((m) => (
        <TvTile
          key={m.id}
          id={tvId("mix", m.id)}
          title={m.name}
          subtitle={m.kind === "smart" ? "Smart playlist" : "Mix"}
          artworkId={m.artworkIds[0]}
          onSelect={() =>
            push({
              name: "collection",
              collection: { kind: "mix", id: m.id },
              header: { title: m.name, subtitle: m.description, artworkId: m.artworkIds[0] },
            })
          }
        />
      ))}
    </div>
  );
}

export function TvLibrary({ session }: { session: ServerInfo | null }) {
  const { scope, push, remember } = useTv();
  const [tab, setTab] = useState<Tab>(lastTab === "downloads" && !session ? "albums" : lastTab);
  const library = tvLibrary(scope);
  const device = useDevice();
  const revision = device.scan ? "scanning" : device.catalogRevision;
  const choose = (next: Tab) => {
    if (next === tab) return;
    keepTab(next);
    remember(0);
    setTab(next);
  };
  return (
    <div className="tv-page tv-library">
      <h1 className="tv-page__title">Library</h1>
      <div className="tv-tabs" role="tablist" aria-label="Library">
        {tabs
          .filter(({ id }) => id !== "downloads" || session)
          .map(({ id, label }) => (
            <button
              key={id}
              type="button"
              role="tab"
              id={`tv-tab-${id}`}
              className="tv-tab"
              aria-selected={tab === id}
              data-tv-default={tab === id || undefined}
              onClick={() => choose(id)}
            >
              {label}
            </button>
          ))}
      </div>
      <div
        className="tv-library__body"
        role="tabpanel"
        aria-labelledby={`tv-tab-${tab}`}
        key={`${tab}/${revision}`}
      >
        {tab === "albums" && (
          <TvGrid
            name="album"
            load={(offset, limit) => library.albums("title", offset, limit)}
            tile={(album, id) => (
              <TvTile
                id={id}
                title={album.title}
                subtitle={album.artist.name}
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
            )}
          />
        )}
        {tab === "artists" && (
          <TvGrid
            name="artist"
            load={(offset, limit) => library.artists(offset, limit)}
            tile={(artist, id) => (
              <TvTile
                id={id}
                round
                title={artist.name}
                subtitle={`${artist.albumCount} ${artist.albumCount === 1 ? "album" : "albums"}`}
                artworkId={artist.artworkId}
                onSelect={() =>
                  push({
                    name: "collection",
                    collection: { kind: "artist", id: artist.id },
                    header: { title: artist.name, artworkId: artist.artworkId },
                  })
                }
              />
            )}
          />
        )}
        {tab === "folders" && <TvCollectionPage collection={{ kind: "folder" }} embedded />}
        {tab === "playlists" && <Playlists />}
        {tab === "downloads" && session && (
          <TvCollectionPage collection={tvDownloads(session)} embedded />
        )}
      </div>
    </div>
  );
}
