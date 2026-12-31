/** What the selected output is doing, whether that's this tab or another player. */
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useMemo,
  useState,
  useSyncExternalStore,
} from "react";
import type { SignalPath } from "@tonearm/design";
import type { BrowserPlayer } from "../index";
import type { LocalState } from "../local";
import type { RemoteView } from "../remote";
import type { PlayerApi, RemoteState, Repeat, Track } from "../client";
import { NO_PATH, setsVolume, unknownPath } from "./text";

/** Undefined while it's being looked up, null when it isn't available. */
export type Known = Track | null | undefined;
const BATCH = 200;

/** Looks up a remote queue's tracks, only those on screen. */
export class TrackLookup {
  private known = new Map<number, Track | null>();
  private asked = new Set<number>();
  private wanted: number[] = [];
  private listeners = new Set<() => void>();
  private version = 0;
  private retry: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly api: PlayerApi) {}
  subscribe = (notify: () => void) => {
    this.listeners.add(notify);
    return () => {
      this.listeners.delete(notify);
      if (!this.listeners.size) clearTimeout(this.retry);
    };
  };
  getVersion = () => this.version;
  get = (id: number): Known => this.known.get(id);
  want(ids: number[]) {
    this.wanted = ids;
    const missing = [...new Set(ids)].filter((id) => !this.known.has(id) && !this.asked.has(id));
    for (let i = 0; i < missing.length; i += BATCH) void this.read(missing.slice(i, i + BATCH));
  }
  private async read(ids: number[]) {
    for (const id of ids) this.asked.add(id);
    try {
      const rows = new Map((await this.api.outputs.tracks(ids)).map((t) => [t.id, t]));
      for (const id of ids) this.known.set(id, rows.get(id) ?? null);
      this.version++;
      this.listeners.forEach((fn) => fn());
    } catch {
      clearTimeout(this.retry);
      this.retry = setTimeout(() => {
        if (this.listeners.size) this.want(this.wanted);
      }, 5000);
    } finally {
      for (const id of ids) this.asked.delete(id);
    }
  }
}

export interface Playback {
  local: LocalState;
  remote: RemoteView;
  /** Null for a remote that hasn't answered. */
  state: LocalState | RemoteState | null;
  playing: boolean;
  length: number;
  index: number;
  /** The entry at a queue position. */
  at: (index: number) => { id: number; track: Known } | null;
  /** Says which entries are on screen, so a remote's are looked up. */
  show: (from: number, to: number) => void;
  current: Known;
  shuffle: boolean;
  repeat: Repeat;
  /** Commands have nowhere to go, or one is still on its way. */
  locked: boolean;
}

export function usePlayback(player: BrowserPlayer): Playback {
  const local = useSyncExternalStore(player.local.subscribe, player.local.getSnapshot);
  const remote = useSyncExternalStore(player.remote.subscribe, player.remote.getSnapshot);
  const { target, snapshot } = remote;
  // A new output starts over: what one may not show, another may.
  const lookup = useMemo(() => (target ? new TrackLookup(player.api) : null), [player, target]);
  const version = useSyncExternalStore(
    useCallback((notify: () => void) => lookup?.subscribe(notify) ?? (() => {}), [lookup]),
    () => lookup?.getVersion() ?? 0,
  );
  const state = target ? snapshot : local;
  const index = state?.index ?? 0;
  const queue = target ? snapshot?.queue : local.queue;
  const currentId = target ? snapshot?.queue[index] : undefined;
  const around = target && snapshot ? snapshot.queue.slice(Math.max(0, index - 1), index + 2) : [];
  const near = around.join();
  useEffect(() => {
    if (lookup && near) lookup.want(near.split(",").map(Number));
  }, [lookup, near]);

  const at = useCallback(
    (i: number) => {
      void version;
      const entry = queue?.[i];
      if (entry === undefined) return null;
      return typeof entry === "number"
        ? { id: entry, track: lookup?.get(entry) }
        : { id: entry.id, track: entry };
    },
    [queue, lookup, version],
  );
  const ids = snapshot?.queue;
  const show = useCallback(
    (from: number, to: number) => {
      if (lookup && ids) lookup.want(ids.slice(Math.max(0, from), to));
    },
    [lookup, ids],
  );
  return {
    local,
    remote,
    state,
    playing: state?.state === "playing",
    length: queue?.length ?? 0,
    index,
    at,
    show,
    current: target
      ? currentId === undefined
        ? null
        : lookup?.get(currentId)
      : (local.queue[index] ?? null),
    shuffle: state?.shuffle ?? false,
    repeat: state?.repeat ?? "off",
    locked: !!target && (!snapshot || remote.busy),
  };
}

/** Milliseconds into the track. A remote answers every 1.5 s, so time runs on in between. */
export function usePosition(p: Playback): number {
  const snapshot = p.remote.target ? p.remote.snapshot : null;
  const [tick, setTick] = useState<{ of: RemoteState; ms: number } | null>(null);
  const playing = snapshot?.state === "playing";
  useEffect(() => {
    if (!snapshot || !playing) return;
    const start = performance.now();
    const timer = setInterval(() => setTick({ of: snapshot, ms: performance.now() - start }), 250);
    return () => clearInterval(timer);
  }, [snapshot, playing]);
  if (!p.remote.target) return p.local.positionMs;
  if (!snapshot) return 0;
  const ms = snapshot.positionMs + (tick?.of === snapshot ? tick.ms : 0);
  return Math.min(ms, p.current?.durationMs || Infinity);
}

export function pathOf(p: Playback, output: string): SignalPath {
  if (!p.remote.target) return p.local.signalPath ?? NO_PATH;
  return p.remote.snapshot?.connect?.signalPath ?? unknownPath(output);
}

/** True once something has lasted a moment, so short waits don't flash. */
export function useLasting(on: boolean, ms = 400) {
  const [late, setLate] = useState(false);
  useEffect(() => {
    if (!on) return;
    const timer = setTimeout(() => setLate(true), ms);
    return () => {
      clearTimeout(timer);
      setLate(false);
    };
  }, [on, ms]);
  return on && late;
}

export interface VolumeModel {
  level: number;
  muted: boolean | undefined;
  onLevel: (level: number) => void;
  onMuted: ((muted: boolean) => void) | undefined;
  disabled: boolean;
}

/**
 * The selected output's volume, or null where it can't be set from here. While dragging, a
 * remote gets one level at a time: the newest once the last was taken.
 */
export function useVolume(
  player: BrowserPlayer,
  p: Playback,
  onError: (e: unknown) => void,
): VolumeModel | null {
  const { target, snapshot, busy } = p.remote;
  const [wanted, setWanted] = useState<{ target: object; level: number } | null>(null);
  const level = wanted && wanted.target === target ? wanted.level : null;
  const send = useEffectEvent((next: number) => {
    const settle = () => setWanted((w) => (w?.level === next ? null : w));
    player.command({ type: "volume", level: next }).then(settle, (e: unknown) => {
      setWanted(null);
      onError(e);
    });
  });
  const ready = !!snapshot && !busy;
  useEffect(() => {
    if (level === null || !ready) return;
    const timer = setTimeout(() => send(level), 60);
    return () => clearTimeout(timer);
  }, [level, ready]);

  const mute = (muted: boolean) => void player.command({ type: "mute", muted }).catch(onError);
  if (!target) {
    if (!player.local.capabilities.volume) return null;
    return {
      level: p.local.volume,
      muted: p.local.muted,
      onLevel: (next) => player.local.setVolume(next),
      onMuted: mute,
      disabled: false,
    };
  }
  if (!setsVolume(target) || !snapshot || snapshot.volume === null) return null;
  return {
    level: level ?? snapshot.volume,
    muted: snapshot.muted,
    onLevel: (next) => setWanted({ target, level: Math.round(next) }),
    onMuted: snapshot.muted === undefined ? undefined : mute,
    disabled: false,
  };
}
