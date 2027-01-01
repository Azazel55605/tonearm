import { useState, type ReactNode } from "react";
import {
  ArtistMap,
  Artwork,
  SoundGraph,
  neighboursOf,
  type ArtistPoint,
  type MapPin,
} from "@tonearm/design";
import { artUrl, errorText, type Track } from "../bridge";
import { analysisHint, artistTracks, tracksOf } from "../ExploreView";
import { useListeningApi } from "../listening";
import { useTv } from "./context";
import { tvId } from "./nav";
import { TvError, useTvLoad } from "./parts";
import { tvPlayer } from "./player";

const PAGE = 100;

/** A list for the remote beside a picture that follows it. */
function Explore({
  title,
  hint,
  picture,
  children,
}: {
  title: string;
  hint: string;
  picture: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="tv-page tv-explore">
      <h1 className="tv-page__title">{title}</h1>
      <div className="tv-explore__list tv-scroll">{children}</div>
      <div className="tv-explore__picture">
        <div inert>{picture}</div>
        <p className="tv-hint">{hint}</p>
      </div>
    </div>
  );
}

function Row({
  id,
  title,
  detail,
  artworkId,
  initial,
  onFocus,
  onSelect,
}: {
  id: string;
  title: string;
  detail: string;
  artworkId: number | null;
  initial: boolean;
  onFocus: () => void;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      id={id}
      className="tv-track__main"
      data-tv-default={initial || undefined}
      onFocus={onFocus}
      onClick={onSelect}
    >
      <Artwork
        src={artUrl(artworkId, 128)}
        seed={title}
        alt=""
        loading="lazy"
        className="tv-track__art"
      />
      <span className="tv-track__text">
        <span className="tv-track__title">{title}</span>
        <span className="tv-track__artist">{detail}</span>
      </span>
    </button>
  );
}

/** Loads tracks and plays them; a second press while it loads does nothing. */
function usePlay() {
  const { say, push } = useTv();
  const [busy, setBusy] = useState(false);
  return (load: () => Promise<Track[]>) => {
    if (busy) return;
    setBusy(true);
    load()
      .then((tracks) => tvPlayer.play(tracks))
      .then(
        () => push({ name: "now" }),
        (e: unknown) => say(errorText(e)),
      )
      .finally(() => setBusy(false));
  };
}

const pinOf = (a: ArtistPoint): MapPin[] =>
  a.origin
    ? [
        {
          id: a.artistId,
          name: a.artist,
          place: a.origin.label,
          latitude: a.origin.latitude,
          longitude: a.origin.longitude,
        },
      ]
    : [];

export function TvMusicMap() {
  const { scope, say } = useTv();
  const api = useListeningApi(scope, true)?.discovery;
  const play = usePlay();
  const [focused, setFocused] = useState<number | null>(null);
  const [more, setMore] = useState<ArtistPoint[]>([]);
  const [loadingMore, setLoadingMore] = useState(false);
  const { data, error } = useTvLoad(async () => {
    if (!api) throw new Error("The music map needs the server.");
    return api.map({ limit: PAGE });
  }, scope);
  if (error) return <TvError message={error} />;
  if (!data || !api) return <div className="tv-page" aria-busy="true" />;
  if (!data.items.length) return <p className="tv-empty">No artists in this library yet.</p>;
  const items = [...data.items, ...more];
  const pins = items.flatMap(pinOf);
  const mapped = data.total - data.unknown;
  return (
    <Explore
      title="Music map"
      hint={
        mapped
          ? `${mapped.toLocaleString("en")} of ${data.total.toLocaleString("en")} ${data.total === 1 ? "artist is" : "artists are"} on the map.`
          : "No artist is on the map yet. They still play from the list."
      }
      picture={
        <ArtistMap
          pins={pins}
          selected={focused === null ? [] : [focused]}
          onSelect={() => undefined}
          follow
        />
      }
    >
      {items.map((a, i) => (
        <Row
          key={a.artistId}
          id={tvId("map", a.artistId)}
          title={a.artist}
          detail={a.origin?.label ?? "Not on the map"}
          artworkId={a.artworkId}
          initial={i === 0}
          onFocus={() => setFocused(a.artistId)}
          onSelect={() => play(() => artistTracks(api, a))}
        />
      ))}
      {items.length < data.total && (
        <button
          type="button"
          className="tv-pill"
          onClick={() => {
            if (loadingMore) return;
            setLoadingMore(true);
            api
              .map({ limit: PAGE, offset: items.length })
              .then(
                (page) => setMore((m) => [...m, ...page.items]),
                (e: unknown) => say(errorText(e)),
              )
              .finally(() => setLoadingMore(false));
          }}
        >
          {loadingMore ? "Loading…" : "Show more artists"}
        </button>
      )}
    </Explore>
  );
}

export function TvMusicUniverse() {
  const { scope } = useTv();
  const api = useListeningApi(scope, true)?.discovery;
  const play = usePlay();
  const [focused, setFocused] = useState<number | null>(null);
  // The same overview for as long as the page is open.
  const [seed] = useState(() => Math.floor(Math.random() * 2 ** 32));
  const { data, error } = useTvLoad(async () => {
    if (!api) throw new Error("The music universe needs the server.");
    return api.universe({ seed, limit: 48 });
  }, scope);
  if (error) return <TvError message={error} />;
  if (!data) return <div className="tv-page" aria-busy="true" />;
  if (!data.nodes.length)
    return <p className="tv-empty">No analysed tracks yet. {analysisHint(scope === "device")}</p>;
  const { analysed, total } = data.coverage;
  return (
    <Explore
      title="Music universe"
      hint={`Press OK to play a track and the ones that sound closest. ${analysed.toLocaleString("en")} of ${total.toLocaleString("en")} ${total === 1 ? "track" : "tracks"} analysed.`}
      picture={
        <SoundGraph
          universe={data}
          selected={focused}
          onSelect={() => undefined}
          art={(id) => artUrl(id, 128)}
        />
      }
    >
      {data.nodes.map((n, i) => (
        <Row
          key={n.trackId}
          id={tvId("universe", n.trackId)}
          title={n.title}
          detail={n.artist}
          artworkId={n.artworkId}
          initial={i === 0}
          onFocus={() => setFocused(n.trackId)}
          onSelect={() =>
            play(() =>
              tracksOf([n.trackId, ...neighboursOf(data, n.trackId).map((m) => m.trackId)]),
            )
          }
        />
      ))}
    </Explore>
  );
}
