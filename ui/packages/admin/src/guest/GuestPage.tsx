/** The page a room's guests open from the invitation link: request songs and vote. */
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { Music, Plus, ThumbsUp } from "lucide-react";
import { Button, EmptyState, Glass, IconButton, TextField } from "@tonearm/design";
import {
  GuestError,
  MAX_PENDING,
  SEARCH_LIMIT,
  SEARCH_MAX,
  SEARCH_MIN,
  guestApi,
  guestSession,
  positionNow,
  type GuestAction,
  type GuestSession,
  type GuestView,
  type Invitation,
  type Song,
} from "./guestApi";
import "./guest.css";

const POLL_MS = 1000;
/** After "too many requests", wait this long before asking again. */
const BACK_OFF_MS = 10_000;

const clock = (ms: number) => {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};
const message = (e: unknown) => (e instanceof Error ? e.message : "Something went wrong.");

export function GuestPage({ invitation }: { invitation: Invitation | null }) {
  const [session, setSession] = useState<GuestSession | null>(() => {
    const saved = guestSession.load();
    // A new link for another room replaces the session from the old one.
    return saved && (!invitation || saved.room === invitation.room) ? saved : null;
  });
  const [first, setFirst] = useState<GuestView | null>(null);
  const [expired, setExpired] = useState(false);

  const leave = useCallback(() => {
    guestSession.clear();
    setSession(null);
    setFirst(null);
    setExpired(true);
  }, []);

  if (session) return <Room session={session} first={first} onExpired={leave} />;
  if (invitation && !expired)
    return (
      <Join
        invitation={invitation}
        onJoined={(s, view) => {
          guestSession.save(s);
          setFirst(view);
          setSession(s);
        }}
      />
    );
  return (
    <main className="guest guest--center">
      <EmptyState
        icon={<Music size={28} />}
        title={expired ? "You’re no longer in the room" : "This link doesn’t open a room"}
        body={
          expired
            ? "The room ended, or the host replaced the link or removed you. Scan the host’s QR code or open their link again to rejoin."
            : "Ask the host for the room’s link, or scan its QR code."
        }
        action={
          expired && invitation ? (
            <Button variant="primary" onClick={() => setExpired(false)}>
              Join again
            </Button>
          ) : undefined
        }
      />
    </main>
  );
}

function Join({
  invitation,
  onJoined,
}: {
  invitation: Invitation;
  onJoined: (s: GuestSession, view: GuestView) => void;
}) {
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) return setError("Enter a name the host and other guests will see.");
    setBusy(true);
    setError(null);
    guestApi.join(invitation.room, invitation.invite, trimmed).then(
      (r) => onJoined({ room: invitation.room, token: r.token, guestId: r.guestId }, r.room),
      (err: unknown) => {
        setBusy(false);
        setError(
          err instanceof GuestError && err.expired
            ? "This link no longer works. Ask the host for a new one."
            : message(err),
        );
      },
    );
  };
  return (
    <main className="guest guest--center">
      <Glass as="section" className="guest__card guest__join" aria-labelledby="guest-join">
        <span className="ta-label">Tonearm</span>
        <h1 id="guest-join" className="ta-headline">
          Join the room
        </h1>
        <p className="ta-secondary">
          Request songs and vote for what plays next. No account needed.
        </p>
        <form onSubmit={submit} className="guest__form">
          <TextField
            label="Your name"
            value={name}
            maxLength={64}
            autoFocus
            autoComplete="nickname"
            error={error ?? undefined}
            onChange={(e) => {
              setName(e.target.value);
              setError(null);
            }}
          />
          <Button variant="primary" type="submit" disabled={busy}>
            Join
          </Button>
        </form>
      </Glass>
    </main>
  );
}

/** Polls the room once a second while visible, one request at a time; older answers are dropped. */
function useGuestRoom(session: GuestSession, first: GuestView | null, onExpired: () => void) {
  const [view, setView] = useState<{ view: GuestView | null; receivedAt: number }>(() => ({
    view: first,
    receivedAt: first ? Date.now() : 0,
  }));
  const [error, setError] = useState<string | null>(null);
  const newest = useRef(first?.serverMs ?? 0);
  const busy = useRef(false);
  const pausedUntil = useRef(0);
  const expire = useRef(onExpired);
  useEffect(() => {
    expire.current = onExpired;
  });

  const accept = useCallback((v: GuestView) => {
    if (v.serverMs < newest.current) return;
    newest.current = v.serverMs;
    setView({ view: v, receivedAt: Date.now() });
    setError(null);
  }, []);
  const failed = useCallback((e: unknown) => {
    if (e instanceof GuestError && e.expired) return expire.current();
    if (e instanceof GuestError && e.status === 429) pausedUntil.current = Date.now() + BACK_OFF_MS;
    setError(message(e));
  }, []);

  const poll = useCallback(async () => {
    if (busy.current || Date.now() < pausedUntil.current) return;
    busy.current = true;
    try {
      accept(await guestApi.view(session));
    } catch (e) {
      failed(e);
    } finally {
      busy.current = false;
    }
  }, [session, accept, failed]);

  useEffect(() => {
    queueMicrotask(() => void poll());
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") void poll();
    }, POLL_MS);
    const back = () => {
      if (document.visibilityState === "visible") void poll();
    };
    document.addEventListener("visibilitychange", back);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", back);
    };
  }, [poll]);

  const act = useCallback(
    async (action: GuestAction) => {
      if (Date.now() < pausedUntil.current) {
        setError("Too many requests. Wait a moment.");
        return false;
      }
      try {
        accept(await guestApi.act(session, action));
        return true;
      } catch (e) {
        failed(e);
        // A rejected vote or request: show the list as it is now.
        void poll();
        return false;
      }
    },
    [session, accept, failed, poll],
  );
  return { ...view, error, act, failed };
}

function Room({
  session,
  first,
  onExpired,
}: {
  session: GuestSession;
  first: GuestView | null;
  onExpired: () => void;
}) {
  const { view, receivedAt, error, act, failed } = useGuestRoom(session, first, onExpired);
  const [busy, setBusy] = useState(false);
  const run = async (action: GuestAction) => {
    setBusy(true);
    const ok = await act(action);
    setBusy(false);
    return ok;
  };
  if (!view)
    return (
      <main className="guest guest--center">
        {error ? (
          <p className="admin-error" role="alert">
            {error}
          </p>
        ) : (
          <p role="status" className="ta-secondary">
            Opening the room…
          </p>
        )}
      </main>
    );
  const pending = view.requests.filter((r) => r.mine).length;
  const winning = !view.queued ? view.requests[0] : undefined;
  return (
    <main className="guest">
      <header className="guest__head">
        <span className="ta-label">Tonearm · Shared listening</span>
        <h1 className="ta-headline">{view.name}</h1>
      </header>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      <NowPlaying view={view} receivedAt={receivedAt} />
      <Glass as="section" className="guest__card" aria-labelledby="guest-next">
        <h2 id="guest-next" className="ta-label">
          Up next
        </h2>
        {view.queued ? (
          <SongText song={view.queued} />
        ) : winning ? (
          <p>
            {winning.track.title}{" "}
            <span className="ta-secondary">
              · winning with {winning.votes} {winning.votes === 1 ? "vote" : "votes"}
            </span>
          </p>
        ) : (
          <p className="ta-secondary">Nothing requested yet. Be the first.</p>
        )}
      </Glass>
      <Glass as="section" className="guest__card" aria-labelledby="guest-requests">
        <h2 id="guest-requests" className="ta-title">
          Requests
        </h2>
        <p className="ta-tertiary">
          The song with the most votes near the end of the current one plays next. You can have{" "}
          {MAX_PENDING} requests waiting.
        </p>
        {view.requests.length > 0 && (
          <ol className="guest__list" aria-label="Requests, most votes first">
            {view.requests.map((b, i) => (
              <li key={b.id} data-winning={i === 0 && !view.queued ? "" : undefined}>
                <span className="guest__text">
                  <span>{b.track.title}</span>
                  <span className="ta-tertiary">
                    {b.track.artist} ·{" "}
                    {b.queuing
                      ? "Going next…"
                      : b.mine
                        ? "Your request"
                        : `Requested by ${b.requestedBy}`}
                  </span>
                </span>
                <span className="ta-data ta-secondary guest__votes">{b.votes}</span>
                <IconButton
                  label={
                    b.voted
                      ? `Take back your vote for ${b.track.title}`
                      : `Vote for ${b.track.title}`
                  }
                  icon={<ThumbsUp size={16} />}
                  aria-pressed={b.voted}
                  disabled={busy || b.queuing}
                  onClick={() => void run({ type: "vote", requestId: b.id, up: !b.voted })}
                />
              </li>
            ))}
          </ol>
        )}
        <Search
          session={session}
          full={pending >= MAX_PENDING}
          busy={busy}
          onFailed={failed}
          onRequest={(id) => run({ type: "request", trackId: id })}
        />
      </Glass>
    </main>
  );
}

function SongText({ song }: { song: Song }) {
  return (
    <p className="guest__song">
      <span>{song.title}</span>
      <span className="ta-secondary">{[song.artist, song.album].filter(Boolean).join(" · ")}</span>
    </p>
  );
}

function NowPlaying({ view, receivedAt }: { view: GuestView; receivedAt: number }) {
  const [now, setNow] = useState(() => Date.now());
  const playing = view.playback.state === "playing";
  useEffect(() => {
    if (!playing) return;
    const timer = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(timer);
  }, [playing]);
  const song = view.playback.current;
  const at = positionNow(view, receivedAt, Math.max(now, receivedAt));
  const pct = song && song.durationMs > 0 ? Math.min(100, (at / song.durationMs) * 100) : 0;
  return (
    <Glass as="section" className="guest__card" aria-labelledby="guest-now">
      <h2 id="guest-now" className="ta-label">
        {playing ? "Now playing" : view.playback.state === "paused" ? "Paused" : "Stopped"}
      </h2>
      {song ? (
        <>
          <SongText song={song} />
          <div className="guest__progress">
            <span className="ta-data ta-tertiary">{clock(at)}</span>
            <span className="guest__bar" role="presentation">
              <span style={{ inlineSize: `${pct}%` }} />
            </span>
            <span className="ta-data ta-tertiary">{clock(song.durationMs)}</span>
          </div>
        </>
      ) : (
        <p className="ta-secondary">Nothing is playing yet.</p>
      )}
    </Glass>
  );
}

function Search({
  session,
  full,
  busy,
  onFailed,
  onRequest,
}: {
  session: GuestSession;
  full: boolean;
  busy: boolean;
  onFailed: (e: unknown) => void;
  onRequest: (trackId: number) => Promise<boolean>;
}) {
  const [query, setQuery] = useState("");
  // Results belong to the query they answer; a changed query hides them until its own arrive.
  const [results, setResults] = useState<{ q: string; tracks: Song[] } | null>(null);
  const q = query.trim();
  const searchable = q.length >= SEARCH_MIN && q.length <= SEARCH_MAX;
  const found = searchable && results?.q === q ? results.tracks : null;
  useEffect(() => {
    if (!searchable) return;
    let live = true;
    const timer = setTimeout(() => {
      guestApi.search(session, q).then(
        (r) => {
          if (live) setResults({ q, tracks: r.tracks.slice(0, SEARCH_LIMIT) });
        },
        (e: unknown) => {
          if (live) onFailed(e);
        },
      );
    }, 350);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [q, searchable, session, onFailed]);
  return (
    <div className="guest__search">
      <TextField
        label="Request a song"
        type="search"
        placeholder="Title, artist or album"
        maxLength={SEARCH_MAX}
        value={query}
        hint={
          full
            ? `You have ${MAX_PENDING} requests waiting. Request more once one plays.`
            : undefined
        }
        onChange={(e) => setQuery(e.target.value)}
      />
      {found?.length === 0 && <p className="ta-tertiary">No songs match.</p>}
      {found && found.length > 0 && (
        <ul className="guest__list" aria-label="Songs to request">
          {found.map((t) => (
            <li key={t.id}>
              <span className="guest__text">
                <span>{t.title}</span>
                <span className="ta-tertiary">
                  {t.artist} · {t.album}
                </span>
              </span>
              <Button
                size="sm"
                variant="ghost"
                icon={<Plus size={16} />}
                disabled={busy || full}
                onClick={() =>
                  void onRequest(t.id).then((ok) => {
                    if (ok) setQuery("");
                  })
                }
              >
                Request
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
