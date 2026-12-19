/**
 * The public guest page of a shared listening room. It talks to the room's guest endpoints
 * only: same-origin requests without cookies, authorised by the guest token the join returns.
 * It never uses the admin client or an account login.
 */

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
  queuing: boolean;
}
export interface GuestView {
  id: string;
  name: string;
  expiresAt: number;
  serverMs: number;
  playback: { state: RoomState; current: Song | null; positionMs: number; observedAt: number };
  queued: Song | null;
  held: boolean;
  requests: Ballot[];
}
export type GuestAction =
  { type: "request"; trackId: number } | { type: "vote"; requestId: number; up: boolean };

export const MAX_PENDING = 3;
export const SEARCH_MIN = 2;
export const SEARCH_MAX = 100;
export const SEARCH_LIMIT = 25;

export interface Invitation {
  room: string;
  invite: string;
}

export interface GuestSession {
  room: string;
  token: string;
  guestId: number;
}

/** Whether this page is a room's guest page, also behind a proxy prefix. */
export const isListenPath = (pathname: string) => /(^|\/)listen\/?$/.test(pathname);

/**
 * Reads the room and invitation from the link's fragment once, then removes the fragment so
 * the secret doesn't stay in the address bar, history or screenshots.
 */
export function captureInvitation(
  loc: Pick<Location, "hash" | "pathname"> = location,
): Invitation | null {
  const params = new URLSearchParams(loc.hash.slice(1));
  const room = params.get("room");
  const invite = params.get("invite");
  if (loc.hash) history.replaceState(null, "", loc.pathname);
  return room && invite ? { room, invite } : null;
}

/** The API next to the page: `/listen` → `/api/v1/`, `/prefix/listen` → `/prefix/api/v1/`. */
export function apiBase(href: string = location.href) {
  const url = new URL(href);
  url.pathname = url.pathname.replace(/listen\/?$/, "");
  url.search = "";
  url.hash = "";
  return new URL("api/v1/", url);
}

export class GuestError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
  /** The session or room is gone: a fresh invitation is needed. */
  get expired() {
    return this.status === 401 || this.status === 403 || this.status === 404 || this.status === 410;
  }
}

async function call<T>(
  path: string,
  options: { method?: "GET" | "POST"; token?: string; body?: unknown } = {},
): Promise<T> {
  const headers: Record<string, string> = { Accept: "application/json" };
  if (options.token) headers.Authorization = `Bearer ${options.token}`;
  if (options.body !== undefined) headers["Content-Type"] = "application/json";
  let response: Response;
  try {
    response = await fetch(new URL(path, apiBase()), {
      method: options.method ?? "GET",
      credentials: "omit",
      cache: "no-store",
      headers,
      ...(options.body !== undefined ? { body: JSON.stringify(options.body) } : {}),
    });
  } catch {
    throw new GuestError("Can’t reach the server. Check your connection.", 0);
  }
  if (response.status === 204) return null as T;
  const data: unknown = await response.json().catch(() => null);
  if (!response.ok) {
    const message =
      (data as { error?: { message?: string } } | null)?.error?.message ??
      (response.status === 429
        ? "Too many requests. Wait a moment."
        : "Something went wrong. Try again.");
    throw new GuestError(message, response.status);
  }
  return data as T;
}

const at = (room: string) => `rooms/${encodeURIComponent(room)}`;

export const guestApi = {
  join: (room: string, invite: string, name: string) =>
    call<{ token: string; guestId: number; room: GuestView }>(`${at(room)}/join`, {
      method: "POST",
      body: { invite, name },
    }),
  view: (s: GuestSession) => call<GuestView>(`${at(s.room)}/guest`, { token: s.token }),
  search: (s: GuestSession, query: string) =>
    call<{ tracks: Song[] }>(`${at(s.room)}/guest`, {
      method: "POST",
      token: s.token,
      body: { type: "search", query },
    }),
  act: (s: GuestSession, action: GuestAction) =>
    call<GuestView>(`${at(s.room)}/guest`, { method: "POST", token: s.token, body: action }),
};

// The session lasts as long as this tab ----------------------------------------------------

const KEY = "tonearm.guest";

export const guestSession = {
  load(): GuestSession | null {
    try {
      const raw = sessionStorage.getItem(KEY);
      return raw ? (JSON.parse(raw) as GuestSession) : null;
    } catch {
      return null;
    }
  },
  save(s: GuestSession) {
    try {
      sessionStorage.setItem(KEY, JSON.stringify(s));
    } catch {
      // Without storage the session lasts until the page is reloaded.
    }
  },
  clear() {
    try {
      sessionStorage.removeItem(KEY);
    } catch {
      // Nothing to clear.
    }
  },
};

/** Where playback is now, moved on by the server's and this page's elapsed time. */
export function positionNow(
  view: Pick<GuestView, "playback" | "serverMs">,
  receivedAt: number,
  now: number,
) {
  const { state, positionMs, observedAt, current } = view.playback;
  if (state !== "playing") return positionMs;
  const elapsed = Math.max(0, view.serverMs - observedAt) + Math.max(0, now - receivedAt);
  return Math.min(positionMs + elapsed, current?.durationMs ?? Infinity);
}
