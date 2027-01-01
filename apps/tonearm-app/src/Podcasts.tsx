/** Streaming → Podcasts: subscriptions, and searching their episodes. */
import { useEffect, useState } from "react";
import { Plus, Settings2, Podcast } from "lucide-react";
import {
  Artwork,
  Button,
  Dialog,
  EmptyState,
  Glass,
  IconButton,
  TextField,
  type IntegrationStatus,
  type PodcastSubscription,
  AlbumGridSkeleton,
} from "@tonearm/design";
import { artUrl } from "./bridge";
import { integrations } from "./integrations";
import { ago, timeOfDay } from "./listening";
import type { ProviderPlace } from "./providers";
import { SecretForm } from "./SecretForm";
import type { Snapshot } from "./useSnapshot";

const MAX_FEEDS = 100;
const count = (n: number) => (n === 1 ? "1 episode" : `${n} episodes`);

/** The last refresh that worked, and whether a later one didn't. */
function refreshText(feed: PodcastSubscription) {
  const last = `Updated ${ago(feed.refreshed).toLowerCase()}`;
  return feed.failed ? `Last refresh failed · ${last}` : last;
}

/** Refresh, replace the link of, or leave one podcast. */
function PodcastDialog({
  feed,
  state,
  onClose,
}: {
  feed: PodcastSubscription | null;
  state: Snapshot<IntegrationStatus>;
  onClose: () => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const [leaving, setLeaving] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const enabled = state.data?.podcasts.enabled ?? false;
  const change = (work: () => Promise<IntegrationStatus>, said: string) => {
    setDone(null);
    setError(null);
    void state.run(work, setError).then((ok) => ok && setDone(said));
  };
  const close = () => {
    setLeaving(false);
    setDone(null);
    onClose();
  };
  const leave = () => {
    if (!feed) return;
    setError(null);
    setDone(null);
    void state
      .run(() => integrations.podcastRemove(feed.id), setError)
      .then((ok) => (ok ? close() : setLeaving(false)));
  };
  return (
    <Dialog
      open={feed !== null}
      onClose={close}
      title={leaving ? `Unsubscribe from ${feed?.title}?` : (feed?.title ?? "")}
      actions={
        leaving ? (
          <>
            <Button onClick={() => setLeaving(false)}>Cancel</Button>
            <Button variant="primary" disabled={state.busy} onClick={leave}>
              Unsubscribe
            </Button>
          </>
        ) : (
          <Button onClick={close}>Done</Button>
        )
      }
    >
      {feed && leaving && (
        <p className="ta-secondary">
          This removes the podcast and its episodes from your account on this server. To subscribe
          again you’ll need its feed link.
        </p>
      )}
      {feed && !leaving && (
        <div className="app-podcast-manage">
          <p>
            {count(feed.episodes)} · {refreshText(feed)}
            {enabled && (
              <span className="ta-secondary">
                <br />
                Next refresh at {timeOfDay(feed.nextRefresh)}
              </span>
            )}
          </p>
          {feed.failed && (
            <p className="ta-secondary">
              The episodes from the last good refresh stay here. If the feed’s link has expired,
              replace it.
            </p>
          )}
          {error && (
            <p className="app-error" role="alert">
              {error}
            </p>
          )}
          {enabled && (
            <>
              <Button
                disabled={state.busy}
                onClick={() => change(() => integrations.podcastRefresh(feed.id), "Refreshed.")}
              >
                {state.busy ? "Working…" : "Refresh now"}
              </Button>
              <SecretForm
                label="New link for this podcast"
                hint="Use this when the same podcast gives you a new private link. If it doesn’t work, the old link stays."
                submit="Replace link"
                busy={state.busy}
                onSubmit={(url) =>
                  change(() => integrations.podcastReplace(feed.id, url), "Replaced the link.")
                }
              />
            </>
          )}
          <p role="status" className="ta-secondary">
            {done}
          </p>
          <Button variant="ghost" disabled={state.busy} onClick={() => setLeaving(true)}>
            Unsubscribe
          </Button>
        </div>
      )}
    </Dialog>
  );
}

function PodcastList({
  state,
  onOpen,
}: {
  state: Snapshot<IntegrationStatus>;
  /** Left out while podcasts are off: they can only be managed. */
  onOpen?: ((feed: PodcastSubscription) => void) | undefined;
}) {
  const [managing, setManaging] = useState<string | null>(null);
  const feeds = state.data?.podcasts.feeds ?? [];
  return (
    <>
      <ul className="app-podcasts" role="list" aria-label="Your podcasts">
        {feeds.map((f) => {
          const text = (
            <>
              <Artwork
                src={artUrl(f.artworkId, 192)}
                seed={f.title}
                alt=""
                size={56}
                loading="lazy"
              />
              <span className="app-podcasts__text">
                <span className="app-podcasts__title">{f.title}</span>
                {f.author && <span className="ta-secondary">{f.author}</span>}
                <span className="ta-secondary">
                  {count(f.episodes)} · {refreshText(f)}
                </span>
              </span>
            </>
          );
          return (
            <li key={f.id}>
              {onOpen ? (
                <button type="button" className="app-podcasts__open" onClick={() => onOpen(f)}>
                  {text}
                </button>
              ) : (
                <div className="app-podcasts__open">{text}</div>
              )}
              <IconButton
                disabled={state.busy}
                label={`Manage ${f.title}`}
                icon={<Settings2 size={18} />}
                onClick={() => setManaging(f.id)}
              />
            </li>
          );
        })}
      </ul>
      <PodcastDialog
        key={managing}
        feed={feeds.find((f) => f.id === managing) ?? null}
        state={state}
        onClose={() => setManaging(null)}
      />
    </>
  );
}

/** `results` shows the episodes found for a search of the subscriptions. */
export function PodcastsHome({
  state,
  onOpen,
  results,
}: {
  state: Snapshot<IntegrationStatus>;
  onOpen: (place: ProviderPlace) => void;
  results: (q: string) => React.ReactNode;
}) {
  const [addError, setAddError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [query, setQuery] = useState("");
  const [term, setTerm] = useState("");
  useEffect(() => {
    const t = setTimeout(() => setTerm(query.trim()), 400);
    return () => clearTimeout(t);
  }, [query]);
  if (!state.data)
    return state.problem ? (
      <div className="app-podcast-problem" role="alert">
        <p className="app-error">{state.problem}</p>
        <Button size="sm" onClick={state.reload}>
          Try again
        </Button>
      </div>
    ) : (
      <AlbumGridSkeleton label="Loading podcasts…" count={6} />
    );
  const { feeds } = state.data.podcasts;
  const full = feeds.length >= MAX_FEEDS;
  const add = (
    <Button
      icon={<Plus size={16} />}
      disabled={full || state.busy}
      onClick={() => {
        setAddError(null);
        setAdding(true);
      }}
    >
      Add podcast
    </Button>
  );
  return (
    <div className="app-provider-home">
      {feeds.length > 0 ? (
        <>
          <div className="app-podcast-tools">
            <TextField
              label="Search your podcasts"
              hideLabel
              type="search"
              placeholder="Search your podcasts"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            {add}
          </div>
          {full && (
            <p className="ta-secondary">
              You have {MAX_FEEDS} podcasts, the most one account can have.
            </p>
          )}
          {query.trim() ? (
            term && results(term)
          ) : (
            <PodcastList
              state={state}
              onOpen={(f) =>
                onOpen({
                  provider: "podcasts",
                  kind: "album",
                  id: f.id,
                  title: f.title,
                  subtitle: f.author,
                  artworkId: f.artworkId,
                })
              }
            />
          )}
        </>
      ) : (
        <EmptyState
          icon={<Podcast size={22} />}
          title="No podcasts yet"
          body="Add a podcast by its feed link. Your subscriptions are only on your account."
          action={add}
        />
      )}
      <Dialog
        open={adding}
        onClose={() => setAdding(false)}
        title="Add podcast"
        actions={<Button onClick={() => setAdding(false)}>Cancel</Button>}
      >
        {adding && (
          <div className="app-podcast-manage">
            <SecretForm
              label="Feed link"
              hint="An RSS or Atom link that starts with https://. Private links work too, and stay on your server."
              submit={state.busy ? "Adding…" : "Add podcast"}
              primary
              busy={state.busy}
              onSubmit={(url) => {
                setAddError(null);
                void state
                  .run(() => integrations.podcastAdd(url), setAddError)
                  .then((ok) => ok && setAdding(false));
              }}
            />
            {addError && (
              <p className="app-error" role="alert">
                {addError}
              </p>
            )}
          </div>
        )}
      </Dialog>
    </div>
  );
}

/** Settings: leaving podcasts stays possible after an admin turned them off. */
export function PodcastsOffSection({ state }: { state: Snapshot<IntegrationStatus> }) {
  const podcasts = state.data?.podcasts;
  if (!podcasts || podcasts.enabled || !podcasts.feeds.length) return null;
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="podcasts-title">
      <h2 id="podcasts-title" className="ta-title">
        Podcasts
      </h2>
      <p className="ta-secondary">
        An admin turned podcasts off on this server. Your subscriptions are kept and work again when
        they’re turned on. You can still unsubscribe.
      </p>
      <PodcastList state={state} />
    </Glass>
  );
}
