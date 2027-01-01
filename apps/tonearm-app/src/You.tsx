/** The You tab and its pages: favourites, history, stats, Discover and smart playlists. */
import { useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
import {
  Blend,
  CalendarDays,
  Download,
  Heart,
  History as HistoryIcon,
  Pencil,
  Play,
  Plus,
  QrCode,
  Shuffle,
  Sparkles,
  Trash2,
  Waves,
} from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Button,
  CountUp,
  Dialog,
  EmptyState,
  IconButton,
  ListeningBars,
  ListeningHours,
  RankedList,
  ScrollRow,
  Segmented,
  ShortcutRow,
  ShortcutTile,
  SmartRuleEditor,
  TrackList,
  TrackRow,
  emptyRules,
  listeningLength,
  ruleError,
  rulesError,
  trackCount,
  type MatchCount,
  type SmartRules,
  AlbumGridSkeleton,
  Artwork,
  TrackListSkeleton,
} from "@tonearm/design";
import {
  artUrl,
  errorText,
  formatBadge,
  trackArt,
  type Album,
  type Artist,
  type Track,
} from "./bridge";
import {
  ago,
  favouriteOf,
  groupByDay,
  listeningRhythm,
  timeOfDay,
  useFavourites,
  type FavouriteKind,
  type ListeningApi,
  type Mix,
  type MixSummary,
  type Period,
  type Play as PlayRecord,
  type SmartPlaylist,
  type Stats,
} from "./listening";
import {
  useDownloadStore,
  useDownloadMarks,
  useOpenDownloads,
  type DownloadEntry,
} from "./downloads";
import { useKeyed, usePersonal, type PersonalApi } from "./personalTools";
import type { PlaylistScope } from "./playlists";
import { useLibrarySource } from "./sources";
import type { Station } from "./radio";
import { PicksSection, RecipesSection, type DiscoverActions } from "./Discover";
import { StationsSection } from "./Stations";
import { ViewTools } from "./Views";
import { Head, Problem, TrackCover } from "./screens";
import { shuffled, useItemMenu } from "./ItemMenu";

type PlayTracks = (tracks: Track[], start: number) => void;

/** Loads once per key; `reload` runs it again. */
function useLoad<T>(load: (() => Promise<T>) | null, key: unknown[]) {
  const [state, setState] = useState<{ data: T | null; error: string | null }>({
    data: null,
    error: null,
  });
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!load) return;
    let live = true;
    load().then(
      (data) => live && setState({ data, error: null }),
      (e: unknown) => live && setState((s) => ({ data: s.data, error: errorText(e) })),
    );
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...key, tick]);
  return {
    ...state,
    set: (data: T) => setState({ data, error: null }),
    reload: () => setTick((t) => t + 1),
  };
}

const playsText = (n: number) => (n === 1 ? "1 play" : `${n.toLocaleString("en")} plays`);

/** A page title with the Server / This device switch beside it and actions on the right. */
function PageHead({
  title,
  picker,
  children,
}: {
  title: string;
  picker?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div className="app-library-head app-you-head">
      <div className="app-library-head__title">
        <Head title={title} />
        {picker}
      </div>
      {children && <div className="app-library-head__tools">{children}</div>}
    </div>
  );
}

// You tab (phones) ------------------------------------------------------------

export function YouScreen({
  title,
  picker,
  api,
  favouriteCount,
  onFavourites,
  onHistory,
  onMix,
  onNewSmart,
  onDiscover,
  onBuild,
  onAmbient,
  onCards,
  unread,
  playlists,
}: {
  /** The user's name and server, or "This device". */
  title: string;
  picker: ReactNode;
  /** Null offline for server music: mixes are shown dimmed. */
  api: ListeningApi | null;
  favouriteCount: number;
  onFavourites: () => void;
  onHistory: () => void;
  onMix: (m: MixSummary) => void;
  onNewSmart: () => void;
  /** Opens picks, recipes, stations, new music and tags. */
  onDiscover?: () => void;
  onBuild?: () => void;
  /** Opens the ambient sound mixer, which works without a server. */
  onAmbient?: () => void;
  /** Opens music cards, which need a server account. */
  onCards?: (() => void) | undefined;
  /** How much new music is unread, e.g. "12 new". */
  unread?: string | undefined;
  /** The playlist grid with New playlist. */
  playlists: ReactNode;
}) {
  const last = useLoad(api && (() => api.plays(undefined, 1)), [api]);
  const lastPlay = last.data?.plays[0];
  return (
    <div className="app-you">
      <Head title={title}>{picker}</Head>
      <ShortcutRow label="Your music">
        <ShortcutTile
          icon={<Heart size={20} />}
          title="Favourites"
          meta={trackCount(favouriteCount)}
          onOpen={onFavourites}
        />
        <ShortcutTile
          icon={<HistoryIcon size={20} />}
          title="History"
          meta={lastPlay ? ago(lastPlay.startedAt) : undefined}
          onOpen={onHistory}
        />
        {onDiscover && (
          <ShortcutTile
            icon={<Sparkles size={20} />}
            title="Discover"
            meta={unread ? undefined : "Picks, new music and tags"}
            badge={unread}
            onOpen={onDiscover}
          />
        )}
        {onAmbient && (
          <ShortcutTile
            icon={<Waves size={20} />}
            title="Ambient sound"
            meta="Works offline"
            onOpen={onAmbient}
          />
        )}
        {onCards && (
          <ShortcutTile
            icon={<QrCode size={20} />}
            title="Music cards"
            meta="Print or tap to play"
            onOpen={onCards}
          />
        )}
      </ShortcutRow>
      <section aria-labelledby="you-mixes" className="app-you__section">
        <h2 id="you-mixes" className="ta-title">
          Mixes
        </h2>
        <div className="app-discover__buttons">
          {onBuild && (
            <Button icon={<Blend size={16} />} disabled={!api} onClick={onBuild}>
              Build a mix
            </Button>
          )}
        </div>
        <MixRow api={api} onOpen={onMix} onNew={onNewSmart} />
      </section>
      <section aria-label="Playlists" className="app-you__section">
        {playlists}
      </section>
    </div>
  );
}

function KeepOffline({ id, title, tracks }: { id?: string; title: string; tracks: Track[] }) {
  const store = useDownloadStore();
  const source = useLibrarySource();
  const open = useOpenDownloads();
  const marks = useDownloadMarks();
  const [problem, setProblem] = useState("");
  if (!store.account || source.kind !== "server") return null;
  const key = id ? `mix:${id}` : "favourites";
  const entry = store.entry(key);
  const files = tracks.filter((t) => !t.provider && t.id > 0 && t.fileSize > 0);
  const add = () => {
    setProblem("");
    void store
      .add(
        {
          key,
          kind: id ? "mix" : "favourites",
          title,
          subtitle: "Kept up to date",
          seed: key,
          artworkId: files[0]?.artworkId ?? null,
        },
        files,
      )
      .catch((e: unknown) => setProblem(errorText(e)));
  };
  return (
    <>
      <Button icon={<Download size={16} />} onClick={entry ? () => open?.() : add}>
        {entry ? (marks.done.has(key) ? "Kept offline" : "View download") : "Keep offline"}
      </Button>
      {tracks.some((t) => t.provider) && (
        <span className="ta-secondary">Only files in your server library can be downloaded.</span>
      )}
      {problem && <Problem message={problem} />}
    </>
  );
}

/** Rotating downloads keep their whole key as the ID: they're only on this device. */
const isRotating = (id: string) => id.startsWith("dynamic:");

function savedSummary(entry: DownloadEntry, count: number): MixSummary {
  const id = isRotating(entry.key) ? entry.key : entry.key.slice(4);
  return {
    id,
    name: entry.title,
    kind: id.startsWith("smart-") ? "smart" : "mix",
    description: "Downloaded",
    durationMs: 0,
    trackCount: count,
    artworkIds: entry.artworkId === null ? [] : [entry.artworkId],
  };
}
function useMixes(api: ListeningApi | null) {
  const store = useDownloadStore();
  const marks = useDownloadMarks();
  // A tag that was changed or merged can change what a smart playlist finds.
  const version = usePersonal()?.version;
  const remote = useLoad(api && (() => api.mixes()), [api, version]);
  if (api) return remote;
  const data = store
    .getSnapshot()
    .entries.filter((e) => e.kind === "mix")
    .map((e) => savedSummary(e, e.tracks.filter((t) => marks.tracks.has(t.id)).length))
    .filter((m) => m.trackCount);
  return { data, error: null };
}

function MixCard({ mix, onOpen }: { mix: MixSummary; onOpen: () => void }) {
  return (
    <AlbumCard
      title={mix.name}
      artist={trackCount(mix.trackCount)}
      artUrl={artUrl(mix.artworkIds[0], 384)}
      badge={mix.kind === "smart" ? "Smart" : "Mix"}
      onOpen={onOpen}
    />
  );
}

function MixRow({
  api,
  onOpen,
  onNew,
}: {
  api: ListeningApi | null;
  onOpen: (m: MixSummary) => void;
  onNew: () => void;
}) {
  const mixes = useMixes(api);
  if (!api && !mixes.data?.length) return <p className="ta-secondary">No downloaded mixes</p>;
  if (mixes.error) return <Problem message={mixes.error} />;
  // Render once loaded: the row snaps to its first child, and mixes arriving in
  // front of New smart playlist would leave the row scrolled to the end.
  if (!mixes.data) return <div className="app-mixes-loading" aria-busy="true" />;
  return (
    <ScrollRow label="Mixes">
      {mixes.data.map((m) => (
        <MixCard key={m.id} mix={m} onOpen={() => onOpen(m)} />
      ))}
      {api && (
        <Button variant="ghost" icon={<Plus size={16} />} onClick={onNew}>
          New smart playlist
        </Button>
      )}
    </ScrollRow>
  );
}

/** Daily picks, every mix and smart playlist, recipes and stations. */
export function DiscoverScreen({
  api,
  onOpen,
  onNewSmart,
  radio,
  discover,
}: {
  api: ListeningApi | null;
  onOpen: (m: MixSummary) => void;
  onNewSmart: () => void;
  /** Saved stations: whether the player takes commands, and how to start one. */
  radio?: { ready: boolean; blocked?: boolean; play: (station: Station) => void };
  discover?: DiscoverActions;
}) {
  const mixes = useMixes(api);
  return (
    <>
      <ViewTools>
        {discover && (
          <Button
            variant="primary"
            icon={<Blend size={16} />}
            disabled={!api}
            onClick={() => discover.onBuild()}
          >
            Build a mix
          </Button>
        )}
        <Button icon={<Plus size={16} />} onClick={onNewSmart} disabled={!api}>
          New smart playlist
        </Button>
      </ViewTools>
      {!api && discover && (
        <p className="ta-secondary">Connect to the server for your picks, recipes and stations.</p>
      )}
      {api && discover && (
        <PicksSection
          api={api.discovery}
          onPlay={discover.onPlay}
          onBuild={(mode) => discover.onBuild(mode)}
        />
      )}
      {api && discover?.listenBrainz}
      <h2 className="ta-title app-discover__title">Mixes</h2>
      {!api && !mixes.data?.length ? (
        <EmptyState
          icon={<Download size={22} />}
          title="No downloaded mixes"
          body="Keep a mix offline while you're connected to play it without the server."
        />
      ) : mixes.error ? (
        <Problem message={mixes.error} />
      ) : mixes.data?.length === 0 ? (
        <EmptyState
          icon={<Blend size={22} />}
          title="No mixes yet"
          body="Play some music, add favourites or make a smart playlist."
        />
      ) : (
        <AlbumGrid label="Mixes">
          {(mixes.data ?? []).map((m) => (
            <MixCard key={m.id} mix={m} onOpen={() => onOpen(m)} />
          ))}
        </AlbumGrid>
      )}
      {api && discover && (
        <RecipesSection
          key={`recipes-${discover.version}`}
          api={api.discovery}
          onPlay={discover.onPlay}
          onOpen={discover.onRecipe}
        />
      )}
      {radio && (api || !discover) && (
        <StationsSection
          api={api?.radio ?? null}
          ready={radio.ready}
          blocked={radio.blocked}
          cards={!!discover?.cards}
          onPlay={radio.play}
        />
      )}
      {api && discover?.scheduled}
    </>
  );
}

// Favourites ------------------------------------------------------------------

const EMPTY: Record<FavouriteKind, { title: string; body: string }> = {
  track: { title: "No favourite tracks yet", body: "Select the heart on a track to add it." },
  album: { title: "No favourite albums yet", body: "Select the heart on an album to add it." },
  artist: { title: "No favourite artists yet", body: "Select the heart on an artist to add it." },
};

export function FavouritesScreen({
  api,
  picker,
  onPlay,
  onAlbum,
  onArtist,
}: {
  api: ListeningApi | null;
  picker?: ReactNode;
  onPlay: PlayTracks;
  onAlbum: (a: Album) => void;
  onArtist: (a: Artist) => void;
}) {
  const [kind, setKind] = useState<FavouriteKind>("track");
  const store = useFavourites();
  const menu = useItemMenu();
  const source = useLibrarySource();
  const downloads = useDownloadStore();
  const items = useLoad(async () => {
    if (api) return api.favourites<Track | Album | Artist>(kind);
    const files = await source.search("");
    const list = kind === "track" ? files.tracks : kind === "album" ? files.albums : files.artists;
    const saved =
      kind === "track" && downloads.entry("favourites")
        ? await downloads.playable("favourites")
        : null;
    return {
      items: (saved ?? list.filter((t) => store?.isOn(kind, t.id))).map((item) => ({
        item,
        addedAt: 0,
      })),
    };
  }, [api, source, downloads, kind, store?.getVersion()]);
  const list = (items.data?.items ?? []).map((f) => f.item);
  return (
    <>
      <PageHead title="Favourites" picker={picker} />
      {/* One row: what is shown, then what to do with it, the most used first. */}
      <div className="app-favourites__bar">
        <Segmented
          label="Favourites"
          options={[
            { value: "track", label: "Tracks" },
            { value: "album", label: "Albums" },
            { value: "artist", label: "Artists" },
          ]}
          value={kind}
          onChange={setKind}
        />
        {kind === "track" && list.length > 0 && (
          <div className="app-favourites__actions">
            <Button
              variant="primary"
              icon={<Play size={16} />}
              onClick={() => onPlay(list as Track[], 0)}
            >
              Play
            </Button>
            <Button
              icon={<Shuffle size={16} />}
              onClick={() => onPlay(shuffled(list as Track[]), 0)}
            >
              Shuffle
            </Button>
            <KeepOffline title="Favourite tracks" tracks={list as Track[]} />
          </div>
        )}
      </div>
      {items.error && <Problem message={items.error} />}
      {!items.data && !items.error ? (
        kind === "track" ? (
          <TrackListSkeleton label="Loading favourites…" />
        ) : (
          <AlbumGridSkeleton label="Loading favourites…" />
        )
      ) : items.data && list.length === 0 ? (
        <EmptyState icon={<Heart size={22} />} {...EMPTY[kind]} />
      ) : kind === "track" ? (
        <>
          <TrackList label="Favourite tracks">
            {(list as Track[]).map((t, i, all) => (
              <TrackRow
                key={t.id}
                artwork={<TrackCover track={t} />}
                title={t.title}
                artist={t.artist.name}
                durationSec={t.durationMs / 1000}
                format={formatBadge(t.format)}
                favourite={favouriteOf(store, "track", t.id)}
                onPlay={() => onPlay(all as Track[], i)}
                onMenu={
                  menu
                    ? (at) =>
                        menu.open({ kind: "track", track: t, list: all as Track[], index: i }, at)
                    : undefined
                }
              />
            ))}
          </TrackList>
        </>
      ) : kind === "album" ? (
        <AlbumGrid label="Favourite albums">
          {(list as Album[]).map((a) => (
            <AlbumCard
              key={a.id}
              title={a.title}
              artist={a.artist.name}
              artUrl={artUrl(a.artwork?.id, 384)}
              onOpen={() => onAlbum(a)}
              onMenu={menu ? (at) => menu.open({ kind: "album", album: a }, at) : undefined}
              onPlay={menu ? () => menu.play({ kind: "album", album: a }) : undefined}
            />
          ))}
        </AlbumGrid>
      ) : (
        <AlbumGrid label="Favourite artists">
          {(list as Artist[]).map((a) => (
            <AlbumCard
              key={a.id}
              title={a.name}
              artist=""
              artUrl={artUrl(a.artworkId, 384)}
              onOpen={() => onArtist(a)}
              onMenu={menu ? (at) => menu.open({ kind: "artist", artist: a }, at) : undefined}
              onPlay={menu ? () => menu.play({ kind: "artist", artist: a }) : undefined}
            />
          ))}
        </AlbumGrid>
      )}
    </>
  );
}

// History ---------------------------------------------------------------------

export function HistoryScreen({
  api,
  paused,
  onResume,
  onPlay,
}: {
  api: ListeningApi | null;
  paused: boolean;
  onResume: () => void;
  onPlay: PlayTracks;
}) {
  const [plays, setPlays] = useState<PlayRecord[]>([]);
  const [next, setNext] = useState<number | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);
  const loading = useRef(false);
  const more = (before?: number) => {
    if (!api || loading.current) return;
    loading.current = true;
    api.plays(before).then(
      (page) => {
        setPlays((p) => (before === undefined ? page.plays : [...p, ...page.plays]));
        setNext(page.next);
        loading.current = false;
      },
      (e: unknown) => {
        setError(errorText(e));
        loading.current = false;
      },
    );
  };
  useEffect(() => more(), [api]); // eslint-disable-line react-hooks/exhaustive-deps
  const remove = (p: PlayRecord) =>
    api?.removePlay(p.id).then(
      () => setPlays((all) => all.filter((x) => x.id !== p.id)),
      (e: unknown) => setError(errorText(e)),
    );
  const clear = () => {
    setConfirm(false);
    api?.clearPlays().then(
      () => {
        setPlays([]);
        setNext(null);
      },
      (e: unknown) => setError(errorText(e)),
    );
  };
  return (
    <>
      <ViewTools>
        <Button
          icon={<Trash2 size={16} />}
          disabled={!api || plays.length === 0}
          onClick={() => setConfirm(true)}
        >
          Clear history…
        </Button>
      </ViewTools>
      {paused && (
        <p className="app-you__paused">
          History is paused on this device{" "}
          <Button variant="ghost" onClick={onResume}>
            Resume
          </Button>
        </p>
      )}
      {error && <Problem message={error} />}
      {api && next === undefined && !error && <TrackListSkeleton label="Loading history…" />}
      {next !== undefined && plays.length === 0 && (
        <EmptyState
          icon={<HistoryIcon size={22} />}
          title="No plays yet"
          body="What you play shows up here."
        />
      )}
      {groupByDay(plays).map((g) => (
        <section key={g.label} className="app-you__day" aria-label={g.label}>
          <h2 className="ta-title">{g.label}</h2>
          <TrackList label={`Played ${g.label}`}>
            {g.plays.map((p) => (
              <TrackRow
                key={p.id}
                artwork={
                  p.track ? (
                    <TrackCover track={p.track} />
                  ) : (
                    <Artwork seed={p.title} alt="" size={40} />
                  )
                }
                title={p.track?.title ?? p.title}
                artist={
                  p.track
                    ? `${p.track.artist.name} · ${timeOfDay(p.startedAt)}`
                    : `Not in the library · ${timeOfDay(p.startedAt)}`
                }
                durationSec={(p.track?.durationMs ?? 0) / 1000}
                onPlay={p.track ? () => onPlay([p.track as Track], 0) : undefined}
                trailing={
                  <IconButton
                    size="sm"
                    label={`Remove ${p.track?.title ?? p.title} from history`}
                    icon={<Trash2 size={16} />}
                    onClick={() => void remove(p)}
                  />
                }
              />
            ))}
          </TrackList>
        </section>
      ))}
      {next != null && (
        <Button variant="ghost" onClick={() => more(next)}>
          Show older plays
        </Button>
      )}
      <Dialog
        open={confirm}
        onClose={() => setConfirm(false)}
        title="Clear history?"
        actions={
          <>
            <Button onClick={() => setConfirm(false)}>Keep history</Button>
            <Button variant="primary" onClick={clear}>
              Clear history
            </Button>
          </>
        }
      >
        <p>Clear all listening history? Play counts, stats and mixes start again.</p>
      </Dialog>
    </>
  );
}

// Stats -----------------------------------------------------------------------

const PERIODS: { value: Period; label: string }[] = [
  { value: "week", label: "Week" },
  { value: "month", label: "Month" },
  { value: "year", label: "Year" },
  { value: "all", label: "All time" },
];

export function StatsScreen({
  onRecap,
  api,
  onPlay,
  onArtist,
  onAlbum,
}: {
  api: ListeningApi | null;
  /** Opens the annual recap; only the online server library has one. */
  onRecap?: (() => void) | undefined;
  onPlay: PlayTracks;
  onArtist: (a: Artist) => void;
  onAlbum: (a: Album) => void;
}) {
  const [period, setPeriod] = useState<Period>("week");
  const stats = useLoad<Stats>(api && (() => api.stats(period)), [api, period]);
  const s = stats.data;
  const rhythm = useMemo(() => (s?.hours ? listeningRhythm(s.hours, s.period) : null), [s]);
  return (
    <>
      <ViewTools>
        {onRecap && (
          <Button icon={<CalendarDays size={16} />} onClick={onRecap}>
            Annual recap
          </Button>
        )}
      </ViewTools>
      <Segmented label="Period" options={PERIODS} value={period} onChange={setPeriod} />
      {stats.error && <Problem message={stats.error} />}
      {s && (
        <>
          <dl className="app-you__totals">
            <div>
              <dt className="ta-label">Listening time</dt>
              <dd className="ta-headline">
                <CountUp value={s.listenedMs} format={listeningLength} />
              </dd>
            </div>
            <div>
              <dt className="ta-label">Plays</dt>
              <dd className="ta-headline">
                <CountUp value={s.plays} format={(n) => n.toLocaleString("en")} />
              </dd>
            </div>
          </dl>
          {rhythm && s.plays > 0 && (
            <div className="app-you__rhythm" key={s.period}>
              <ListeningBars
                title={
                  s.period === "all"
                    ? "The last 12 months"
                    : s.period === "year"
                      ? "Listening by month"
                      : "Listening by day"
                }
                bars={rhythm.bars}
              />
              <ListeningHours
                title={
                  s.period === "all" ? "Hours of the week, last 12 months" : "Hours of the week"
                }
                week={rhythm.week}
              />
            </div>
          )}
          <div className="app-you__tops">
            <section aria-labelledby="top-artists">
              <h2 id="top-artists" className="ta-title">
                Top artists
              </h2>
              <RankedList
                label="Top artists"
                items={s.artists.map((r) => ({
                  key: `${r.artist.id}`,
                  title: r.artist.name,
                  art: (
                    <span data-round="">
                      <Artwork
                        src={artUrl(r.artist.artworkId, 96)}
                        seed={r.artist.name}
                        alt=""
                        size={44}
                      />
                    </span>
                  ),
                  count: playsText(r.plays),
                  onOpen: () => onArtist(r.artist),
                }))}
              />
            </section>
            <section aria-labelledby="top-albums">
              <h2 id="top-albums" className="ta-title">
                Top albums
              </h2>
              <RankedList
                label="Top albums"
                items={s.albums.map((r) => ({
                  key: `${r.album.id}`,
                  title: r.album.title,
                  subtitle: r.album.artist.name,
                  art: (
                    <Artwork
                      src={artUrl(r.album.artwork?.id, 96)}
                      seed={`${r.album.artist.name} — ${r.album.title}`}
                      alt=""
                      size={44}
                    />
                  ),
                  count: playsText(r.plays),
                  onOpen: () => onAlbum(r.album),
                }))}
              />
            </section>
            <section aria-labelledby="top-tracks">
              <h2 id="top-tracks" className="ta-title">
                Top tracks
              </h2>
              <RankedList
                label="Top tracks"
                items={s.tracks.map((r) => ({
                  key: `${r.track.id}`,
                  title: r.track.title,
                  subtitle: r.track.artist.name,
                  art: (
                    <Artwork
                      src={trackArt(r.track, 96)}
                      seed={`${r.track.artist.name} — ${r.track.album.name}`}
                      alt=""
                      size={44}
                    />
                  ),
                  count: playsText(r.plays),
                  onOpen: () => onPlay([r.track], 0),
                }))}
              />
            </section>
          </div>
        </>
      )}
    </>
  );
}

// Mix page --------------------------------------------------------------------

export function MixScreen({
  api,
  id,
  onPlay,
  onSave,
  onEdit,
  onDelete,
}: {
  api: ListeningApi | null;
  id: string;
  onPlay: PlayTracks;
  /** Opens the name dialog with this suggestion (the page adds today's date). */
  onSave: (name: string, tracks: Track[]) => Promise<void> | void;
  onEdit: (smartId: string) => void;
  onDelete: (smartId: string, name: string) => void;
}) {
  const downloads = useDownloadStore();
  const marks = useDownloadMarks();
  const version = usePersonal()?.version;
  const mix = useLoad<Mix>(async () => {
    if (api && !isRotating(id)) return api.mix(id);
    const entry = downloads.entry(isRotating(id) ? id : `mix:${id}`);
    if (!entry) throw new Error("This mix isn't downloaded.");
    const tracks = await downloads.playable(entry.key);
    const summary = savedSummary(entry, tracks.length);
    summary.durationMs = tracks.reduce((ms, t) => ms + t.durationMs, 0);
    return { mix: summary, tracks };
  }, [api, id, downloads, api && !isRotating(id) ? null : marks, version]);
  const store = useFavourites();
  const menu = useItemMenu();
  if (mix.error) return <Problem message={mix.error} />;
  if (!mix.data) return null;
  const { mix: m, tracks } = mix.data;
  const smartId = m.kind === "smart" ? m.id.replace(/^smart-/, "") : null;
  return (
    <>
      <Head label={m.kind === "smart" ? "Smart playlist" : "Mix"} title={m.name}>
        <p className="ta-secondary">
          {m.description} · {trackCount(m.trackCount)} · {listeningLength(m.durationMs)}
        </p>
      </Head>
      <div className="app-actions">
        <Button
          variant="primary"
          icon={<Play size={16} />}
          disabled={!tracks.length}
          onClick={() => onPlay(tracks, 0)}
        >
          Play
        </Button>
        <Button
          icon={<Shuffle size={16} />}
          disabled={!tracks.length}
          onClick={() => onPlay(shuffled(tracks), 0)}
        >
          Shuffle
        </Button>
        {!isRotating(m.id) && <KeepOffline id={m.id} title={m.name} tracks={tracks} />}
        {api && (
          <Button disabled={!tracks.length} onClick={() => void onSave(m.name, tracks)}>
            Save as playlist
          </Button>
        )}
        {api && smartId && (
          <>
            <Button variant="ghost" icon={<Pencil size={16} />} onClick={() => onEdit(smartId)}>
              Edit rules…
            </Button>
            <Button
              variant="ghost"
              icon={<Trash2 size={16} />}
              onClick={() => onDelete(smartId, m.name)}
            >
              Delete smart playlist…
            </Button>
          </>
        )}
      </div>
      <TrackList label={m.name}>
        {tracks.map((t, i) => (
          <TrackRow
            key={`${t.id}-${i}`}
            title={t.title}
            artist={t.artist.name}
            durationSec={t.durationMs / 1000}
            format={formatBadge(t.format)}
            favourite={favouriteOf(store, "track", t.id)}
            onPlay={() => onPlay(tracks, i)}
            onMenu={
              menu
                ? (at) => menu.open({ kind: "track", track: t, list: tracks, index: i }, at)
                : undefined
            }
          />
        ))}
      </TrackList>
    </>
  );
}

// Smart playlist editor -------------------------------------------------------

export function SmartEditor({
  api,
  editing,
  scope = "server",
  codecs,
  sampleRates,
  onClose,
  onSaved,
}: {
  api: ListeningApi;
  /** The library the rules search, for its tags. */
  scope?: PlaylistScope;
  /** Null for a new one. */
  editing: SmartPlaylist | null;
  codecs: string[];
  sampleRates: number[];
  onClose: () => void;
  onSaved: (s: SmartPlaylist) => void;
}) {
  const personal = usePersonal()?.api(scope) ?? null;
  const tags = useKeyed(personal && `tags/${scope}`, () => (personal as PersonalApi).tags());
  const [name, setName] = useState(editing?.name ?? "");
  const [nameError, setNameError] = useState<string | null>(null);
  const [rules, setRules] = useState<SmartRules>(editing?.rules ?? emptyRules());
  // The count belongs to the rules it was made for; older counts aren't shown.
  const [counted, setCounted] = useState<{ rules: SmartRules; count: MatchCount } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const invalid = rulesError(rules) !== null || rules.rules.some((r) => ruleError(r) !== null);
  useEffect(() => {
    if (invalid) return;
    let live = true;
    const t = setTimeout(() => {
      api.preview(rules).then(
        (count) => live && setCounted({ rules, count }),
        () => {},
      );
    }, 300);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [api, rules, invalid]);
  const submit = (e?: FormEvent) => {
    e?.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) return setNameError("Enter a name for this smart playlist.");
    setSaving(true);
    (editing ? api.updateSmart(editing.id, trimmed, rules) : api.createSmart(trimmed, rules)).then(
      onSaved,
      (err: unknown) => {
        setSaving(false);
        setError(errorText(err));
      },
    );
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={editing ? "Edit smart playlist" : "New smart playlist"}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            type="submit"
            form="app-smart-form"
            disabled={saving || invalid}
          >
            Save
          </Button>
        </>
      }
    >
      <form id="app-smart-form" onSubmit={submit}>
        <SmartRuleEditor
          name={name}
          onName={(n) => {
            setName(n);
            setNameError(null);
          }}
          nameError={nameError}
          rules={rules}
          onRules={setRules}
          codecs={codecs}
          sampleRates={sampleRates}
          tags={tags.data ?? undefined}
          count={counted?.rules === rules ? counted.count : null}
        />
        {error && <Problem message={error} />}
      </form>
    </Dialog>
  );
}
