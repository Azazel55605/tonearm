/**
 * Streaming services and radio through the server, for the remote. The same
 * provider API as the app's Streaming library; ambient sound has its own section.
 */
import { useEffect, useState } from "react";
import { Play } from "lucide-react";
import { Artwork } from "@tonearm/design";
import { errorText, type ServerInfo } from "../bridge";
import {
  collectionName,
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
} from "../providers";
import { useTrackMenu, useTv } from "./context";
import { tvArt } from "./library";
import { tvId } from "./nav";
import { TvError, TvNotice, TvTile, TvTrackRow, useTvLoad } from "./parts";
import { tvPlayer } from "./player";

// Kept for the session so Back and the rail return to the same service and collection.
let lastProvider: AppProvider | null = null;
const lastCollection: Partial<Record<AppProvider, string>> = {};
const keepProvider = (provider: AppProvider) => {
  lastProvider = provider;
};

/** One place's items, a page at a time. Restarts when the place changes. */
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
  const [attempt, setAttempt] = useState(0);
  const at = cursor?.key === key ? cursor.value : undefined;
  useEffect(() => {
    let live = true;
    providerApi.browse(place.provider, place.kind, place.id, at).then(
      (page) => {
        if (!live) return;
        rememberSources(page.items);
        setState((s) => ({
          key,
          items: at && s.key === key ? [...s.items, ...page.items] : page.items,
          next: page.next,
          error: null,
          loading: false,
        }));
      },
      (e: unknown) => {
        if (live) setState((s) => ({ ...s, key, error: errorText(e), loading: false }));
      },
    );
    return () => {
      live = false;
    };
  }, [key, at, attempt, place.provider, place.kind, place.id]);
  const shown =
    state.key === key ? state : { key, items: [], next: null, error: null, loading: true };
  return {
    ...shown,
    more: () => {
      if (!shown.next || shown.loading) return;
      setState((s) => ({ ...s, loading: true }));
      setCursor({ key, value: shown.next });
    },
    /** Asks again for the page that failed. */
    retry: () => {
      setState((s) => ({ ...s, error: null, loading: true }));
      setAttempt((a) => a + 1);
    },
  };
}

/** Songs as rows, then stations and containers as tiles, then Load more. */
function ProviderItems({
  place,
  focusFirst,
  pages,
}: {
  place: ProviderPlace;
  focusFirst: boolean;
  pages: ReturnType<typeof useProviderPages>;
}) {
  const { push, say, playback } = useTv();
  const [menu, openMenu] = useTrackMenu();
  if (pages.error && !pages.items.length) {
    return <TvError message={pages.error} retry={pages.retry} />;
  }
  if (pages.loading && !pages.items.length) return <p className="tv-hint">Loading…</p>;
  const songs = pages.items.flatMap((i) => (i.kind === "track" && i.track ? [i.track] : []));
  const tiles = pages.items.filter((i) => i.kind !== "track" && (i.kind !== "station" || i.track));
  if (!songs.length && !tiles.length && !pages.next) {
    return (
      <p className="tv-empty">
        {place.provider === "orf" && place.kind === "category"
          ? "No replays available. Try another broadcast day."
          : `${place.title} is empty on ${providerName[place.provider]}.`}
      </p>
    );
  }
  const play = (tracks: typeof songs, index: number) =>
    tvPlayer.play(tracks, index).catch((e: unknown) => say(errorText(e)));
  const prefix = tvId("provider", place.provider, place.kind, place.id);
  return (
    <>
      {songs.length > 0 && (
        <div className="tv-track-list">
          {songs.map((track, i) => (
            <TvTrackRow
              key={`${track.id}-${i}`}
              id={`${prefix}-song-${i}`}
              track={track}
              cover
              initial={focusFirst && i === 0}
              current={playback?.current?.id === track.id}
              onPlay={() => void play(songs, i)}
              onMore={() => openMenu([track], track.title)}
            />
          ))}
        </div>
      )}
      {tiles.length > 0 && (
        <div className="tv-wrap">
          {tiles.map((item, i) => (
            <TvTile
              key={`${item.kind}-${item.id}`}
              id={`${prefix}-item-${i}`}
              initial={focusFirst && !songs.length && i === 0}
              round={item.kind === "artist"}
              title={item.title}
              subtitle={item.subtitle ?? kindName[item.kind]}
              artworkId={item.artworkId}
              onSelect={() => {
                if (item.track) void play([item.track], 0);
                else
                  push({
                    name: "provider",
                    place: {
                      provider: item.provider,
                      kind: item.kind,
                      id: item.id,
                      title: item.title,
                      subtitle: item.subtitle,
                      artworkId: item.artworkId,
                    },
                  });
              }}
            />
          ))}
        </div>
      )}
      {pages.error && <TvError message={pages.error} retry={pages.retry} />}
      {pages.next && (
        <div>
          <button
            type="button"
            id={`${prefix}-more`}
            className="tv-pill"
            disabled={pages.loading}
            onClick={pages.more}
          >
            {pages.loading ? "Loading…" : "Load more"}
          </button>
        </div>
      )}
      {menu}
    </>
  );
}

function RootItems({ place }: { place: ProviderPlace }) {
  const pages = useProviderPages(place);
  return <ProviderItems place={place} focusFirst={false} pages={pages} />;
}

function ProviderHome({ status }: { status: ProviderStatus }) {
  const provider = status.provider as AppProvider;
  const roots = status.collections;
  const [chosen, setChosen] = useState(lastCollection[provider]);
  if (!providerReady(status)) return <TvNotice>{notReadyText(status)}</TvNotice>;
  if (!roots.length) {
    return <p className="tv-empty">Nothing to browse on {providerName[provider]} yet.</p>;
  }
  const kind = chosen && roots.includes(chosen) ? chosen : (roots[0] as string);
  return (
    <>
      {roots.length > 1 && (
        <div className="tv-chips" role="group" aria-label="Collections">
          {roots.map((r) => (
            <button
              key={r}
              type="button"
              id={tvId("provider-root", provider, r)}
              className="tv-pill"
              aria-pressed={r === kind}
              onClick={() => {
                lastCollection[provider] = r;
                setChosen(r);
              }}
            >
              {collectionName(r)}
            </button>
          ))}
        </div>
      )}
      <RootItems key={kind} place={{ provider, kind, title: collectionName(kind) }} />
    </>
  );
}

export function TvStreaming({
  session,
  onSettings,
}: {
  session: ServerInfo | null | undefined;
  onSettings?: () => void;
}) {
  const { scope, remember } = useTv();
  const account = scope === "server" && session ? session.username : null;
  const { data, error } = useTvLoad(
    () => (account ? providerApi.statuses() : Promise.resolve([])),
    account,
  );
  const [tab, setTab] = useState<AppProvider | null>(lastProvider);
  const title = <h1 className="tv-page__title">Streaming</h1>;

  if (!account) {
    return (
      <div className="tv-page">
        {title}
        <p className="tv-empty">
          {session?.offlineMode
            ? "Offline mode is on. Turn it off in Settings to listen to streaming services and radio."
            : "Streaming services and radio play through a Tonearm server. Sign in to one in Settings."}
        </p>
        {onSettings && (
          <div className="tv-chips">
            <button type="button" className="tv-pill" data-tv-default onClick={onSettings}>
              Open Settings
            </button>
          </div>
        )}
      </div>
    );
  }
  if (error) {
    return (
      <div className="tv-page">
        {title}
        <TvError message={error} />
      </div>
    );
  }
  if (!data) {
    return (
      <div className="tv-page">
        {title}
        <p className="tv-hint">Loading…</p>
      </div>
    );
  }
  // Ambient sound has its own section and plays on the TV itself.
  const available = data.filter((s) => providerOn(s) && s.provider !== "ambient");
  if (!available.length) {
    return (
      <div className="tv-page">
        {title}
        <p className="tv-empty">
          No streaming services yet. An admin can turn them on in the server admin, under Streaming.
        </p>
      </div>
    );
  }
  const current =
    available.find((s) => s.provider === tab) ?? available.find(providerReady) ?? available[0];
  const provider = current?.provider as AppProvider;
  const choose = (next: AppProvider) => {
    if (next === provider) return;
    keepProvider(next);
    remember(0);
    setTab(next);
  };
  return (
    <div className="tv-page tv-streaming">
      {title}
      <div className="tv-tabs" role="tablist" aria-label="Streaming services">
        {available.map((s) => {
          const id = s.provider as AppProvider;
          return (
            <button
              key={id}
              type="button"
              role="tab"
              id={`tv-tab-${id}`}
              className="tv-tab"
              aria-selected={id === provider}
              data-tv-default={id === provider || undefined}
              onClick={() => choose(id)}
            >
              {providerName[id]}
            </button>
          );
        })}
      </div>
      <div
        className="tv-scroll tv-streaming__body"
        role="tabpanel"
        aria-labelledby={`tv-tab-${provider}`}
        key={provider}
      >
        {current && <ProviderHome status={current} />}
      </div>
    </div>
  );
}

/** An album, playlist, artist or radio category from a streaming service. */
export function TvProviderPage({ place }: { place: ProviderPlace }) {
  const { say } = useTv();
  const pages = useProviderPages(place);
  const songs = pages.items.flatMap((i) => (i.kind === "track" && i.track ? [i.track] : []));
  const playable = (place.kind === "album" || place.kind === "playlist") && songs.length > 0;
  const label = placeLabel(place);
  const playAll = () => tvPlayer.play(songs, 0).catch((e: unknown) => say(errorText(e)));
  return (
    <div className="tv-collection">
      <aside className="tv-collection__head">
        <Artwork
          src={tvArt(place.artworkId, "tile")}
          seed={`${place.subtitle ?? ""} — ${place.title}`}
          alt=""
          className="tv-collection__art"
        />
        <h1 className="tv-collection__title">{place.title}</h1>
        {place.subtitle && <p className="tv-collection__subtitle">{place.subtitle}</p>}
        <p className="tv-collection__meta">
          {label} · {providerName[place.provider]}
        </p>
        {playable && (
          <div className="tv-collection__actions">
            <button
              type="button"
              id="tv-provider-play"
              className="tv-pill tv-pill--primary"
              data-tv-default
              onClick={() => void playAll()}
            >
              <Play aria-hidden="true" size={20} />
              Play
            </button>
          </div>
        )}
      </aside>
      <div className="tv-scroll tv-collection__rows tv-provider__rows">
        <ProviderItems place={place} focusFirst={!playable} pages={pages} />
      </div>
    </div>
  );
}
