/** Shared listening: the rooms on Tonearm Connect, making one, and an open room. */
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import {
  ArrowLeft,
  ChevronRight,
  Copy,
  Link2,
  Pause,
  Play,
  Plus,
  RefreshCw,
  SkipForward,
  Square,
  ThumbsUp,
  Trash2,
  Users,
  X,
} from "lucide-react";
import { encode } from "uqr";
import {
  Button,
  Checkbox,
  Dialog,
  Glass,
  IconButton,
  SelectField,
  Slider,
  TextField,
} from "@tonearm/design";
import { errorText, library, server, type Track } from "./bridge";
import { cast } from "./castBridge";
import { connect } from "./connectBridge";
import { useNoticeStore } from "./notices";
import { Head, Problem } from "./screens";
import {
  MAX_FOLLOWERS,
  MAX_ROOMS,
  NAME_LIMIT,
  OFFSET_LIMIT_MS,
  activeRoom,
  driftText,
  endsText,
  inviteLink,
  inviteLinks,
  loopbackLink,
  positionNow,
  requestable,
  rooms,
  sameTarget,
  syncLabel,
  targetKey,
  useInviteLink,
  useRoom,
  type Ballot,
  type Endpoint,
  type Follower,
  type HostView,
  type RoomAction,
  type RoomSummary,
  type RoomTarget,
  type Song,
} from "./roomApi";

const clock = (ms: number) => {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};
const songLine = (s: Song) => [s.artist, s.album].filter(Boolean).join(" · ");
const votesText = (n: number) => `${n.toLocaleString()} ${n === 1 ? "vote" : "votes"}`;
const stateText = { playing: "Playing", paused: "Paused", stopped: "Stopped" } as const;

// Outputs a room can use ------------------------------------------------------------------

export interface Candidate {
  target: RoomTarget;
  name: string;
  detail: string;
}

/**
 * Players with Tonearm Connect turned on (this device too, if it's one) and receivers saved on
 * the server. A receiver found on the network has to be saved before a room can use it.
 */
async function loadCandidates(): Promise<Candidate[]> {
  const [directory, saved] = await Promise.allSettled([connect.list(), cast.saved()]);
  const players =
    directory.status === "fulfilled"
      ? directory.value.players.map<Candidate>((p) => ({
          target: { type: "connect", player: p.id },
          name: p.here ? `${p.name} (this device)` : p.name,
          detail: "Tonearm Connect",
        }))
      : [];
  const receivers =
    saved.status === "fulfilled"
      ? saved.value.map<Candidate>((r) => ({
          target: { type: "cast", device: r.id },
          name: r.device.name,
          detail: r.device.protocol === "upnp" ? "UPnP / DLNA" : "Chromecast",
        }))
      : [];
  if (directory.status === "rejected" && saved.status === "rejected") throw directory.reason;
  return [...players, ...receivers];
}

function useCandidates(open: boolean) {
  const [list, setList] = useState<Candidate[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!open) return;
    let live = true;
    loadCandidates().then(
      (c) => {
        if (live) setList(c);
      },
      (e: unknown) => {
        if (live) setError(errorText(e));
      },
    );
    return () => {
      live = false;
    };
  }, [open]);
  return { list, error };
}

// Tonearm Connect → Shared listening ----------------------------------------------------

/** The rooms this account runs, refreshed while shown, and Create room. */
export function SharedListening({
  narrow,
  onOpen,
}: {
  narrow: boolean;
  onOpen: (room: Pick<RoomSummary, "id" | "name">) => void;
}) {
  const [list, setList] = useState<RoomSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const load = useCallback(() => {
    rooms.list().then(
      (r) => {
        setList(r);
        setError(null);
        // A room ended elsewhere stops being offered in track menus.
        const active = activeRoom.get();
        if (active && !r.some((x) => x.id === active.id)) activeRoom.set(null);
      },
      (e: unknown) => setError(errorText(e)),
    );
  }, []);
  useEffect(() => {
    load();
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") load();
    }, 10_000);
    return () => clearInterval(timer);
  }, [load]);
  const full = (list?.length ?? 0) >= MAX_ROOMS;
  return (
    <section className="app-connect-group" aria-labelledby="rooms-title">
      <h2 id="rooms-title" className="ta-title">
        Shared listening
      </h2>
      <p className="ta-secondary app-measure">
        Play the same music on several players at once. Guests with a link can request songs and
        vote for what plays next.
      </p>
      {error && <Problem message={error} />}
      {list && list.length > 0 && (
        <ul className="app-devices" aria-label="Rooms">
          {list.map((r) => (
            <li key={r.id}>
              <button type="button" className="app-device" onClick={() => onOpen(r)}>
                <Users size={18} aria-hidden="true" />
                <span className="app-device__text">
                  <span>{r.name}</span>
                  <span className="ta-tertiary">
                    {r.leader.name} · {endsText(r.expiresAt)}
                  </span>
                </span>
                <ChevronRight size={16} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="app-receiver-actions">
        <Button
          icon={<Plus size={16} />}
          disabled={full}
          title={full ? `You can run up to ${MAX_ROOMS} rooms at once.` : undefined}
          onClick={() => setCreating(true)}
        >
          Create room
        </Button>
        {full && <span className="ta-tertiary">End a room to make another.</span>}
      </div>
      {creating && (
        <CreateRoomDialog
          sheet={narrow}
          onClose={() => setCreating(false)}
          onCreated={(view) => {
            setCreating(false);
            load();
            onOpen(view);
          }}
        />
      )}
    </section>
  );
}

/** The guest link for a room view that carries one, built from the server address. */
async function keepLink(view: HostView) {
  if (view.invitePath === undefined) return;
  const info = view.invitePath ? await server.status() : null;
  inviteLinks.set(view.id, info && view.invitePath ? inviteLink(info.url, view.invitePath) : null);
}

function CreateRoomDialog({
  sheet,
  onClose,
  onCreated,
}: {
  sheet: boolean;
  onClose: () => void;
  onCreated: (view: HostView) => void;
}) {
  const { list, error: loadError } = useCandidates(true);
  const [name, setName] = useState("Listening room");
  const [leader, setLeader] = useState("");
  const [guests, setGuests] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const chosen = list?.find((c) => targetKey(c.target) === leader) ?? list?.[0];
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) return setError("Give the room a name.");
    if (!chosen) return;
    setBusy(true);
    setError(null);
    rooms
      .create(trimmed, chosen.target, guests)
      .then(async (view) => {
        await keepLink(view);
        onCreated(view);
      })
      .catch((err: unknown) => {
        setBusy(false);
        setError(errorText(err));
      });
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title="Create room"
      variant={sheet ? "sheet" : "dialog"}
      swipeToClose={sheet}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            type="submit"
            form="app-shared-room-create"
            disabled={busy || !chosen}
          >
            Create room
          </Button>
        </>
      }
    >
      <form id="app-shared-room-create" className="app-shared-room-form" onSubmit={submit}>
        <TextField
          label="Name"
          value={name}
          maxLength={NAME_LIMIT}
          autoFocus
          onChange={(e) => {
            setName(e.target.value);
            setError(null);
          }}
        />
        {list && list.length > 0 && chosen && (
          <SelectField
            label="Leader"
            hint="Plays the room’s music; other outputs follow it. Use a player that’s idle or playing from the server library. It keeps its queue when the room ends."
            value={targetKey(chosen.target)}
            options={list.map((c) => ({
              value: targetKey(c.target),
              label: `${c.name} · ${c.detail}`,
            }))}
            onChange={(e) => setLeader(e.target.value)}
          />
        )}
        {list?.length === 0 && (
          <p className="ta-secondary">
            No players to lead a room. Turn on Tonearm Connect on a device, or save a receiver on
            the server first.
          </p>
        )}
        {!list && !loadError && (
          <p role="status" className="ta-secondary">
            Finding players…
          </p>
        )}
        <Checkbox
          label="Let guests join with a link"
          hint="Anyone with the link can request songs and vote, without an account. You can turn this on later."
          checked={guests}
          onChange={(e) => setGuests(e.target.checked)}
        />
        {(error || loadError) && <Problem message={error ?? loadError ?? ""} />}
      </form>
    </Dialog>
  );
}

// An open room --------------------------------------------------------------------------

type Confirm =
  | { kind: "end" }
  | { kind: "replace-link" }
  | { kind: "guests-off" }
  | { kind: "attach"; candidate: Candidate };

/** Runs room actions one at a time and shows what went wrong. */
function useActions(act: (a: RoomAction) => Promise<HostView>) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = useCallback(
    async (action: RoomAction) => {
      setBusy(true);
      setError(null);
      try {
        return await act(action);
      } catch (e) {
        setError(errorText(e));
        return null;
      } finally {
        setBusy(false);
      }
    },
    [act],
  );
  return { busy, error, run, clear: () => setError(null) };
}

export function RoomScreen({
  id,
  narrow,
  onBack,
}: {
  id: string;
  narrow: boolean;
  onBack: () => void;
}) {
  const live = useRoom(id);
  const { view, receivedAt } = live;
  const { busy, error, run } = useActions(live.act);
  const notices = useNoticeStore();
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const [inviting, setInviting] = useState(false);
  const [adding, setAdding] = useState(false);
  const [tuning, setTuning] = useState<string | null>(null);

  const roomId = view?.id;
  const roomName = view?.name;
  useEffect(() => {
    if (roomId && roomName) activeRoom.set({ id: roomId, name: roomName });
  }, [roomId, roomName]);
  const leaveEnded = useEffectEvent(() => {
    if (activeRoom.get()?.id === id) activeRoom.set(null);
    inviteLinks.set(id, null);
    notices?.show({ id: "room", message: "The room has ended." });
    onBack();
  });
  useEffect(() => {
    if (live.ended) leaveEnded();
  }, [live.ended]);

  const end = async (stop: boolean) => {
    setConfirm(null);
    try {
      if (stop) await live.act({ type: "stop" });
      await rooms.end(id);
      if (activeRoom.get()?.id === id) activeRoom.set(null);
      inviteLinks.set(id, null);
      notices?.show({ id: "room", message: `Ended ${view?.name ?? "the room"}` });
      onBack();
    } catch (e) {
      notices?.show({
        id: "room",
        tone: "problem",
        message: `Couldn’t end the room: ${errorText(e)}`,
      });
    }
  };
  const setInvites = async (enabled: boolean) => {
    setConfirm(null);
    const next = await run({ type: "invite", enabled });
    if (next) await keepLink(next);
  };

  if (!view) {
    return (
      <>
        <Button
          variant="ghost"
          icon={<ArrowLeft size={16} />}
          onClick={onBack}
          className="app-back"
        >
          Tonearm Connect
        </Button>
        {live.error ? (
          <Problem message={live.error} />
        ) : (
          <p role="status" className="ta-secondary">
            Opening the room…
          </p>
        )}
      </>
    );
  }

  const following = view.followers.find((f) => targetKey(f.output.target) === tuning) ?? null;
  const invite = (
    <InvitePanel
      view={view}
      busy={busy}
      onEnable={() => void setInvites(true)}
      onReplace={() => setConfirm({ kind: "replace-link" })}
      onDisable={() => setConfirm({ kind: "guests-off" })}
      onKick={(guestId) => void run({ type: "kick", guestId })}
    />
  );

  return (
    <div className="app-shared-room">
      <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={onBack} className="app-back">
        Tonearm Connect
      </Button>
      <div className="app-shared-room__head">
        <Head label="Shared listening" title={view.name} />
        <div className="app-shared-room__head-tools">
          <span className="ta-tertiary">{endsText(view.expiresAt)}</span>
          {narrow && (
            <Button size="sm" icon={<Link2 size={16} />} onClick={() => setInviting(true)}>
              Invite
            </Button>
          )}
          <Button
            size="sm"
            variant="ghost"
            icon={<Trash2 size={16} />}
            onClick={() => setConfirm({ kind: "end" })}
          >
            End room
          </Button>
        </div>
      </div>
      {live.error && <Problem message={live.error} />}
      {error && <Problem message={error} />}

      <div className="app-shared-room__grid">
        <div className="app-shared-room__main">
          <NowPlaying view={view} receivedAt={receivedAt} busy={busy} run={run} />
          <Requests view={view} busy={busy} run={run} />
        </div>
        <div className="app-shared-room__side">
          {!narrow && (
            <Glass as="section" className="app-shared-room__card" aria-labelledby="room-guests">
              <h2 id="room-guests" className="ta-title">
                Guests
              </h2>
              {invite}
            </Glass>
          )}
          <Outputs
            view={view}
            narrow={narrow}
            busy={busy}
            run={run}
            onAdd={() => setAdding(true)}
            onTune={(f) => setTuning(targetKey(f.output.target))}
          />
        </div>
      </div>

      {/* Phones: invitations and output adjustments in sheets. */}
      <Dialog
        open={narrow && inviting}
        onClose={() => setInviting(false)}
        title="Invite guests"
        variant="sheet"
        swipeToClose
      >
        {narrow && inviting && invite}
      </Dialog>
      <Dialog
        open={!!following}
        onClose={() => setTuning(null)}
        title={following?.output.name ?? "Output"}
        variant={narrow ? "sheet" : "dialog"}
        swipeToClose={narrow}
      >
        {following && (
          <FollowerControls
            leader={view.leader}
            follower={following}
            busy={busy}
            run={run}
            onRemoved={() => setTuning(null)}
          />
        )}
      </Dialog>
      {adding && (
        <AddOutputDialog
          sheet={narrow}
          view={view}
          onClose={() => setAdding(false)}
          onPick={(candidate) => {
            setAdding(false);
            setConfirm({ kind: "attach", candidate });
          }}
        />
      )}
      <ConfirmDialog
        confirm={confirm}
        roomName={view.name}
        onClose={() => setConfirm(null)}
        onEnd={(stop) => void end(stop)}
        onReplace={() => void setInvites(true)}
        onDisable={() => void setInvites(false)}
        onAttach={(target) => {
          setConfirm(null);
          void run({ type: "attach", target, offsetMs: 0 });
        }}
      />
    </div>
  );
}

function ConfirmDialog({
  confirm,
  roomName,
  onClose,
  onEnd,
  onReplace,
  onDisable,
  onAttach,
}: {
  confirm: Confirm | null;
  roomName: string;
  onClose: () => void;
  onEnd: (stop: boolean) => void;
  onReplace: () => void;
  onDisable: () => void;
  onAttach: (target: RoomTarget) => void;
}) {
  const content: { title: string; body: ReactNode; actions: ReactNode } | null = !confirm
    ? null
    : confirm.kind === "end"
      ? {
          title: `End ${roomName}?`,
          body: "Guests lose access and voting ends. Followers stop following. The leader keeps its queue.",
          actions: (
            <>
              <Button onClick={onClose}>Cancel</Button>
              <Button onClick={() => onEnd(true)}>Stop music and end</Button>
              <Button variant="primary" onClick={() => onEnd(false)}>
                End room
              </Button>
            </>
          ),
        }
      : confirm.kind === "replace-link"
        ? {
            title: "Replace the guest link?",
            body: "The old link stops working. Guests who joined with it are signed out, and their requests and votes are cleared.",
            actions: (
              <>
                <Button onClick={onClose}>Cancel</Button>
                <Button variant="primary" onClick={onReplace}>
                  Replace link
                </Button>
              </>
            ),
          }
        : confirm.kind === "guests-off"
          ? {
              title: "Turn off guests?",
              body: "The link stops working. Guests are signed out, and their requests and votes are cleared.",
              actions: (
                <>
                  <Button onClick={onClose}>Cancel</Button>
                  <Button variant="primary" onClick={onDisable}>
                    Turn off guests
                  </Button>
                </>
              ),
            }
          : {
              title: `Add ${confirm.candidate.name}?`,
              body: "It stops what it’s playing and replaces its queue with the room’s music.",
              actions: (
                <>
                  <Button onClick={onClose}>Cancel</Button>
                  <Button variant="primary" onClick={() => onAttach(confirm.candidate.target)}>
                    Add output
                  </Button>
                </>
              ),
            };
  return (
    <Dialog
      open={!!content}
      onClose={onClose}
      title={content?.title ?? ""}
      actions={content?.actions}
    >
      <p>{content?.body}</p>
    </Dialog>
  );
}

// Now playing on the leader -------------------------------------------------------------

function NowPlaying({
  view,
  receivedAt,
  busy,
  run,
}: {
  view: HostView;
  receivedAt: number;
  busy: boolean;
  run: (a: RoomAction) => Promise<HostView | null>;
}) {
  const { playback, queued, requests, leader, held } = view;
  const song = playback.current;
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (playback.state !== "playing") return;
    const timer = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(timer);
  }, [playback.state]);
  const position = positionNow(view, receivedAt, Math.max(now, receivedAt));
  const seek = useSeek((positionMs) => void run({ type: "seek", positionMs }));
  const shown = seek.value ?? position;
  const playing = playback.state === "playing";
  const winning = !queued ? requests[0] : undefined;
  return (
    <Glass
      as="section"
      className="app-shared-room__card app-shared-room__now"
      aria-labelledby="room-now"
    >
      <div className="app-shared-room__leader">
        <span className="ta-label" id="room-now">
          Leader · {leader.name}
        </span>
        <span className="ta-tertiary">{stateText[playback.state]}</span>
      </div>
      {view.error && <Problem message={view.error} />}
      {song ? (
        <div className="app-shared-room__song">
          <span className="ta-title">{song.title}</span>
          <span className="ta-secondary">{songLine(song)}</span>
        </div>
      ) : (
        <p className="ta-secondary">
          Nothing is playing. Request a song, or start the leader’s queue.
        </p>
      )}
      {song && (
        <div className="app-shared-room__progress">
          <span className="ta-data ta-tertiary">{clock(shown)}</span>
          <Slider
            label="Seek"
            value={shown}
            max={Math.max(1, song.durationMs)}
            step={1000}
            valueText={`${clock(shown)} of ${clock(song.durationMs)}`}
            disabled={busy}
            onChange={seek.change}
            onPointerDown={seek.down}
            onPointerUp={seek.up}
            onPointerCancel={seek.up}
          />
          <span className="ta-data ta-tertiary">{clock(song.durationMs)}</span>
        </div>
      )}
      <div className="app-shared-room__transport">
        <Button
          variant="primary"
          icon={playing ? <Pause size={16} /> : <Play size={16} />}
          disabled={busy}
          onClick={() => void run({ type: playing ? "pause" : "play" })}
        >
          {playing ? "Pause" : "Play"}
        </Button>
        <Button
          icon={<Square size={16} />}
          disabled={busy || playback.state === "stopped"}
          onClick={() => void run({ type: "stop" })}
        >
          Stop
        </Button>
        <Button
          icon={<SkipForward size={16} />}
          disabled={busy}
          onClick={() => void run({ type: "next" })}
        >
          Next
        </Button>
      </div>
      {held && playback.state !== "playing" && (
        <p className="ta-tertiary">Held until you press Play. Requests wait too.</p>
      )}
      <div className="app-shared-room__next">
        <span className="ta-label">Up next</span>
        {queued ? (
          <span>
            {queued.title} <span className="ta-secondary">· {queued.artist}</span>
          </span>
        ) : winning ? (
          <span>
            {winning.track.title}{" "}
            <span className="ta-secondary">· winning with {votesText(winning.votes)}</span>
          </span>
        ) : (
          <span className="ta-secondary">The leader’s queue</span>
        )}
      </div>
    </Glass>
  );
}

/** A seek that's sent once the thumb is let go, or after a pause in key presses. */
function useSeek(commit: (ms: number) => void) {
  const [value, setValue] = useState<number | null>(null);
  const holding = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const latest = useRef<number | null>(null);
  const send = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    if (latest.current !== null) commit(latest.current);
    latest.current = null;
    setValue(null);
  };
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  return {
    value,
    change: (v: number) => {
      latest.current = v;
      setValue(v);
      if (holding.current) return;
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(send, 400);
    },
    down: () => {
      holding.current = true;
    },
    up: () => {
      holding.current = false;
      send();
    },
  };
}

// Requests and votes ----------------------------------------------------------------------

function Requests({
  view,
  busy,
  run,
}: {
  view: HostView;
  busy: boolean;
  run: (a: RoomAction) => Promise<HostView | null>;
}) {
  const guestName = (b: Ballot) => (b.guestId === 0 ? "You" : b.requestedBy);
  return (
    <Glass as="section" className="app-shared-room__card" aria-labelledby="room-requests">
      <h2 id="room-requests" className="ta-title">
        Requests
      </h2>
      <RequestSearch busy={busy} onRequest={(trackId) => run({ type: "request", trackId })} />
      {view.requests.length === 0 ? (
        <p className="ta-tertiary">
          No requests yet. The most votes near the end of a song wins, and it plays next.
        </p>
      ) : (
        <ol className="app-shared-room__requests" aria-label="Requests, most votes first">
          {view.requests.map((b, i) => (
            <li key={b.id} data-winning={i === 0 && !view.queued ? "" : undefined}>
              <span className="app-shared-room__rank ta-data ta-tertiary">{i + 1}</span>
              <span className="app-device__text">
                <span>{b.track.title}</span>
                <span className="ta-tertiary">
                  {b.track.artist} · {b.queuing ? "Going next…" : `Requested by ${guestName(b)}`}
                </span>
              </span>
              <span className="ta-data ta-secondary app-shared-room__votes">{b.votes}</span>
              <IconButton
                label={
                  b.voted ? `Take back your vote for ${b.track.title}` : `Vote for ${b.track.title}`
                }
                icon={<ThumbsUp size={16} />}
                aria-pressed={b.voted}
                disabled={busy || b.queuing}
                onClick={() => void run({ type: "vote", requestId: b.id, up: !b.voted })}
              />
              <IconButton
                label={`Dismiss ${b.track.title}`}
                icon={<X size={16} />}
                disabled={busy || b.queuing}
                onClick={() => void run({ type: "dismiss", requestId: b.id })}
              />
            </li>
          ))}
        </ol>
      )}
    </Glass>
  );
}

/** Finds server library tracks to request. */
function RequestSearch({
  busy,
  onRequest,
}: {
  busy: boolean;
  onRequest: (trackId: number) => Promise<HostView | null>;
}) {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<{ q: string; tracks: Track[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const q = query.trim();
  const found = q.length >= 2 && results?.q === q ? results.tracks : null;
  useEffect(() => {
    if (q.length < 2) return;
    let live = true;
    const timer = setTimeout(() => {
      library.search(q).then(
        (r) => {
          if (live) {
            setResults({ q, tracks: r.tracks.filter(requestable).slice(0, 25) });
            setError(null);
          }
        },
        (e: unknown) => {
          if (live) setError(errorText(e));
        },
      );
    }, 250);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [q]);
  return (
    <div className="app-shared-room__search">
      <TextField
        label="Request a song"
        hideLabel
        type="search"
        placeholder="Request a song from the server library"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      {error && <Problem message={error} />}
      {found && found.length === 0 && <p className="ta-tertiary">No songs match.</p>}
      {found && found.length > 0 && (
        <ul className="app-shared-room__found" aria-label="Songs to request">
          {found.map((t) => (
            <li key={t.id}>
              <span className="app-device__text">
                <span>{t.title}</span>
                <span className="ta-tertiary">
                  {t.artist.name} · {t.album.name}
                </span>
              </span>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() =>
                  void onRequest(t.id).then((v) => {
                    if (v) setQuery("");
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

// Guests ------------------------------------------------------------------------------------

function InvitePanel({
  view,
  busy,
  onEnable,
  onReplace,
  onDisable,
  onKick,
}: {
  view: HostView;
  busy: boolean;
  onEnable: () => void;
  onReplace: () => void;
  onDisable: () => void;
  onKick: (guestId: number) => void;
}) {
  const link = useInviteLink(view.id);
  const notices = useNoticeStore();
  if (!view.invitesEnabled)
    return (
      <div className="app-shared-room__invite">
        <p className="ta-secondary">
          Guests are off. Turn them on to get a link anyone can open in a browser to request songs
          and vote.
        </p>
        <div className="app-receiver-actions">
          <Button icon={<Link2 size={16} />} disabled={busy} onClick={onEnable}>
            Turn on guests
          </Button>
        </div>
      </div>
    );
  return (
    <div className="app-shared-room__invite">
      {link ? (
        <>
          <QrCode text={link} label="Guest link as a QR code" />
          <p className="app-shared-room__link ta-data">{link}</p>
          {loopbackLink(link) && (
            <Problem message="This link points at the device that opens it. Sign in with the server’s network address so guests can reach it." />
          )}
          {link.startsWith("http:") && !loopbackLink(link) && (
            <p className="ta-tertiary">
              The link isn’t encrypted. Guests on the same network can still use it.
            </p>
          )}
          <div className="app-receiver-actions">
            <Button
              icon={<Copy size={16} />}
              onClick={() =>
                void navigator.clipboard.writeText(link).then(
                  () => notices?.show({ id: "room", message: "Copied the guest link" }),
                  () =>
                    notices?.show({
                      id: "room",
                      tone: "problem",
                      message: "Couldn’t copy the link",
                    }),
                )
              }
            >
              Copy link
            </Button>
          </div>
        </>
      ) : (
        <p className="ta-secondary">
          Guests can join with the link made earlier. It’s only shown once; replace it to show a new
          one here.
        </p>
      )}
      <div className="app-receiver-actions">
        <Button variant="ghost" icon={<RefreshCw size={16} />} disabled={busy} onClick={onReplace}>
          Replace link
        </Button>
        <Button variant="ghost" disabled={busy} onClick={onDisable}>
          Turn off guests
        </Button>
      </div>
      <h3 className="ta-label">
        {view.guests.length === 0
          ? "No guests yet"
          : `${view.guests.length} ${view.guests.length === 1 ? "guest" : "guests"}`}
      </h3>
      {view.guests.length > 0 && (
        <>
          <ul className="app-shared-room__guests" aria-label="Guests">
            {view.guests.map((g) => (
              <li key={g.id}>
                <span>{g.name}</span>
                <IconButton
                  label={`Remove ${g.name}`}
                  icon={<X size={16} />}
                  disabled={busy}
                  onClick={() => onKick(g.id)}
                />
              </li>
            ))}
          </ul>
          <p className="ta-tertiary">Anyone you remove can join again while the link works.</p>
        </>
      )}
    </div>
  );
}

/** A QR code drawn from tokens: dark modules on a light square in either theme. */
export function QrCode({ text, label }: { text: string; label: string }) {
  const path = useMemo(() => {
    const { data } = encode(text, { ecc: "M", border: 2 });
    let d = "";
    data.forEach((row, y) =>
      row.forEach((on, x) => {
        if (on) d += `M${x} ${y}h1v1h-1z`;
      }),
    );
    return { d, size: data.length };
  }, [text]);
  return (
    <svg
      className="app-qr"
      role="img"
      aria-label={label}
      viewBox={`0 0 ${path.size} ${path.size}`}
      shapeRendering="crispEdges"
    >
      <rect className="app-qr__paper" width={path.size} height={path.size} />
      <path className="app-qr__ink" d={path.d} />
    </svg>
  );
}

// Outputs ------------------------------------------------------------------------------------

function Outputs({
  view,
  narrow,
  busy,
  run,
  onAdd,
  onTune,
}: {
  view: HostView;
  narrow: boolean;
  busy: boolean;
  run: (a: RoomAction) => Promise<HostView | null>;
  onAdd: () => void;
  onTune: (f: Follower) => void;
}) {
  const full = view.followers.length >= MAX_FOLLOWERS;
  return (
    <Glass as="section" className="app-shared-room__card" aria-labelledby="room-outputs">
      <h2 id="room-outputs" className="ta-title">
        Outputs
      </h2>
      <ul className="app-shared-room__outputs" aria-label="Outputs">
        <li>
          <span className="app-device__text">
            <span>{view.leader.name}</span>
            <span className="ta-tertiary">Leader · {stateText[view.playback.state]}</span>
          </span>
        </li>
        {view.followers.map((f) => (
          <li key={targetKey(f.output.target)}>
            {narrow ? (
              <button type="button" className="app-device" onClick={() => onTune(f)}>
                <FollowerSummary leader={view.leader} follower={f} />
                <ChevronRight size={16} aria-hidden="true" />
              </button>
            ) : (
              <FollowerControls leader={view.leader} follower={f} busy={busy} run={run} />
            )}
          </li>
        ))}
      </ul>
      <div className="app-receiver-actions">
        <Button
          icon={<Plus size={16} />}
          disabled={busy || full}
          title={
            full ? `A room can have up to ${MAX_FOLLOWERS} outputs besides the leader.` : undefined
          }
          onClick={onAdd}
        >
          Add output
        </Button>
      </div>
      <p className="ta-tertiary">
        A positive delay plays an output later, to line up with slower ones. If a player restarted,
        its queue was replaced or a Sonos group changed, remove it and add it again. A different
        leader needs a new room.
      </p>
    </Glass>
  );
}

function FollowerSummary({ leader, follower: f }: { leader: Endpoint; follower: Follower }) {
  return (
    <span className="app-device__text">
      <span>{f.output.name}</span>
      <span className="ta-tertiary">
        {syncLabel(leader, f.output)} · {stateText[f.state]}
        {f.offsetMs ? ` · ${f.offsetMs > 0 ? "+" : ""}${f.offsetMs} ms` : ""}
      </span>
      <span className="ta-tertiary">{driftText(f)}</span>
      {f.error && <span className="app-shared-room__output-error">{f.error}</span>}
    </span>
  );
}

/** Delay, resync and remove for one output. Positive delays play it later. */
function FollowerControls({
  leader,
  follower: f,
  busy,
  run,
  onRemoved,
}: {
  leader: Endpoint;
  follower: Follower;
  busy: boolean;
  run: (a: RoomAction) => Promise<HostView | null>;
  onRemoved?: () => void;
}) {
  // What was just sent shows until the room answers; otherwise the room's value, which
  // follows changes made on other controllers.
  const [sending, setSending] = useState<number | null>(null);
  const offset = sending ?? f.offsetMs;
  const target = f.output.target;
  const commit = (ms: number) => {
    const clamped = Math.max(-OFFSET_LIMIT_MS, Math.min(OFFSET_LIMIT_MS, Math.round(ms)));
    if (clamped === f.offsetMs) return;
    setSending(clamped);
    void run({ type: "offset", target, offsetMs: clamped }).finally(() => setSending(null));
  };
  const seek = useSeek(commit);
  const shown = seek.value ?? offset;
  return (
    <div className="app-shared-room__follower">
      <FollowerSummary leader={leader} follower={f} />
      {f.error && <Problem message={f.error} />}
      <div className="app-shared-room__offset">
        <span className="ta-secondary">Delay</span>
        <Slider
          label={`Delay for ${f.output.name}`}
          value={shown}
          min={-OFFSET_LIMIT_MS}
          max={OFFSET_LIMIT_MS}
          step={10}
          valueText={`${shown} milliseconds`}
          disabled={busy}
          onChange={seek.change}
          onPointerDown={seek.down}
          onPointerUp={seek.up}
          onPointerCancel={seek.up}
        />
        <span className="ta-data app-shared-room__offset-value">
          {shown > 0 ? "+" : ""}
          {shown} ms
        </span>
        <Button size="sm" variant="ghost" disabled={busy || offset === 0} onClick={() => commit(0)}>
          Reset
        </Button>
      </div>
      <div className="app-receiver-actions">
        <Button
          size="sm"
          icon={<RefreshCw size={16} />}
          disabled={busy}
          onClick={() => void run({ type: "resync", target })}
        >
          Resync
        </Button>
        <Button
          size="sm"
          variant="ghost"
          disabled={busy}
          onClick={() =>
            void run({ type: "detach", target }).then((v) => {
              if (v) onRemoved?.();
            })
          }
        >
          Remove
        </Button>
      </div>
    </div>
  );
}

function AddOutputDialog({
  sheet,
  view,
  onClose,
  onPick,
}: {
  sheet: boolean;
  view: HostView;
  onClose: () => void;
  onPick: (c: Candidate) => void;
}) {
  const { list, error } = useCandidates(true);
  const used = [view.leader.target, ...view.followers.map((f) => f.output.target)];
  const free = list?.filter((c) => !used.some((t) => sameTarget(t, c.target)));
  return (
    <Dialog
      open
      onClose={onClose}
      title="Add output"
      variant={sheet ? "sheet" : "dialog"}
      swipeToClose={sheet}
    >
      <p className="ta-secondary">
        Players with Tonearm Connect and receivers saved on the server. An output can be in one room
        at a time.
      </p>
      {error && <Problem message={error} />}
      {!list && !error && (
        <p role="status" className="ta-secondary">
          Finding players…
        </p>
      )}
      {free?.length === 0 && <p className="ta-tertiary">Every output is already in the room.</p>}
      {free && free.length > 0 && (
        <ul className="app-devices" aria-label="Outputs to add">
          {free.map((c) => (
            <li key={targetKey(c.target)}>
              <button type="button" className="app-device" onClick={() => onPick(c)}>
                <span className="app-device__text">
                  <span>{c.name}</span>
                  <span className="ta-tertiary">
                    {c.detail} ·{" "}
                    {syncLabel(view.leader, { ...c, timed: c.target.type === "connect" })}
                  </span>
                </span>
                <ChevronRight size={16} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}
