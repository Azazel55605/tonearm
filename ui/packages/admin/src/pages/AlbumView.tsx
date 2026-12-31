import { useEffect, useState, type ReactNode } from "react";
import { AlbumEditions } from "./Editions";
import { DiscogsMatch } from "./Discogs";
import { AlbumLookup } from "./OnlineMetadata";
import { RecordingLookup } from "./Acoustid";
import { ArrowLeft } from "lucide-react";
import { Button, TrackList, TrackRow } from "@tonearm/design";
import {
  ApiError,
  api,
  artworkUrl,
  formatLength,
  trackFormat,
  type AlbumDetail,
  type Track,
} from "../api";

/** Cover, title and facts above a list of tracks: albums and album folders. */
export function AlbumHeader({
  artworkId,
  label,
  title,
  facts,
  actions,
}: {
  artworkId: number | null | undefined;
  label: string;
  title: string;
  facts: string;
  actions?: ReactNode;
}) {
  return (
    <header className="admin-album">
      {artworkId != null ? (
        <img className="admin-album__art" src={artworkUrl(artworkId, 384)} alt="" />
      ) : (
        <div className="admin-album__art" aria-hidden="true" />
      )}
      <div className="admin-album__text">
        <span className="ta-label">{label}</span>
        <h3 className="ta-headline">{title}</h3>
        <p className="ta-secondary">{facts}</p>
        {actions}
      </div>
    </header>
  );
}

export function trackRows(tracks: Track[]) {
  return tracks.map((t, i) => (
    <TrackRow
      key={t.id}
      index={t.trackNumber ?? i + 1}
      title={t.title}
      artist={`${t.artist.name} · ${t.fileName}`}
      durationSec={t.durationMs / 1000}
      format={trackFormat(t)}
      trailing={<RecordingLookup id={t.id} title={t.title} />}
    />
  ));
}

/** One album and its tracks, with a way back. */
export function AlbumView({
  id,
  backLabel,
  onBack,
  onOpenAlbum,
}: {
  id: number;
  backLabel: string;
  onBack: () => void;
  onOpenAlbum: (id: number) => void;
}) {
  const [album, setAlbum] = useState<AlbumDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    api.album(id).then(
      (a) => {
        if (live) setAlbum(a);
      },
      (e: unknown) => {
        if (live) setError(e instanceof ApiError ? e.message : String(e));
      },
    );
    return () => {
      live = false;
    };
  }, [id]);

  return (
    <div className="admin-stack">
      <div className="admin-row admin-row--start">
        <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={onBack}>
          {backLabel}
        </Button>
      </div>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {album && (
        <>
          <AlbumHeader
            artworkId={album.artwork?.id}
            label="Album"
            title={album.title}
            facts={[
              album.artist.name,
              album.year ? String(album.year) : null,
              `${album.trackCount} tracks`,
              formatLength(album.durationMs),
            ]
              .filter(Boolean)
              .join(" · ")}
          />
          <AlbumLookup
            key={album.id}
            id={album.id}
            onChanged={() =>
              void api.album(album.id).then(setAlbum, (err: Error) => setError(err.message))
            }
          />
          <DiscogsMatch key={`discogs-${album.id}`} albumId={album.id} title={album.title} />
          <AlbumEditions
            album={album}
            onChanged={() =>
              void api.album(album.id).then(setAlbum, (err: Error) => setError(err.message))
            }
            onOpenAlbum={onOpenAlbum}
            onGone={onBack}
          />
          <TrackList label={`Tracks on ${album.title}`}>{trackRows(album.tracks)}</TrackList>
        </>
      )}
    </div>
  );
}
