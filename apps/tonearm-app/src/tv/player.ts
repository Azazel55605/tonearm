/** One compact native subscription per visible TV document. Keep clock consumers
 * separate from library, cover and transport components. */
import { useSyncExternalStore } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import type { RadioStatus } from "../radio";
import type { StageStatus } from "@tonearm/design";
import { errorText, player, type Page, type Track } from "../bridge";
import { tunerStore } from "../tunerStore";

export interface TvProgress {
  positionMs: number;
  bufferedMs: number | null;
}

export interface TvPlayer {
  radio?: RadioStatus | null;
  current: Track | null;
  next: Track | null;
  index: number;
  total: number;
  revision: number;
  state: "playing" | "paused" | "stopped";
  shuffle: boolean;
  repeat: "off" | "all" | "one";
  output: string;
  error: string | null;
  skippedOffline: number;
  signal: { text: string; status: StageStatus; stages: (StageStatus | null)[] };
}

export type TvMessage =
  ({ type: "snapshot" } & TvPlayer & TvProgress) | ({ type: "progress" } & TvProgress);

export type TvQueuePage = Page<Track | null> & Pick<TvPlayer, "index" | "revision">;

type Notify = () => void;

function listen(receive: (message: TvMessage) => void, failed: (error: unknown) => void) {
  const channel = new Channel<TvMessage>();
  let closed = false;
  channel.onmessage = (message) => {
    if (!closed) receive(message);
  };
  const id = invoke<number>("tv_watch", { channel });
  void id.catch((error: unknown) => {
    if (!closed) failed(error);
  });
  return () => {
    closed = true;
    void id.then((id) => invoke("tv_unwatch", { id })).catch(() => {});
  };
}

export function createTvStore(watch = listen) {
  const views = new Set<Notify>();
  const clocks = new Set<Notify>();
  let snapshot: TvPlayer | null = null;
  let progress: TvProgress = { positionMs: 0, bufferedMs: null };
  let problem: string | null = null;
  let stop: (() => void) | undefined;

  function receive(message: TvMessage) {
    const { positionMs, bufferedMs } = message;
    progress = { positionMs, bufferedMs };
    if (message.type === "snapshot") {
      snapshot = message;
      problem = null;
      views.forEach((notify) => notify());
    }
    clocks.forEach((notify) => notify());
  }

  function visibility() {
    if (document.hidden) {
      stop?.();
      stop = undefined;
    } else {
      stop ??= watch(receive, (e) => {
        problem = errorText(e);
        views.forEach((notify) => notify());
      });
    }
  }

  const subscribe = (listeners: Set<Notify>) => (notify: Notify) => {
    const first = !views.size && !clocks.size;
    listeners.add(notify);
    if (first) {
      document.addEventListener("visibilitychange", visibility);
      visibility();
    }
    return () => {
      listeners.delete(notify);
      if (views.size || clocks.size) return;
      document.removeEventListener("visibilitychange", visibility);
      stop?.();
      stop = undefined;
      snapshot = null;
      problem = null;
      progress = { positionMs: 0, bufferedMs: null };
    };
  };
  return {
    subscribe: subscribe(views),
    subscribeProgress: subscribe(clocks),
    snapshot: () => snapshot,
    problem: () => problem,
    progress: () => progress,
  };
}

const store = createTvStore();

/** Mount once near the TV root. A null player means the first snapshot is pending. */
export function useTvPlayer() {
  const playback = useSyncExternalStore(store.subscribe, store.snapshot);
  const problem = useSyncExternalStore(store.subscribe, store.problem);
  return { playback, problem };
}

/** Mount only in a visible progress bar or synchronized lyrics panel. */
export function useTvProgress() {
  return useSyncExternalStore(store.subscribeProgress, store.progress);
}

/** A followed station owns the queue; adding to it would drop out of the programme. */
export function ownQueue<T>(change: () => Promise<T>): Promise<T> {
  const { station } = tunerStore.getSnapshot();
  return station
    ? Promise.reject(new Error(`Leave ${station.name} to change the queue.`))
    : change();
}

export const tvPlayer = {
  queue: (offset = 0, limit = 12) => invoke<TvQueuePage>("tv_queue", { offset, limit }),
  /** For short selections such as search results. Collections have a native play command. */
  play: (tracks: Track[], index = 0) => {
    tunerStore.forget();
    return player.load(tracks, index, { withMetadata: true });
  },
  insert: (tracks: Track[], at: number) => ownQueue(() => player.insert(tracks, at, true)),
  transport: player.command,
  seek: player.seek,
  modes: player.modes,
  edit: player.queue,
};
