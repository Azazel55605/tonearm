import { useEffect, useRef, useState } from "react";
import { ArrowLeft, MicVocal } from "lucide-react";
import { AlbumCard, AlbumGrid, Button, EmptyState } from "@tonearm/design";
import { api, artworkUrl, type Artist, type ArtistDetail, errorMessage } from "../api";
import { AlbumView } from "./AlbumView";

function plural(n: number, one: string, many: string) {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}

/** Artists as tiles with a cover from their albums; opening one lists its albums. */
export function Artists() {
  const [artists, setArtists] = useState<Artist[] | null>(null);
  const [open, setOpen] = useState<ArtistDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [album, setAlbum] = useState<number | null>(null);

  const [offset, setOffset] = useState(0);
  const [next, setNext] = useState<number | null>(null);
  const [total, setTotal] = useState(0);
  const more = useRef<HTMLDivElement>(null);
  const loading = next !== null && next === offset;
  useEffect(() => {
    let live = true;
    api.artists(offset, 120).then(
      (page) => {
        if (!live) return;
        setArtists((old) => [
          ...new Map(
            [...(offset ? (old ?? []) : []), ...page.items].map((a) => [a.id, a]),
          ).values(),
        ]);
        setTotal(page.total);
        const end = offset + page.items.length;
        setNext(page.items.length && end < page.total ? end : null);
      },
      (e: unknown) => {
        if (live) setError(errorMessage(e));
      },
    );
    return () => {
      live = false;
    };
  }, [offset]);
  useEffect(() => {
    const node = more.current;
    if (!node || next === null || loading || open || typeof IntersectionObserver === "undefined")
      return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) setOffset(next);
      },
      { rootMargin: "800px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [next, loading, open]);

  const show = (id: number) => {
    api.artist(id).then(setOpen, (e: unknown) => setError(errorMessage(e)));
  };

  if (error) {
    return (
      <p className="admin-error" role="alert">
        {error}
      </p>
    );
  }
  if (open && album !== null) {
    return (
      <AlbumView
        key={album}
        id={album}
        backLabel={open.name}
        onBack={() => setAlbum(null)}
        onOpenAlbum={setAlbum}
      />
    );
  }
  if (open) {
    return (
      <div className="admin-stack">
        <div className="admin-row admin-row--start">
          <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={() => setOpen(null)}>
            All artists
          </Button>
        </div>
        <h3 className="ta-title">
          {open.name}{" "}
          <span className="ta-data ta-tertiary">{plural(open.trackCount, "track", "tracks")}</span>
        </h3>
        <AlbumGrid label={`Albums by ${open.name}`}>
          {open.albums.map((a) => (
            <AlbumCard
              key={a.id}
              title={a.title}
              artist={a.year ? String(a.year) : a.artist.name}
              artUrl={a.artwork ? `${a.artwork.url}?size=256` : undefined}
              onOpen={() => setAlbum(a.id)}
            />
          ))}
        </AlbumGrid>
      </div>
    );
  }
  if (!artists) return null;
  if (artists.length === 0) {
    return (
      <EmptyState
        icon={<MicVocal size={22} />}
        title="No artists yet"
        body="Scan a library folder to find them."
      />
    );
  }
  return (
    <>
      {" "}
      <AlbumGrid label="Artists">
        {artists.map((a) => (
          <AlbumCard
            key={a.id}
            title={a.name}
            artist={plural(a.albumCount, "album", "albums")}
            artUrl={artworkUrl(a.artworkId)}
            onOpen={() => show(a.id)}
          />
        ))}
      </AlbumGrid>
      {next !== null && (
        <div ref={more} className="admin-row admin-row--center">
          <Button variant="ghost" disabled={loading} onClick={() => setOffset(next)}>
            {loading ? "Loading…" : `Show more (${(total - next).toLocaleString()} left)`}
          </Button>
        </div>
      )}
    </>
  );
}
