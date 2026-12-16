/**
 * The Streaming library: YouTube Music and TuneIn through the server, beside
 * the Server and This device libraries. Music here is streamed only: no
 * downloads, file playlists or folders. See docs/providers-app-ui.md.
 */
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Play, Radio, Search as SearchIcon, Shuffle } from "lucide-react";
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
} from "@tonearm/design";
import { artUrl, errorText, type Track } from "./bridge";
import { useItemMenu } from "./ItemMenu";
import { useFavourites } from "./listening";
import {
  collectionName,
  kindName,
  providerApi,
  providerName,
  providerOn,
  providerReady,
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
});

/** Pages of a place, appended with Load more. Restarts when the place changes. */
function useProviderPages(place: ProviderPlace) {
  const key = JSON.stringify([place.provider, place.kind, place.id ?? null]);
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
    providerApi.browse(place.provider, place.kind, place.id, at).then(
      (page) => {
        if (!live) return;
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
  }, [key, at, place.provider, place.kind, place.id]);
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
  currentId,
  onPlay,
  onQueue,
}: PlayProps & {
  items: ProviderItem[];
  onOpen: OpenPlace;
  /** Names each group: titles on an artist page, small labels under a service in search. */
  headings?: boolean | "small";
  label: string;
}) {
  const menu = useItemMenu();
  const favourites = useFavourites();
  const songs = songsOf(items);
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
          "Songs",
          <>
            {songs.length > 0 && (
              <TrackList label={`Songs in ${label}`}>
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
                )}
              </TrackList>
            )}
            {unavailable > 0 && (
              <p className="ta-tertiary app-provider-note">
                {unavailable === 1
                  ? "1 song isn't available to play."
                  : `${unavailable} songs aren't available to play.`}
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
                      ? (at) => menu.open({ kind: "track", track, list: [track], index: 0 }, at)
                      : undefined
                  }
                />
              );
            })}
          </AlbumGrid>,
        )}
      {groups.map((g) =>
        section(
          collectionName(`${g.kind}s`),
          <AlbumGrid label={`${collectionName(`${g.kind}s`)} in ${label}`}>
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
  ...play
}: PlayProps & {
  place: ProviderPlace;
  onOpen: OpenPlace;
  headings?: boolean | undefined;
  /** The songs loaded so far, for Play and Shuffle. */
  onLoaded?: ((songs: Track[]) => void) | undefined;
}) {
  const pages = useProviderPages(place);
  const reported = useRef<ProviderItem[] | null>(null);
  useEffect(() => {
    if (onLoaded && reported.current !== pages.items) {
      reported.current = pages.items;
      onLoaded(songsOf(pages.items));
    }
  }, [onLoaded, pages.items]);
  if (pages.error && !pages.items.length)
    return (
      <p className="app-error" role="alert">
        {pages.error}
      </p>
    );
  if (!pages.loading && !pages.items.length)
    return (
      <EmptyState
        title="Nothing here yet"
        body={`${place.title} is empty on ${providerName[place.provider]}.`}
      />
    );
  return (
    <>
      <ProviderItems
        items={pages.items}
        onOpen={onOpen}
        headings={headings ?? false}
        label={place.title}
        {...play}
      />
      {pages.loading && <p className="ta-secondary app-provider-note">Loading…</p>}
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

/** Why a service that's turned on can't be used yet. */
function notReadyText(s: ProviderStatus) {
  const name = providerName[s.provider as AppProvider];
  if (s.access === "login" || (s.provider === "ytmusic" && !s.linked))
    return `Sign in to ${name} in the server admin, with the same Tonearm account, to listen here.`;
  if (!s.capabilities)
    return `This server is too old to play ${name} in the app. Update the server.`;
  return `${name} isn't ready to play on this server yet.`;
}

function ProviderHome({
  status,
  collection,
  onCollection,
  onOpen,
  ...play
}: PlayProps & {
  status: ProviderStatus;
  collection: string | undefined;
  onCollection: (kind: string) => void;
  onOpen: OpenPlace;
}) {
  const provider = status.provider as AppProvider;
  if (!providerReady(status))
    return (
      <EmptyState icon={<Radio size={22} />} title="Not ready yet" body={notReadyText(status)} />
    );
  const roots = status.collections;
  if (!roots.length)
    return (
      <EmptyState
        title="Nothing to browse"
        body={`Search to find music on ${providerName[provider]}.`}
      />
    );
  const kind = collection && roots.includes(collection) ? collection : (roots[0] as string);
  return (
    <div className="app-provider-home">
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
  ...play
}: PlayProps & {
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
  const search = (
    <TextField
      label="Search streaming services"
      hideLabel
      type="search"
      className="app-library-search"
      placeholder="Songs, albums, artists and stations"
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
        body="An admin can turn on YouTube Music and TuneIn Radio in the server admin, under Streaming."
      />
    ) : query.trim() ? (
      <StreamingSearch query={query} onOpen={onOpen} {...play} />
    ) : (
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
                {...play}
              />
            ),
          };
        })}
      />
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
          <Head label="Streaming" title="Library" />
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
  const [songs, setSongs] = useState<Track[]>([]);
  const playable = place.kind === "album" || place.kind === "playlist";
  return (
    <div className="app-provider-page">
      <div className="app-library-head">
        <Head
          label={`${kindName[place.kind as keyof typeof kindName] ?? collectionName(place.kind)} · ${providerName[place.provider]}`}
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
            <Button icon={<Shuffle size={16} />} onClick={() => play.onPlay(shuffled(songs), 0)}>
              Shuffle
            </Button>
          </div>
        )}
      </div>
      <ProviderBrowse
        place={place}
        onOpen={onOpen}
        headings={place.kind === "artist"}
        onLoaded={playable ? setSongs : undefined}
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
  const on = (statuses ?? []).filter(providerOn);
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
