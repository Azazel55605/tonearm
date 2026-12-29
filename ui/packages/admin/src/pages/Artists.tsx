import { useEffect, useState } from "react";
import { ArrowLeft } from "lucide-react";
import { AlbumCard, AlbumGrid, Button, EmptyState } from "@tonearm/design";
import { ApiError, api, artworkUrl, type Artist, type ArtistDetail } from "../api";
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

  useEffect(() => {
    api.artists().then(
      (p) => setArtists(p.items),
      (e: unknown) => setError(e instanceof ApiError ? e.message : String(e)),
    );
  }, []);

  const show = (id: number) => {
    api
      .artist(id)
      .then(setOpen, (e: unknown) => setError(e instanceof ApiError ? e.message : String(e)));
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
    return <EmptyState title="No artists yet" body="Scan a library folder to find them." />;
  }
  return (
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
  );
}
