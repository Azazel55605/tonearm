/** Player state, driven by events from the Rust engine. */
import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { overallStatus, parseSignalPath, type SignalPath } from "@tonearm/design";
import {
  errorText,
  library,
  player,
  server,
  type AndroidSnapshot,
  type PlayerEvent,
  type OutputBuffer,
  type Track,
} from "./bridge";

import { radio, type Station, type RadioStatus } from "./radio";

export type PlaybackState = "stopped" | "playing" | "paused";

export interface PlayerState {
  radio: RadioStatus | null;
  queue: Track[];
  index: number;
  state: PlaybackState;
  positionMs: number;
  /** Android keeps showing the user's target while the decoder refills at a seek. */
  seekTargetMs: number | null;
  bufferedMs: number | null;
  outputBuffer: OutputBuffer | null;
  signalPath: SignalPath;
  /** The last problem the engine reported, shown until playback moves on. */
  error: string | null;
  skippedOffline: number;
  /** Metadata staged before the engine confirms a queue change. */
  known: Record<string, Track>;
  shuffle: boolean;
  repeat: "off" | "all" | "one";
}

export const emptyPath: SignalPath = { stages: [] };

export const initialPlayer: PlayerState = {
  radio: null,
  queue: [],
  index: 0,
  state: "stopped",
  positionMs: 0,
  seekTargetMs: null,
  bufferedMs: null,
  outputBuffer: null,
  signalPath: emptyPath,
  error: null,
  skippedOffline: 0,
  known: {},
  shuffle: false,
  repeat: "off",
};

function remember(known: Record<string, Track>, tracks: Track[]): Record<string, Track> {
  const next = { ...known };
  for (const t of tracks) next[String(t.id)] = t;
  return next;
}

type Action =
  | { type: "clearNotice" }
  | { type: "snapshot"; snapshot: AndroidSnapshot }
  | { type: "event"; event: PlayerEvent }
  | { type: "load"; queue: Track[]; index: number }
  | { type: "insert"; tracks: Track[]; at: number }
  | { type: "seek"; ms: number; waitForDecoder?: boolean }
  | { type: "error"; message: string };

export function safePath(raw: unknown): SignalPath {
  try {
    return parseSignalPath(raw);
  } catch {
    return emptyPath;
  }
}

export function reduce(s: PlayerState, a: Action): PlayerState {
  switch (a.type) {
    case "clearNotice":
      return { ...s, skippedOffline: 0 };
    case "snapshot":
      return {
        ...a.snapshot,
        radio: a.snapshot.radio ?? null,
        bufferedMs: a.snapshot.bufferedMs ?? null,
        outputBuffer: null,
        seekTargetMs: null,
        signalPath: safePath(a.snapshot.signalPath),
        known: remember({}, a.snapshot.queue),
        skippedOffline: a.snapshot.skippedOffline || s.skippedOffline,
        shuffle: a.snapshot.shuffle ?? s.shuffle,
        repeat: a.snapshot.repeat ?? s.repeat,
      };
    case "load":
      return {
        ...s,
        queue: a.queue,
        outputBuffer: null,
        index: a.index,
        positionMs: 0,
        bufferedMs: null,
        seekTargetMs: null,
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
      return a.waitForDecoder
        ? { ...s, seekTargetMs: a.ms, bufferedMs: null }
        : { ...s, positionMs: a.ms, seekTargetMs: null };
    case "error":
      return { ...s, error: a.message, seekTargetMs: null };
    case "event": {
      const e = a.event;
      switch (e.type) {
        case "state":
          return {
            ...s,
            state: e.state,
            outputBuffer: e.state === "stopped" ? null : s.outputBuffer,
            seekTargetMs: e.state === "stopped" ? null : s.seekTargetMs,
            bufferedMs: e.state === "stopped" ? null : s.bufferedMs,
          };
        case "track":
          return {
            ...s,
            index: e.index,
            outputBuffer: null,
            positionMs: 0,
            bufferedMs: null,
            seekTargetMs: null,
            signalPath: emptyPath,
            error: null,
          };
        case "outputBuffer":
          return { ...s, outputBuffer: e };
        case "buffered":
          return { ...s, bufferedMs: e.ms };
        case "position":
          return {
            ...s,
            positionMs: e.ms,
            seekTargetMs: e.ms === s.seekTargetMs ? null : s.seekTargetMs,
          };
        case "signalPath":
          return { ...s, signalPath: safePath(e.path), error: null };
        case "error":
          return { ...s, error: e.message, seekTargetMs: null };
        case "skippedOffline":
          return { ...s, skippedOffline: e.count };
        case "queueEnded":
          return { ...s, positionMs: 0, bufferedMs: null, seekTargetMs: null };
        case "radio":
          return { ...s, radio: e.radio };
        case "remember":
          return { ...s, known: remember(s.known, e.tracks) };
        case "queue": {
          const queue = e.ids.flatMap((id) => s.known[id] ?? []);
          if (!s.radio) return { ...s, queue, index: e.index };
          // Drop played history pruned by the engine, keeping staged inserts.
          const removed = new Set(s.queue.map((track) => String(track.id)));
          for (const id of e.ids) removed.delete(id);
          const known = Object.fromEntries(
            Object.entries(s.known).filter(([id]) => !removed.has(id)),
          );
          return { ...s, queue, known, index: e.index };
        }
        case "modes":
          return { ...s, shuffle: e.shuffle, repeat: e.repeat };
        case "output":
          return { ...s, signalPath: emptyPath, error: null, outputBuffer: null };
      }
    }
  }
  return s;
}

export function usePlayer(android: boolean) {
  const [s, dispatch] = useReducer(reduce, initialPlayer);
  useEffect(() => {
    if (!s.skippedOffline) return;
    const timeout = setTimeout(() => dispatch({ type: "clearNotice" }), 8000);
    return () => clearTimeout(timeout);
  }, [s.skippedOffline]);
  const [startup, setStartup] = useState<"loading" | "native" | "legacy">("loading");

  useEffect(() => {
    let stop: (() => void) | undefined;
    let live = true;
    const sync = async () => {
      if (!android || document.hidden) return;
      try {
        const snapshot = await player.androidSnapshot();
        if (live && snapshot) dispatch({ type: "snapshot", snapshot });
      } catch (e) {
        if (live) dispatch({ type: "error", message: errorText(e) });
      }
    };
    void player
      .listen((event) => {
        if (android && event.type === "skippedOffline") void sync();
        else dispatch({ type: "event", event });
      })
      .then(async (unlisten) => {
        if (!live) return unlisten();
        stop = unlisten;
        const recovered = await player.recover();
        if (live) await sync();
        if (live) setStartup(recovered ? "native" : "legacy");
      })
      .catch(async (e: unknown) => {
        // Preserve the newer native checkpoint when its media is unavailable.
        if (live) await sync();
        if (!live) return;
        dispatch({ type: "error", message: errorText(e) });
        setStartup("native");
      });
    document.addEventListener("visibilitychange", sync);
    return () => {
      live = false;
      document.removeEventListener("visibilitychange", sync);
      stop?.();
    };
  }, [android]);

  const run = useCallback((p: Promise<unknown>) => {
    p.catch((e: unknown) => dispatch({ type: "error", message: errorText(e) }));
  }, []);

  const playTracks = useCallback(
    (tracks: Track[], start: number) => {
      dispatch({ type: "load", queue: tracks, index: start });
      run(player.load(tracks, start, { withMetadata: android }));
    },
    [android, run],
  );

  const enqueue = useCallback(
    (tracks: Track[], where: "next" | "end") => {
      if (s.queue.length === 0) return playTracks(tracks, 0);
      const at = where === "next" ? s.index + 1 : s.queue.length;
      dispatch({ type: "insert", tracks, at });
      run(player.insert(tracks, at, android));
    },
    [s.queue.length, s.index, android, playTracks, run],
  );

  return {
    ...s,
    ready: startup !== "loading",
    nativeResume: startup === "native",
    current: s.queue[s.index] ?? null,
    playing: s.state === "playing",
    playTracks,
    startRadio: (station: Station) => run(radio.start(station)),
    continueRadio: (discovery: number) => run(radio.continue(discovery)),
    stopRadio: () => run(radio.stop()),
    playPause: () => run(player.command(s.state === "playing" ? "pause" : "play")),
    /** Stops, e.g. to leave a live station. */
    stop: () => run(player.command("stop")),
    next: () => run(player.command("next")),
    previous: () => run(player.command("previous")),
    seek: (sec: number) => {
      const ms = Math.max(0, Math.round(sec * 1000));
      dispatch({ type: "seek", ms, waitForDecoder: android && s.state !== "stopped" });
      run(player.seek(ms));
    },
    enqueue,
    removeAt: (i: number) => run(player.queue("remove", i)),
    move: (from: number, to: number) => run(player.queue("move", from, to)),
    jump: (i: number) => run(player.queue("jump", i)),
    clearUpcoming: () => run(player.queue("clearUpcoming")),
    toggleShuffle: () => run(player.modes({ shuffle: !s.shuffle })),
    /** Off → all → one → off. */
    cycleRepeat: () =>
      run(
        player.modes({ repeat: s.repeat === "off" ? "all" : s.repeat === "all" ? "one" : "off" }),
      ),
    /** Plays the whole library in random order. */
    shuffleLibrary: () =>
      run(
        library.random().then((tracks) => {
          if (tracks.length) playTracks(tracks, 0);
        }),
      ),
    /** Loads a saved queue, paused at `positionMs` into track `index`. */
    restore: (tracks: Track[], index: number, positionMs: number) => {
      dispatch({ type: "load", queue: tracks, index });
      dispatch({ type: "seek", ms: positionMs });
      run(player.load(tracks, index, { play: false, positionMs, withMetadata: android }));
    },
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
export function useServerReports(
  p: PlayerState & { current: Track | null },
  output: string,
  enabled = true,
) {
  const latest = useRef({ ...p, output });
  useEffect(() => {
    latest.current = { ...p, output };
  });
  // Keep the final stop behind any report already in flight. Drop superseded
  // heartbeats and commands intended for a stream the listener has left.
  const tail = useRef(Promise.resolve());
  const trackId = p.current && p.current.id > 0 && p.state !== "stopped" ? p.current.id : null;
  const pathKnown = p.signalPath.stages.length > 0;
  useEffect(() => {
    if (!enabled) return;
    let live = true;
    const send = () => {
      tail.current = tail.current
        .then(async () => {
          if (!live) return;
          const s = latest.current;
          const command = await server.report(
            trackId === null
              ? null
              : {
                  trackId,
                  positionMs: Math.round(s.positionMs),
                  state: s.state,
                  output: s.output,
                  signalPath: s.signalPath.stages.length ? overallStatus(s.signalPath) : null,
                },
          );
          if (live && trackId !== null && command) await player.command(command);
        })
        .catch(() => {});
    };
    send();
    const id =
      trackId !== null && p.state === "playing" ? setInterval(send, REPORT_EVERY_MS) : undefined;
    return () => {
      live = false;
      clearInterval(id);
    };
  }, [trackId, p.state, pathKnown, output, enabled]);
}

/** Where playback was, saved so the next start can carry on. */
interface Saved {
  tracks: Track[];
  index: number;
  positionMs: number;
}

const RESUME_KEY = "tonearm.resume";

export function loadSaved(key = RESUME_KEY): Saved | null {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return null;
    const s = JSON.parse(raw) as Saved;
    return Array.isArray(s.tracks) && s.tracks.length > 0 ? s : null;
  } catch {
    return null;
  }
}

/**
 * Rust checkpoints playback even on a fresh install with no prior session.
 * The webview only imports old saves. Serializing every track here on each
 * position update blocks playback controls and can exceed the storage quota.
 */
export function useResume(p: Player, key = RESUME_KEY, previousKey?: string) {
  const restored = useRef(false);
  useEffect(() => {
    if (restored.current || !p.ready) return;
    restored.current = true;
    if (p.nativeResume) return;
    let saved = loadSaved(key);
    if (!saved && previousKey) {
      saved = loadSaved(previousKey);
      if (saved) {
        try {
          localStorage.setItem(key, JSON.stringify(saved));
          localStorage.removeItem(previousKey);
        } catch {
          /* Playback can still resume without persistent storage. */
        }
      }
    }
    if (!saved || p.queue.length > 0) return;
    const index = Math.min(saved.index, saved.tracks.length - 1);
    p.restore(saved.tracks, index, saved.positionMs);
  }, [p, key, previousKey]);

  // Retire the scoped legacy copy once native recovery has supplied a queue
  // or that account's queue was explicitly emptied. Keep a failed migration
  // available for retry on the next launch.
  const hadQueue = useRef<string | null>(null);
  const hasQueue = p.queue.length > 0;
  useEffect(() => {
    if (!p.ready) return;
    const cleared = !hasQueue && hadQueue.current === key;
    hadQueue.current = hasQueue ? key : null;
    if (cleared || (p.nativeResume && hasQueue && !p.error)) {
      try {
        localStorage.removeItem(key);
      } catch {
        // Storage can be disabled. Native recovery still takes precedence.
      }
    }
  }, [hasQueue, key, p.ready, p.nativeResume, p.error]);
}
