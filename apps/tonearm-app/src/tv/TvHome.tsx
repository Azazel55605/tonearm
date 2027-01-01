import { Download, Play, RotateCcw } from "lucide-react";
import { Artwork } from "@tonearm/design";
import { errorText, type ServerInfo, type Track } from "../bridge";
import { connect } from "../connectBridge";
import { useDevice } from "../device";
import { TvDeviceFolders } from "./TvDeviceFolders";
import { useTv } from "./context";
import { tvDownloads, tvTrackArt, tvLibrary } from "./library";
import { tvId } from "./nav";
import { TvError, TvRow, TvTile, useTvLoad } from "./parts";
import { tvPlayer } from "./player";

function ContinueCard() {
  const { playback, push, say } = useTv();
  const track = playback?.current;
  if (!track) return null;
  const playing = playback.state === "playing";
  return (
    <button
      type="button"
      id="tv-home-continue"
      className="tv-hero"
      data-tv-default
      onClick={() => {
        if (!playing) tvPlayer.transport("play").catch((e: unknown) => say(errorText(e)));
        push({ name: "now" });
      }}
    >
      <Artwork
        src={tvTrackArt(track, "tile")}
        seed={`${track.artist.name} — ${track.album.name}`}
        alt=""
        className="tv-hero__art"
      />
      <span className="tv-hero__text">
        <span className="tv-hero__label">{playing ? "Now playing" : "Continue playing"}</span>
        <span className="tv-hero__title">{track.title}</span>
        <span className="tv-hero__subtitle">
          {track.artist.name} · {track.album.name}
        </span>
      </span>
      <Play aria-hidden="true" size={28} className="tv-hero__icon" />
    </button>
  );
}

/** The queue this account saved on another Tonearm player. */
function ResumeCard() {
  const { push, say } = useTv();
  const { data } = useTvLoad(() => connect.list().then((d) => d.resume), "resume");
  if (!data) return null;
  const saved = new Date(data.savedAt).toLocaleString(undefined, {
    weekday: "short",
    hour: "numeric",
    minute: "2-digit",
  });
  return (
    <button
      type="button"
      id="tv-home-resume"
      className="tv-hero tv-hero--quiet"
      onClick={() =>
        connect.resume(data.queue).then(
          () => push({ name: "now" }),
          (e: unknown) => say(errorText(e)),
        )
      }
    >
      <RotateCcw aria-hidden="true" size={28} className="tv-hero__icon" />
      <span className="tv-hero__text">
        <span className="tv-hero__label">Pick up where you left off</span>
        <span className="tv-hero__title">
          {data.queue.ids.length} {data.queue.ids.length === 1 ? "track" : "tracks"} saved {saved}
        </span>
      </span>
    </button>
  );
}

function RecentlyAdded() {
  const { scope, push, playback } = useTv();
  // Continue playing comes first; wait for the player before choosing a start.
  const startHere = !!playback && !playback.current;
  const device = useDevice();
  const revision = device.scan ? "scanning" : device.catalogRevision;
  const { data, error } = useTvLoad(
    () => tvLibrary(scope).albums("added", 0, 12),
    `${scope}/${revision}`,
  );
  const emptyDevice = device.loaded && !device.folders.some((folder) => folder.trackCount > 0);
  if (scope === "device" && (error || (data ? !data.items.length : emptyDevice))) {
    return (
      <>
        <TvDeviceFolders initial={!playback?.current} />
        {error && <TvError message={error} />}
      </>
    );
  }
  if (error) return <TvError message={error} />;
  if (data && !data.items.length) {
    return (
      <p className="tv-empty">No music yet. Albums appear here once the library is scanned.</p>
    );
  }
  if (!data) return null;
  return (
    <TvRow title="Recently added" id="tv-home-added">
      {data.items.map((album, i) => (
        <TvTile
          key={album.id}
          initial={i === 0 && startHere}
          id={tvId("home-added", album.id)}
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
      ))}
    </TvRow>
  );
}

function RecentlyPlayed() {
  const { scope, say } = useTv();
  const { data } = useTvLoad(() => tvLibrary(scope).recent(undefined, 24), scope);
  // History keeps plays of tracks that have since been removed; skip those.
  const tracks: Track[] = [];
  const seen = new Set<number>();
  for (const play of data?.plays ?? []) {
    if (play.track && !seen.has(play.track.id)) {
      seen.add(play.track.id);
      tracks.push(play.track);
    }
  }
  if (!tracks.length) return null;
  return (
    <TvRow title="Recently played" id="tv-home-played">
      {tracks.slice(0, 12).map((track, i) => (
        <TvTile
          key={track.id}
          id={tvId("home-played", track.id)}
          title={track.title}
          subtitle={track.artist.name}
          artworkId={track.artworkId}
          seed={`${track.artist.name} — ${track.album.name}`}
          onSelect={() => tvPlayer.play(tracks, i).catch((e: unknown) => say(errorText(e)))}
        />
      ))}
    </TvRow>
  );
}

export function TvHome({ session }: { session: ServerInfo | null | undefined }) {
  const { scope, push, playback } = useTv();
  return (
    <div className="tv-page tv-scroll">
      <h1 className="tv-visually-hidden">Home</h1>
      <div className="tv-heroes">
        <ContinueCard />
        {scope === "server" && session && <ResumeCard />}
        {session?.offlineMode && (
          <button
            type="button"
            id="tv-home-downloads"
            className="tv-hero tv-hero--quiet"
            data-tv-default={!playback?.current || undefined}
            onClick={() =>
              push({
                name: "collection",
                collection: tvDownloads(session),
                header: { title: "Downloads" },
              })
            }
          >
            <Download className="tv-hero__icon" aria-hidden="true" size={28} />
            <span className="tv-hero__text">
              <span className="tv-hero__title">Downloads</span>
              <span className="tv-hero__subtitle">Saved from your server</span>
            </span>
          </button>
        )}
      </div>
      <RecentlyAdded />
      <RecentlyPlayed />
    </div>
  );
}
