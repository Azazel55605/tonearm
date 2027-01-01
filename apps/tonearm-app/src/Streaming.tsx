/**
 * The Streaming library: streaming services, radio, the Internet Archive and
 * ambient sound through the server, beside the Server and This device
 * libraries. Music here is streamed only: no downloads, file playlists or
 * folders. See docs/providers-app-ui.md and docs/phase-12-providers.md.
 */
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Play, Radio, Search as SearchIcon, Shuffle, ListMusic } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Button,
  Dialog,
  EmptyState,
  Glass,
  SelectField,
  Tabs,
  TextField,
  TrackList,
  AlbumGridSkeleton,
  TrackListSkeleton,
} from "@tonearm/design";
import { artUrl, errorText, type Track } from "./bridge";
import { useItemMenu } from "./ItemMenu";
import { useFavourites } from "./listening";
import { ArchiveAttribution, CopyLink } from "./Attribution";
import { integrations } from "./integrations";
import { PodcastsHome } from "./Podcasts";
import { useSnapshot } from "./useSnapshot";
import {
  ARD_NOTICE_URL,
  collectionName,
  formatName,
  hasAccountSettings,
  hasQualities,
  isBroadcaster,
  kindName,
  notReadyText,
  placeLabel,
  providerApi,
  providerName,
  providerOn,
  providerReady,
  rememberSources,
  type AppProvider,
  type ProviderItem,
  type ProviderPlace,
  type ProviderStatus,
  type SearchGroup,
} from "./providers";
import { Head, trackRows } from "./screens";

interface PlayProps {
  currentId: number | null;
  onPlay: (tracks: Track[], start: number) => void;
  onQueue?: ((tracks: Track[], where: "next" | "end") => void) | undefined;
}

type OpenPlace = (place: ProviderPlace) => void;

const shuffled = <T,>(list: T[]) => {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [out[i], out[j]] = [out[j] as T, out[i] as T];
  }
  return out;
};

/** Playable songs in order, repeats kept, for playing from a list. */
const songsOf = (items: ProviderItem[]) =>
  items.flatMap((i) => (i.kind === "track" && i.track ? [i.track] : []));

const placeOf = (item: ProviderItem): ProviderPlace => ({
  provider: item.provider,
  kind: item.kind,
  id: item.id,
  title: item.title,
  subtitle: item.subtitle,
  ...(item.source ? { source: item.source } : {}),
});

/** ARD stations can be limited to their region, as seen from the server. */
function ArdNotice() {
  return (
    <div className="app-provider-notice">
      <p className="ta-secondary">
        Some ARD stations only play in their own region, and the broadcaster sees where your server
        is. A station that doesn’t start may also be off the air.
      </p>
      <CopyLink url={ARD_NOTICE_URL} label="Copy ARD’s help link" />
    </div>
  );
}

const longDate = new Intl.DateTimeFormat(undefined, {
  day: "numeric",
  month: "short",
  year: "numeric",
});

/** Pages of a place, appended with Load more. Restarts when the place changes. */
function useProviderPages(place: ProviderPlace) {
  const key = JSON.stringify([place.provider, place.kind, place.id ?? null, place.format ?? null]);
  const [state, setState] = useState<{
    key: string;
    items: ProviderItem[];
    next: string | null;
    error: string | null;
    loading: boolean;
  }>({ key, items: [], next: null, error: null, loading: true });
  const [cursor, setCursor] = useState<{ key: string; value: string } | null>(null);
  const current = state.key === key ? state : null;
  if (!current) {
    setState({ key, items: [], next: null, error: null, loading: true });
  }
  const at = cursor?.key === key ? cursor.value : undefined;
  useEffect(() => {
    let live = true;
    // The only search with pages: a listener's own podcasts.
    const load =
      place.provider === "podcasts" && place.kind === "search"
        ? providerApi.searchPodcasts(place.id ?? "", at)
        : providerApi.browse(place.provider, place.kind, place.id, at, place.format);
    load.then(
      (page) => {
        if (!live) return;
        rememberSources(page.items);
        setState((s) =>
          s.key === key
            ? {
                key,
                items: at ? [...s.items, ...page.items] : page.items,
                next: page.next,
                error: null,
                loading: false,
              }
            : s,
        );
      },
      (e: unknown) => {
        if (live)
          setState((s) => (s.key === key ? { ...s, error: errorText(e), loading: false } : s));
      },
    );
    return () => {
      live = false;
    };
  }, [key, at, place.provider, place.kind, place.id, place.format]);
  const shown = current ?? { items: [], next: null, error: null, loading: true };
  return {
    ...shown,
    more: () => {
      if (!shown.next || shown.loading) return;
      setState((s) => ({ ...s, loading: true }));
      setCursor({ key, value: shown.next });
    },
  };
}

/** Songs as rows, stations and containers as cards, in that order. */
export function ProviderItems({
  items,
  onOpen,
  headings = false,
  label,
  qualityPage = false,
  currentId,
  onPlay,
  onQueue,
}: PlayProps & {
  items: ProviderItem[];
  onOpen: OpenPlace;
  /** Stations here are already a chosen quality. */
  qualityPage?: boolean;
  /** Names each group: titles on an artist page, small labels under a service in search. */
  headings?: boolean | "small";
  label: string;
}) {
  const menu = useItemMenu();
  const favourites = useFavourites();
  const songs = songsOf(items);
  const podcasts = items[0]?.provider === "podcasts";
  const songLabel =
    podcasts || items[0]?.provider === "ard"
      ? "Episodes"
      : items[0]?.provider === "orf"
        ? "Recordings"
        : "Songs";
  const groupLabel = (kind: string) =>
    kind === "album" && podcasts
      ? "Podcasts"
      : kind === "album" && isBroadcaster(items[0]?.provider)
        ? "Programmes"
        : collectionName(`${kind}s`);
  // An episode's date, and outside its podcast's own page which podcast it's from.
  const episodes = new Map(podcasts ? items.map((i) => [i.track?.id, i]) : []);
  const episodeNote = (t: Track) => {
    const item = episodes.get(t.id);
    const show = item?.subtitle;
    return [
      item?.publishedAt ? longDate.format(item.publishedAt) : null,
      show && show !== label && show !== t.artist.name ? show : null,
    ]
      .filter(Boolean)
      .join(" · ");
  };
  const unavailable = items.filter((i) => i.kind === "track" && !i.track).length;
  const stations = items.filter((i) => i.kind === "station");
  const groups = (["album", "playlist", "artist", "category"] as const)
    .map((kind) => ({ kind, items: items.filter((i) => i.kind === kind) }))
    .filter((g) => g.items.length > 0);
  const section = (title: string, body: ReactNode) =>
    headings ? (
      <section className="app-section" aria-label={title} key={title}>
        {headings === "small" ? (
          <h3 className="ta-label">{title}</h3>
        ) : (
          <h2 className="ta-title">{title}</h2>
        )}
        {body}
      </section>
    ) : (
      <div key={title}>{body}</div>
    );
  return (
    <div className="app-results app-provider-items">
      {(songs.length > 0 || unavailable > 0) &&
        section(
          songLabel,
          <>
            {songs.length > 0 && (
              <TrackList label={`${songLabel} in ${label}`}>
                {trackRows(
                  songs,
                  currentId,
                  (i) => onPlay(songs, i),
                  (_, i) => i + 1,
                  onQueue,
                  false,
                  menu,
                  null,
                  favourites,
                  podcasts ? episodeNote : undefined,
                )}
              </TrackList>
            )}
            {unavailable > 0 && (
              <p className="ta-tertiary app-provider-note">
                {unavailable === 1
                  ? `1 ${podcasts ? "episode" : "song"} isn't available to play.`
                  : `${unavailable} ${podcasts ? "episodes" : "songs"} aren't available to play.`}
              </p>
            )}
          </>,
        )}
      {stations.length > 0 &&
        section(
          "Stations",
          <AlbumGrid label={`Stations in ${label}`}>
            {stations.map((s) => {
              const track = s.track;
              // Played directly a station picks its quality; this page lets people choose.
              const quality: ProviderPlace | undefined =
                !qualityPage && hasQualities(s.provider) && s.formats?.length
                  ? { provider: s.provider, kind: "quality", id: s.id, title: s.title }
                  : undefined;
              return (
                <AlbumCard
                  key={s.id}
                  title={s.title}
                  artist={s.subtitle ?? (track ? "Live radio" : "Not available")}
                  artUrl={artUrl(s.artworkId, 384)}
                  badge={track ? "Live" : undefined}
                  onOpen={() => {
                    if (track) onPlay([track], 0);
                  }}
                  onMenu={
                    menu && track
                      ? (at) =>
                          menu.open(
                            {
                              kind: "track",
                              track,
                              list: [track],
                              index: 0,
                              ...(quality ? { quality } : {}),
                            },
                            at,
                          )
                      : undefined
                  }
                />
              );
            })}
          </AlbumGrid>,
        )}
      {groups.map((g) =>
        section(
          groupLabel(g.kind),
          <AlbumGrid label={`${groupLabel(g.kind)} in ${label}`}>
            {g.items.map((item) => (
              <AlbumCard
                key={`${item.kind}/${item.id}`}
                title={item.title}
                artist={item.subtitle ?? kindName[item.kind]}
                artUrl={artUrl(item.artworkId, 384)}
                onOpen={() => onOpen(placeOf(item))}
              />
            ))}
          </AlbumGrid>,
        ),
      )}
    </div>
  );
}

/** One place's items with Load more. */
function ProviderBrowse({
  place,
  onOpen,
  headings,
  onLoaded,
  empty,
  ...play
}: PlayProps & {
  place: ProviderPlace;
  onOpen: OpenPlace;
  headings?: boolean | undefined;
  /** The items loaded so far, for Play, Shuffle and the format choice. */
  onLoaded?: ((items: ProviderItem[]) => void) | undefined;
  empty?: { title: string; body: string } | undefined;
}) {
  const pages = useProviderPages(place);
  const reported = useRef<ProviderItem[] | null>(null);
  useEffect(() => {
    if (onLoaded && reported.current !== pages.items) {
      reported.current = pages.items;
      onLoaded(pages.items);
    }
  }, [onLoaded, pages.items]);
  if (pages.error && !pages.items.length)
    return (
      <p className="app-error" role="alert">
        {pages.error}
      </p>
    );
  if (!pages.loading && !pages.items.length && !pages.next)
    return (
      <EmptyState
        icon={<ListMusic size={22} />}
        title={empty?.title ?? "Nothing here yet"}
        body={empty?.body ?? `${place.title} is empty on ${providerName[place.provider]}.`}
      />
    );
  return (
    <>
      <ProviderItems
        items={pages.items}
        onOpen={onOpen}
        headings={headings ?? false}
        label={place.title}
        qualityPage={place.kind === "quality"}
        {...play}
      />
      {pages.loading &&
        (pages.items.length ? (
          <AlbumGridSkeleton label="Loading streaming services…" count={6} />
        ) : (
          <TrackListSkeleton label="Loading…" />
        ))}
      {pages.error && pages.items.length > 0 && (
        <p className="app-error" role="alert">
          {pages.error}
        </p>
      )}
      {pages.next && !pages.loading && (
        <Button variant="ghost" className="app-provider-more" onClick={pages.more}>
          Load more
        </Button>
      )}
    </>
  );
}

/** Grouped search across the streaming services, debounced; late replies are ignored. */
function StreamingSearch({
  query,
  onOpen,
  ...play
}: PlayProps & { query: string; onOpen: OpenPlace }) {
  const [result, setResult] = useState<{
    q: string;
    groups: SearchGroup[] | null;
    error: string | null;
  } | null>(null);
  const q = query.trim();
  useEffect(() => {
    if (!q) return;
    let live = true;
    const t = setTimeout(() => {
      providerApi.search(q).then(
        (groups) => {
          if (live) setResult({ q, groups, error: null });
        },
        (e: unknown) => {
          if (live) setResult({ q, groups: null, error: errorText(e) });
        },
      );
    }, 400);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [q]);
  if (!result || result.q !== q)
    return <p className="ta-secondary app-provider-note">Searching…</p>;
  if (result.error)
    return (
      <p className="app-error" role="alert">
        {result.error}
      </p>
    );
  const groups = result.groups ?? [];
  if (groups.every((g) => !g.error && g.items.length === 0))
    return (
      <EmptyState
        icon={<SearchIcon size={22} />}
        title="Nothing found"
        body="Try fewer words, or part of a name."
      />
    );
  return (
    <div className="app-provider-search">
      {groups.map((g) => (
        <section
          key={g.provider}
          className="app-provider-group"
          aria-label={providerName[g.provider]}
        >
          <h2 className="ta-title">{providerName[g.provider]}</h2>
          {g.error ? (
            <p className="app-error" role="alert">
              {g.error}
            </p>
          ) : g.items.length ? (
            <ProviderItems
              items={g.items}
              onOpen={onOpen}
              headings="small"
              label={providerName[g.provider]}
              {...play}
            />
          ) : (
            <p className="ta-secondary">Nothing found here.</p>
          )}
        </section>
      ))}
    </div>
  );
}

function Podcasts({ onOpen, ...play }: PlayProps & { onOpen: OpenPlace }) {
  const state = useSnapshot(integrations.status);
  return (
    <PodcastsHome
      state={state}
      onOpen={onOpen}
      results={(q) => (
        <ProviderBrowse
          key={q}
          place={{ provider: "podcasts", kind: "search", id: q, title: "your podcasts" }}
          onOpen={onOpen}
          empty={{ title: "Nothing found", body: "Try fewer words, or part of an episode’s name." }}
          {...play}
        />
      )}
    />
  );
}

function ProviderHome({
  status,
  collection,
  onCollection,
  onOpen,
  ambient,
  ...play
}: PlayProps & {
  status: ProviderStatus;
  collection: string | undefined;
  onCollection: (kind: string) => void;
  onOpen: OpenPlace;
  ambient?: ReactNode;
}) {
  const provider = status.provider as AppProvider;
  if (!providerReady(status))
    return (
      <EmptyState icon={<Radio size={22} />} title="Not ready yet" body={notReadyText(status)} />
    );
  // The same mixer as on This device; it plays through the server when the output needs it.
  if (provider === "ambient" && ambient) return <div className="app-provider-home">{ambient}</div>;
  if (provider === "podcasts") return <Podcasts onOpen={onOpen} {...play} />;
  const roots = status.collections;
  if (!roots.length)
    return (
      <EmptyState
        icon={<SearchIcon size={22} />}
        title="Nothing to browse"
        body={`Search to find music on ${providerName[provider]}.`}
      />
    );
  const kind = collection && roots.includes(collection) ? collection : (roots[0] as string);
  return (
    <div className="app-provider-home">
      {provider === "ard" && kind !== "programmes" && <ArdNotice />}
      {kind === "replay" && (
        <p className="ta-secondary">
          Choose a station and broadcast day. Times are local to Austria.
        </p>
      )}
      {kind === "programmes" && (
        <p className="ta-secondary">Choose an ARD channel to browse its shows and episodes.</p>
      )}
      <div className="app-filter-options app-provider-roots" role="group" aria-label="Collections">
        {roots.map((r) => (
          <Button
            key={r}
            size="sm"
            variant="ghost"
            aria-pressed={r === kind}
            onClick={() => onCollection(r)}
          >
            {collectionName(r)}
          </Button>
        ))}
      </div>
      <ProviderBrowse
        key={kind}
        place={{ provider, kind, title: collectionName(kind) }}
        onOpen={onOpen}
        {...play}
      />
    </div>
  );
}

/** The Streaming library page, in place of the file library. */
export function StreamingScreen({
  statuses,
  picker,
  connection,
  narrow,
  query,
  onQuery,
  onOpen,
  ambient,
  ...play
}: PlayProps & {
  /** The ambient mixer, shown in the Ambient sound tab. */
  ambient?: ReactNode;
  /** Null while loading. */
  statuses: ProviderStatus[] | null;
  picker: ReactNode;
  /** The Offline pill on phones. */
  connection?: ReactNode;
  narrow: boolean;
  query: string;
  onQuery: (q: string) => void;
  onOpen: OpenPlace;
}) {
  const available = (statuses ?? []).filter(providerOn);
  const [tab, setTab] = useState<AppProvider | null>(null);
  const [collections, setCollections] = useState<Partial<Record<AppProvider, string>>>({});
  const current =
    available.find((s) => s.provider === tab) ?? available.find(providerReady) ?? available[0];
  // Seven services don't fit a phone: keep the chosen one in view.
  const tabsRef = useRef<HTMLDivElement>(null);
  const currentProvider = current?.provider;
  useEffect(() => {
    tabsRef.current
      ?.querySelector<HTMLElement>('.ta-tabs__tab[aria-selected="true"]')
      ?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  }, [currentProvider]);
  const search = (
    <TextField
      label="Search streaming services"
      hideLabel
      type="search"
      className="app-library-search"
      placeholder="Music, stations and programmes"
      value={query}
      onChange={(e) => onQuery(e.target.value)}
    />
  );
  const body =
    statuses === null ? (
      <p className="ta-secondary app-provider-note">Loading…</p>
    ) : !current ? (
      <EmptyState
        icon={<Radio size={22} />}
        title="No streaming services yet"
        body="An admin can turn on streaming services, radio, the Internet Archive and ambient sound in the server admin, under Streaming."
      />
    ) : query.trim() ? (
      <StreamingSearch query={query} onOpen={onOpen} {...play} />
    ) : (
      <div ref={tabsRef} className="app-provider-tabs-wrap">
        <Tabs<AppProvider>
          label="Streaming services"
          className="app-library-tabs app-provider-tabs"
          value={current.provider as AppProvider}
          onChange={setTab}
          tabs={available.map((s) => {
            const id = s.provider as AppProvider;
            return {
              id,
              label: providerName[id],
              content: (
                <ProviderHome
                  status={s}
                  collection={collections[id]}
                  onCollection={(kind) => setCollections((c) => ({ ...c, [id]: kind }))}
                  onOpen={onOpen}
                  ambient={ambient}
                  {...play}
                />
              ),
            };
          })}
        />
      </div>
    );
  if (narrow)
    return (
      <div className="app-streaming app-streaming--mobile">
        <div className="app-library-head">
          <Head title="Streaming" />
          {connection && <div className="app-library-actions">{connection}</div>}
        </div>
        <div className="app-source-row">{picker}</div>
        {current && <div className="app-streaming__search">{search}</div>}
        <div className="app-streaming__body">{body}</div>
      </div>
    );
  return (
    <div className="app-streaming">
      <div className="app-library-head">
        <div className="app-library-head__title">
          <Head title="Library" />
          {picker}
        </div>
        {current && <div className="app-library-head__tools">{search}</div>}
      </div>
      {body}
    </div>
  );
}

/** An album, playlist, artist or radio category. */
export function ProviderScreen({
  place,
  onOpen,
  ...play
}: PlayProps & {
  place: ProviderPlace;
  onOpen: OpenPlace;
}) {
  const [items, setItems] = useState<ProviderItem[]>([]);
  const [format, setFormat] = useState<string | undefined>(place.format);
  const songs = songsOf(items);
  const playable = place.kind === "album" || place.kind === "playlist";
  const archive = place.provider === "archive" && place.kind === "album";
  const source = place.source ?? items.find((i) => i.source)?.source;
  // FLAC first, as the server prefers it.
  const formats = [...new Set(items.flatMap((i) => i.formats ?? []))].sort((a, b) =>
    a === "flac" ? -1 : b === "flac" ? 1 : a.localeCompare(b),
  );
  const shownFormat = format ?? formats[0];
  return (
    <div className="app-provider-page">
      <div className="app-library-head">
        <Head
          label={
            place.provider === "podcasts"
              ? placeLabel(place)
              : `${placeLabel(place)} · ${providerName[place.provider]}`
          }
          title={place.title}
        >
          {place.subtitle && <p className="ta-secondary">{place.subtitle}</p>}
        </Head>
        {playable && songs.length > 0 && (
          <div className="app-library-head__tools">
            <Button
              variant="primary"
              icon={<Play size={16} />}
              onClick={() => play.onPlay(songs, 0)}
            >
              Play
            </Button>
            {place.provider !== "orf" && place.provider !== "podcasts" && (
              <Button icon={<Shuffle size={16} />} onClick={() => play.onPlay(shuffled(songs), 0)}>
                Shuffle
              </Button>
            )}
          </div>
        )}
      </div>
      {place.provider === "ard" && !playable && <ArdNotice />}
      {place.provider === "podcasts" && (
        <p className="ta-secondary">
          If you play an episode in a shared room, everyone there can see its title and where you
          are in it.
        </p>
      )}
      {isBroadcaster(place.provider) && playable && (
        <p className="ta-secondary">
          Replays can expire. Availability depends on your server’s location.
        </p>
      )}
      {archive && (source || formats.length > 1) && (
        <div className="app-archive-head">
          {formats.length > 1 && shownFormat && (
            <SelectField
              label="Preferred format"
              hint="Applies to songs you play or queue from now on."
              value={shownFormat}
              options={formats.map((f) => ({
                value: f,
                label: f === "mp3" ? "MP3 · smaller" : formatName(f),
              }))}
              onChange={(e) => setFormat(e.target.value)}
            />
          )}
          {source && <ArchiveAttribution source={source} />}
        </div>
      )}
      <ProviderBrowse
        place={format ? { ...place, format } : place}
        onOpen={onOpen}
        headings={place.kind === "artist"}
        onLoaded={playable || archive ? setItems : undefined}
        empty={
          place.provider === "orf" && place.kind === "category"
            ? {
                title: "No recordings available",
                body: "Try a different station or broadcast day. Only completed broadcasts are listed.",
              }
            : archive
              ? {
                  title: "No files to play",
                  body: "This recording has no public audio files Tonearm can play.",
                }
              : undefined
        }
        {...play}
      />
    </div>
  );
}

/** One service's own settings: YouTube Music quality, or the public TuneIn profile. */
function ProviderAccount({ status, onSaved }: { status: ProviderStatus; onSaved: () => void }) {
  const provider = status.provider as AppProvider;
  const name = providerName[provider];
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [username, setUsername] = useState<string | null>(null);
  const shownName = username ?? status.username ?? "";
  const change = (work: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    work().then(
      () => {
        setBusy(false);
        setUsername(null);
        onSaved();
      },
      (e: unknown) => {
        setBusy(false);
        setError(errorText(e));
      },
    );
  };
  const saveName = () => {
    const next = shownName.trim();
    if (next && next !== (status.username ?? ""))
      change(() => providerApi.saveAccount(provider, { username: next }));
  };
  const radio = provider === "tunein";
  const removable = radio ? !!status.username : status.linked;
  return (
    <div className="app-provider-account" aria-labelledby={`${provider}-settings`}>
      <h3 className="ta-label" id={`${provider}-settings`}>
        {name}
      </h3>
      {radio ? (
        <TextField
          label="Public TuneIn username"
          hint="Optional. Shows your saved stations under Presets."
          value={shownName}
          disabled={busy}
          onChange={(e) => setUsername(e.target.value)}
          onBlur={saveName}
          onKeyDown={(e) => {
            if (e.key === "Enter") saveName();
          }}
        />
      ) : status.linked ? (
        <SelectField
          label="Streaming quality"
          hint="Applies from the next song."
          value={status.quality ?? "high"}
          disabled={busy}
          options={[
            { value: "normal", label: "Normal" },
            { value: "high", label: "High" },
          ]}
          onChange={(e) =>
            change(() => providerApi.saveAccount(provider, { quality: e.target.value }))
          }
        />
      ) : (
        <p className="ta-secondary">
          Sign in to {name} in the server admin, with the same Tonearm account, to listen here.
        </p>
      )}
      {removable && (
        <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirming(true)}>
          {radio ? "Remove TuneIn profile" : "Unlink YouTube Music"}
        </Button>
      )}
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
      <Dialog
        open={confirming}
        onClose={() => setConfirming(false)}
        title={radio ? "Remove your TuneIn profile?" : "Unlink YouTube Music?"}
        actions={
          <>
            <Button onClick={() => setConfirming(false)}>Cancel</Button>
            <Button
              variant="primary"
              onClick={() => {
                setConfirming(false);
                change(() => providerApi.unlink(provider));
              }}
            >
              {radio ? "Remove profile" : "Unlink"}
            </Button>
          </>
        }
      >
        <p className="ta-secondary">
          {radio
            ? "Your presets stop showing on every device. Stations still play."
            : "This removes your YouTube Music sign-in from the server for every device. Sign in again in the server admin to listen."}
        </p>
      </Dialog>
    </div>
  );
}

/** Settings: each streaming service turned on for this server. */
export function StreamingSettings({
  statuses,
  onSaved,
}: {
  statuses: ProviderStatus[] | null;
  onSaved: () => void;
}) {
  // The other sources need no account.
  const on = (statuses ?? []).filter(
    (s) => providerOn(s) && hasAccountSettings(s.provider as AppProvider),
  );
  if (!on.length) return null;
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="streaming-title">
      <h2 id="streaming-title" className="ta-title">
        Streaming
      </h2>
      <p className="ta-secondary">
        These apply to your account on every device. An admin turns services on in the server admin.
      </p>
      {on.map((s) => (
        <ProviderAccount key={s.provider} status={s} onSaved={onSaved} />
      ))}
    </Glass>
  );
}
