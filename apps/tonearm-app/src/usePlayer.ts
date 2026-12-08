/** Player state, driven by events from the Rust engine. */
import { useCallback, useEffect, useReducer, useRef } from "react";
import { overallStatus, parseSignalPath, type SignalPath } from "@tonearm/design";
import { errorText, player, server, type PlayerEvent, type Track } from "./bridge";

export type PlaybackState = "stopped" | "playing" | "paused";

export interface PlayerState {
  queue: Track[];
  index: number;
  state: PlaybackState;
  positionMs: number;
  signalPath: SignalPath;
  /** The last problem the engine reported, shown until playback moves on. */
  error: string | null;
  /** Every track the queue has held, by id, to rebuild it from queue events. */
  known: Record<string, Track>;
}

export const emptyPath: SignalPath = { stages: [] };

export const initialPlayer: PlayerState = {
  queue: [],
  index: 0,
  state: "stopped",
  positionMs: 0,
  signalPath: emptyPath,
  error: null,
  known: {},
};

function remember(known: Record<string, Track>, tracks: Track[]): Record<string, Track> {
  const next = { ...known };
  for (const t of tracks) next[String(t.id)] = t;
  return next;
}

type Action =
  | { type: "event"; event: PlayerEvent }
  | { type: "load"; queue: Track[]; index: number }
  | { type: "insert"; tracks: Track[]; at: number }
  | { type: "seek"; ms: number }
  | { type: "error"; message: string };

function safePath(raw: unknown): SignalPath {
  try {
    return parseSignalPath(raw);
  } catch {
    return emptyPath;
  }
}

export function reduce(s: PlayerState, a: Action): PlayerState {
  switch (a.type) {
    case "load":
      return {
        ...s,
        queue: a.queue,
        index: a.index,
        positionMs: 0,
        signalPath: emptyPath,
        error: null,
        known: remember(s.known, a.queue),
      };
    case "insert": {
      // Shown at once; the engine's queue event confirms the order.
      const at = Math.min(a.at, s.queue.length);
      return {
        ...s,
        queue: [...s.queue.slice(0, at), ...a.tracks, ...s.queue.slice(at)],
        index: at <= s.index && s.queue.length > 0 ? s.index + a.tracks.length : s.index,
        known: remember(s.known, a.tracks),
      };
    }
    case "seek":
      return { ...s, positionMs: a.ms };
    case "error":
      return { ...s, error: a.message };
    case "event": {
      const e = a.event;
      switch (e.type) {
        case "state":
          return { ...s, state: e.state };
        case "track":
          return { ...s, index: e.index, positionMs: 0, signalPath: emptyPath, error: null };
        case "position":
          return { ...s, positionMs: e.ms };
        case "signalPath":
          return { ...s, signalPath: safePath(e.path) };
        case "error":
          return { ...s, error: e.message };
        case "queueEnded":
          return { ...s, positionMs: 0 };
        case "queue":
          return {
            ...s,
            queue: e.ids.flatMap((id) => {
              const t = s.known[id];
              return t ? [t] : [];
            }),
            index: e.index,
          };
        case "output":
          return { ...s, state: "stopped", positionMs: 0, signalPath: emptyPath };
      }
    }
  }
  return s;
}

export function usePlayer() {
  const [s, dispatch] = useReducer(reduce, initialPlayer);

  useEffect(() => {
    let stop: (() => void) | undefined;
    let live = true;
    void player
      .listen((event) => dispatch({ type: "event", event }))
      .then((unlisten) => {
        if (live) stop = unlisten;
        else unlisten();
      });
    return () => {
      live = false;
      stop?.();
    };
  }, []);

  const run = useCallback((p: Promise<unknown>) => {
    p.catch((e: unknown) => dispatch({ type: "error", message: errorText(e) }));
  }, []);

  const playTracks = useCallback(
    (tracks: Track[], start: number) => {
      dispatch({ type: "load", queue: tracks, index: start });
      run(player.load(tracks, start));
    },
    [run],
  );

  return {
    ...s,
    current: s.queue[s.index] ?? null,
    playing: s.state === "playing",
    playTracks,
    playPause: () => run(player.command(s.state === "playing" ? "pause" : "play")),
    next: () => run(player.command("next")),
    previous: () => run(player.command("previous")),
    seek: (sec: number) => {
      dispatch({ type: "seek", ms: sec * 1000 });
      run(player.seek(sec * 1000));
    },
    /** Plays these right after the current track (or starts them if nothing plays). */
    playNext: (tracks: Track[]) => {
      if (s.queue.length === 0) return playTracks(tracks, 0);
      dispatch({ type: "insert", tracks, at: s.index + 1 });
      run(player.insert(tracks, s.index + 1));
    },
    /** Adds these to the end of the queue. */
    addToQueue: (tracks: Track[]) => {
      if (s.queue.length === 0) return playTracks(tracks, 0);
      dispatch({ type: "insert", tracks, at: s.queue.length });
      run(player.insert(tracks, s.queue.length));
    },
    removeAt: (i: number) => run(player.queue("remove", i)),
    move: (from: number, to: number) => run(player.queue("move", from, to)),
    jump: (i: number) => run(player.queue("jump", i)),
    clearUpcoming: () => run(player.queue("clearUpcoming")),
  };
}

export type Player = ReturnType<typeof usePlayer>;

/** How often to tell the server we're still playing; also how quickly an
 * admin's Stop or Pause on the server reaches this app. */
const REPORT_EVERY_MS = 5_000;

/**
 * Keeps the server's Now streaming page current: reports on every track or
 * state change and every 5 seconds while playing, and follows an admin's
 * Pause or Stop from there. Failures are ignored; the
 * server simply stops listing the stream.
 */
export function useServerReports(p: PlayerState & { current: Track | null }, output: string) {
  const latest = useRef({ ...p, output });
  useEffect(() => {
    latest.current = { ...p, output };
  });
  const send = useCallback(() => {
    const s = latest.current;
    if (!s.current) return;
    void server
      .report({
        trackId: s.current.id,
        positionMs: Math.round(s.positionMs),
        state: s.state,
        output: s.output,
        signalPath: s.signalPath.stages.length ? overallStatus(s.signalPath) : null,
      })
      .then((command) => {
        // An admin paused or stopped this stream on the server.
        if (command === "pause") void player.command("pause");
        if (command === "stop") void player.command("stop");
      })
      .catch(() => {});
  }, []);
  const trackId = p.current?.id;
  const pathKnown = p.signalPath.stages.length > 0;
  useEffect(() => {
    send();
    if (p.state !== "playing") return;
    const id = setInterval(send, REPORT_EVERY_MS);
    return () => clearInterval(id);
  }, [send, trackId, p.state, pathKnown, output]);
}
