import { Disc3 } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { AlbumCard, AlbumGrid, Button, EmptyState, SelectField, Tabs } from "@tonearm/design";
import { api, type Album, type LibraryRoot, errorMessage } from "../api";
import { AlbumView } from "./AlbumView";
import { Artists } from "./Artists";
import { Editions } from "./Editions";
import { Folders } from "./Folders";
import { Health } from "./Health";

type Sort = "title" | "artist" | "year" | "added";
type View = "albums" | "artists" | "folders" | "editions" | "health";
const PAGE = 120;

function formatBadge(a: Album): string | undefined {
  const f = a.format;
  if (!f) return undefined;
  if (f.bitDepth && f.sampleRate) return `${f.bitDepth}/${Math.round(f.sampleRate / 100) / 10}`;
  return f.codec;
}

/** Browsing the library: albums, artists and folders. Folders are managed on
 * the Folders & scans page. */
export function Library({ onScan }: { onScan: () => void }) {
  const [roots, setRoots] = useState<LibraryRoot[] | null>(null);
  const [view, setView] = useState<View>("albums");
  const [openAlbum, setOpenAlbum] = useState<number | null>(null);
  const [sort, setSort] = useState<Sort>("added");
  const rootPaths = useMemo(() => new Map((roots ?? []).map((r) => [r.id, r.path])), [roots]);

  const showAlbum = (id: number) => {
    setOpenAlbum(id);
    setView("albums");
  };

  useEffect(() => {
    api.roots().then(setRoots, () => setRoots([]));
  }, []);

  return (
    <section aria-label="Browse the library" className="admin-stack">
      <Tabs<View>
        className="admin-library-tabs"
        label="Browse by"
        value={view}
        onChange={setView}
        tabs={[
          {
            id: "albums",
            label: "Albums",
            content:
              openAlbum !== null ? (
                <AlbumView
                  key={openAlbum}
                  id={openAlbum}
                  onOpenAlbum={setOpenAlbum}
                  backLabel="All albums"
                  onBack={() => setOpenAlbum(null)}
                />
              ) : (
                <AlbumPages
                  key={sort}
                  sort={sort}
                  onSort={setSort}
                  onOpen={setOpenAlbum}
                  hasRoots={(roots?.length ?? 0) > 0}
                  onScan={onScan}
                />
              ),
          },
          { id: "artists", label: "Artists", content: <Artists /> },
          {
            id: "folders",
            label: "Folders",
            content: <Folders rootPaths={rootPaths} />,
          },
          { id: "editions", label: "Editions", content: <Editions onOpenAlbum={showAlbum} /> },
          { id: "health", label: "Health", content: <Health onOpenAlbum={showAlbum} /> },
        ]}
      />
    </section>
  );
}

/** Albums a page at a time, with a button for the next page. */
function AlbumPages({
  sort,
  onSort,
  onOpen,
  hasRoots,
  onScan,
}: {
  sort: Sort;
  onSort: (s: Sort) => void;
  onOpen: (id: number) => void;
  hasRoots: boolean;
  onScan: () => void;
}) {
  const [albums, setAlbums] = useState<Album[]>([]);
  const [total, setTotal] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const fetchPage = useCallback(
    (from: number) =>
      api.albums(sort, from, PAGE).then(
        (p) => {
          setAlbums((a) => (from === 0 ? p.items : [...a, ...p.items]));
          setTotal(p.total);
          setLoading(false);
        },
        (e: unknown) => {
          setError(errorMessage(e));
          setLoading(false);
        },
      ),
    [sort],
  );

  useEffect(() => {
    void fetchPage(0);
  }, [fetchPage]);

  if (error) {
    return (
      <p className="admin-error" role="alert">
        {error}
      </p>
    );
  }
  return (
    <div className="admin-stack">
      <div className="admin-row">
        <p className="ta-secondary">
          <span className="ta-data">{(total ?? 0).toLocaleString()}</span> albums
        </p>
        <SelectField
          label="Sort by"
          className="admin-sort"
          value={sort}
          onChange={(e) => onSort(e.target.value as Sort)}
          options={[
            { value: "added", label: "Recently added" },
            { value: "title", label: "Title" },
            { value: "artist", label: "Artist" },
            { value: "year", label: "Year" },
          ]}
        />
      </div>
      {total === 0 ? (
        <EmptyState
          icon={<Disc3 size={22} />}
          title="No albums yet"
          body={
            hasRoots
              ? "Scan the library to find the music in your folders."
              : "Add a library folder on the Folders & scans page, then scan it."
          }
          action={
            <Button variant="primary" onClick={onScan}>
              Go to folders & scans
            </Button>
          }
        />
      ) : (
        <AlbumGrid label="Albums">
          {albums.map((a) => (
            <AlbumCard
              key={a.id}
              title={a.title}
              artist={a.artist.name}
              artUrl={a.artwork ? `${a.artwork.url}?size=256` : undefined}
              badge={formatBadge(a)}
              onOpen={() => onOpen(a.id)}
            />
          ))}
        </AlbumGrid>
      )}
      {total !== null && albums.length < total && (
        <div className="admin-row admin-row--center">
          <Button
            variant="ghost"
            disabled={loading}
            onClick={() => {
              setLoading(true);
              void fetchPage(albums.length);
            }}
          >
            {loading ? "Loading…" : `Show more (${(total - albums.length).toLocaleString()} left)`}
          </Button>
        </div>
      )}
    </div>
  );
}
