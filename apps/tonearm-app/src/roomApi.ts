/**
 * Shared listening rooms: one leader plays, up to seven followers play along, and guests with
 * an invitation link request and vote for what plays next. The server runs the room; these are
 * its requests, the invitation link and the polling that keeps an open room view current.
 */
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { errorText, onDevice, server, type Track } from "./bridge";

export type RoomTarget = { type: "connect"; player: string } | { type: "cast"; device: number };
export interface Endpoint {
  target: RoomTarget;
  name: string;
  /** Follows a server clock cue rather than transport commands. */
  timed: boolean;
}
export type RoomState = "playing" | "paused" | "stopped";
export interface Song {
  id: number;
  title: string;
  artist: string;
  album: string;
  durationMs: number;
}
export interface Ballot {
  id: number;
  track: Song;
  votes: number;
  voted: boolean;
  mine: boolean;
  requestedBy: string;
  /** Being committed as the next track: no votes or dismissals until it's done. */
  queuing: boolean;
  /** Host views only; 0 is the host. */
  guestId?: number;
}
export interface Playback {
  state: RoomState;
  current: Song | null;
  positionMs: number;
  /** When the server saw `positionMs` (Unix ms). */
  observedAt: number;
}
export interface GuestView {
  id: string;
  name: string;
  expiresAt: number;
  /** The server's clock when it answered (Unix ms). */
  serverMs: number;
  playback: Playback;
  /** The winner, committed to play next. */
  queued: Song | null;
  /** Paused or stopped by the host: nothing advances until Play. */
  held: boolean;
  /** In the server's order: the first one is winning. */
  requests: Ballot[];
}
export interface Follower {
  output: Endpoint;
  offsetMs: number;
  /** Positive: ahead of where it should be. Null: no reading yet. */
  driftMs: number | null;
  measuredAt: number | null;
  state: RoomState;
  error: string | null;
}
export interface HostView extends GuestView {
  leader: Endpoint;
  guests: { id: number; name: string }[];
  invitesEnabled: boolean;
  error: string | null;
  followers: Follower[];
  /** Only on creation and invite changes; null with guests off. */
  invite?: string | null;
  invitePath?: string | null;
}
export interface RoomSummary {
  id: string;
  name: string;
  leader: Endpoint;
  expiresAt: number;
}

export type RoomAction =
  | { type: "play" | "pause" | "stop" | "next" }
  | { type: "seek"; positionMs: number }
  | { type: "request"; trackId: number }
  | { type: "vote"; requestId: number; up: boolean }
  | { type: "dismiss"; requestId: number }
  | { type: "invite"; enabled: boolean }
  | { type: "kick"; guestId: number }
  | { type: "attach"; target: RoomTarget; offsetMs: number }
  | { type: "offset"; target: RoomTarget; offsetMs: number }
  | { type: "resync" | "detach"; target: RoomTarget };

export const MAX_ROOMS = 4;
export const MAX_FOLLOWERS = 7;
export const OFFSET_LIMIT_MS = 5000;
export const NAME_LIMIT = 64;

const at = (id: string) => `rooms/${encodeURIComponent(id)}`;

export const rooms = {
  list: () => server.send<{ rooms: RoomSummary[] }>("GET", "rooms").then((r) => r.rooms),
  /** Guests start off unless asked for. The app adds the Pause history setting. */
  create: (name: string, leader: RoomTarget, guests: boolean) =>
    server.send<HostView>("POST", "rooms", { name, leader, guests }),
  get: (id: string) => server.send<HostView>("GET", at(id)),
  act: (id: string, action: RoomAction) => server.send<HostView>("POST", at(id), action),
  /** Ends voting and invitations and releases followers; the leader keeps playing. */
  end: (id: string) => server.send<null>("DELETE", at(id)),
};

export const sameTarget = (a: RoomTarget, b: RoomTarget) =>
  a.type === "connect"
    ? b.type === "connect" && a.player === b.player
    : b.type === "cast" && a.device === b.device;
export const targetKey = (t: RoomTarget) =>
  t.type === "connect" ? `connect:${t.player}` : `cast:${t.device}`;

/** Timed when both ends follow the server clock; otherwise it depends on the receiver. */
export const syncLabel = (leader: Endpoint, output: Endpoint) =>
  leader.timed && output.timed ? "Timed" : "Best effort";

/** Indexed server tracks only: not device files, streaming services or radio. */
export const requestable = (t: Pick<Track, "id" | "provider">) =>
  t.id > 0 && !onDevice(t.id) && t.id < 2 ** 50 && !t.provider;

/**
 * The guest link: the server address the app signed in with, without credentials, query or
 * fragment, with the path the server gave. The QR code encodes exactly this.
 */
export function inviteLink(serverUrl: string, invitePath: string) {
  const base = new URL(serverUrl);
  base.pathname = base.pathname.replace(/\/?$/, "/");
  base.search = "";
  base.hash = "";
  base.username = "";
  base.password = "";
  return new URL(invitePath, base).href;
}

/** A link guests' phones can't open: it points back at the guest's own device. */
export function loopbackLink(link: string) {
  const host = new URL(link).hostname.replace(/^\[|\]$/g, "");
  return (
    host === "localhost" || host.endsWith(".localhost") || /^127\./.test(host) || host === "::1"
  );
}

/**
 * Where playback is now: the server's position, moved on by how long ago the server saw it
 * and how long ago its answer arrived here.
 */
export function positionNow(
  view: Pick<GuestView, "playback" | "serverMs">,
  receivedAt: number,
  now: number,
) {
  const { state, positionMs, observedAt, current } = view.playback;
  if (state !== "playing") return positionMs;
  const elapsed = Math.max(0, view.serverMs - observedAt) + Math.max(0, now - receivedAt);
  const end = current?.durationMs ?? Infinity;
  return Math.min(positionMs + elapsed, end);
}

/** "Ends at 23:40", or tomorrow's date when it runs past midnight. */
export function endsText(expiresAt: number, now = Date.now()) {
  const end = new Date(expiresAt);
  const sameDay = end.toDateString() === new Date(now).toDateString();
  const time = end.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  return sameDay
    ? `Ends at ${time}`
    : `Ends ${end.toLocaleDateString(undefined, { weekday: "short" })} ${time}`;
}

export function driftText(f: Pick<Follower, "driftMs" | "measuredAt">, now = Date.now()) {
  if (f.driftMs === null || f.measuredAt === null) return "Not measured yet";
  const ms = Math.round(f.driftMs);
  const age = Math.max(0, Math.round((now - f.measuredAt) / 1000));
  const when = age < 2 ? "just now" : age < 90 ? `${age} s ago` : `${Math.round(age / 60)} min ago`;
  const by =
    Math.abs(ms) < 1
      ? "In sync"
      : `${Math.abs(ms).toLocaleString()} ms ${ms > 0 ? "ahead" : "behind"}`;
  return `${by} · measured ${when}`;
}

// Invitation links ------------------------------------------------------------------
// The server keeps only a hash, so the link exists only in the answer that made it. It's kept
// here, in memory, apart from the polled views that never carry it.

const links = new Map<string, string>();
const linkListeners = new Set<() => void>();
const emitLinks = () => {
  for (const l of linkListeners) l();
};
export const inviteLinks = {
  get: (room: string) => links.get(room) ?? null,
  set: (room: string, link: string | null) => {
    if (link) links.set(room, link);
    else links.delete(room);
    emitLinks();
  },
  subscribe: (listener: () => void) => {
    linkListeners.add(listener);
    return () => linkListeners.delete(listener);
  },
};
export const useInviteLink = (room: string) =>
  useSyncExternalStore(inviteLinks.subscribe, () => inviteLinks.get(room));

// The room a track menu requests into ---------------------------------------------------

let current: { id: string; name: string } | null = null;
const currentListeners = new Set<() => void>();
/** The last room opened here that's still running: menus offer to request tracks in it. */
export const activeRoom = {
  get: () => current,
  set: (room: { id: string; name: string } | null) => {
    if (room?.id === current?.id && room?.name === current?.name) return;
    current = room;
    for (const l of currentListeners) l();
  },
  subscribe: (listener: () => void) => {
    currentListeners.add(listener);
    return () => currentListeners.delete(listener);
  },
};
export const useActiveRoom = () => useSyncExternalStore(activeRoom.subscribe, activeRoom.get);

// Polling -----------------------------------------------------------------------------------

export const POLL_MS = 1000;

export interface RoomLive {
  view: HostView | null;
  /** When this device received `view` (performance-independent Unix ms). */
  receivedAt: number;
  error: string | null;
  /** The room ended or this account can't open it. */
  ended: boolean;
  /** Sends one action and shows the answer; throws its error for the caller to show. */
  act: (action: RoomAction) => Promise<HostView>;
  refresh: () => void;
}

/**
 * Polls an open room about once a second while the page is visible, one request at a time,
 * and right away on return. Answers older than the one shown are dropped.
 */
export function useRoom(id: string, load: (id: string) => Promise<HostView> = rooms.get): RoomLive {
  const [state, setState] = useState<{ view: HostView | null; receivedAt: number }>({
    view: null,
    receivedAt: 0,
  });
  const [error, setError] = useState<string | null>(null);
  const [ended, setEnded] = useState(false);
  const newest = useRef(0);
  const busy = useRef(false);

  const accept = useCallback((view: HostView) => {
    if (view.serverMs < newest.current) return;
    newest.current = view.serverMs;
    setState({ view, receivedAt: Date.now() });
    setError(null);
  }, []);

  const poll = useCallback(async () => {
    if (busy.current) return;
    busy.current = true;
    try {
      accept(await load(id));
    } catch (e) {
      const text = errorText(e);
      setError(text);
      // Gone after a restart, the 12-hour limit or someone ending it elsewhere.
      if (!/reach the server/i.test(text)) {
        try {
          const list = await rooms.list();
          if (!list.some((r) => r.id === id)) setEnded(true);
        } catch {
          // Still unknown: keep trying.
        }
      }
    } finally {
      busy.current = false;
    }
  }, [id, load, accept]);

  // A different room gets a fresh hook (the screen is keyed by room), so nothing to reset.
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
    async (action: RoomAction) => {
      const view = await rooms.act(id, action);
      accept(view);
      return view;
    },
    [id, accept],
  );

  return {
    view: state.view,
    receivedAt: state.receivedAt,
    error,
    ended,
    act,
    refresh: () => void poll(),
  };
}
