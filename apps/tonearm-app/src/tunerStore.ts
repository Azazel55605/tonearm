/** The scheduled station this player follows. One copy for every screen; the native worker
 * owns the audio, so this only tells what it does. */
import { useEffect, useMemo, useSyncExternalStore } from "react";
import type { StationFollow } from "@tonearm/design";
import { errorText } from "./bridge";
import { broadcasts, tuner, type Broadcast } from "./broadcasts";
import type { NoticeStore } from "./notices";

export type TunedStation = Pick<Broadcast, "id" | "name" | "requests">;

export interface TunerState {
  /** Followed live. */
  station: TunedStation | null;
  /** Followed until a private pause or seek; joining again catches up. */
  left: TunedStation | null;
  /** The station being joined. */
  joining: string | null;
}

const off: TunerState = { station: null, left: null, joining: null };

export function createTunerStore(api = tuner, get = broadcasts.get) {
  let state = off;
  const listeners = new Set<() => void>();
  const problems = new Set<(message: string, station: TunedStation | null) => void>();
  const names = new Map<string, TunedStation>();
  /** Tracks heard from the station: while one plays, the listener can catch up. */
  let heard = new Set<number>();
  /** Other music was started here, so leaving isn't a pause to come back from. */
  let replaced = false;
  let release: (() => void) | undefined;
  let reading = 0;
  // A native command may finish after a later action or after sign-out.
  let action = 0;

  const publish = (next: Partial<TunerState>) => {
    state = { ...state, ...next };
    for (const l of listeners) l();
  };

  const reset = () => {
    action++;
    reading++;
    names.clear();
    heard.clear();
    replaced = false;
    publish(off);
  };

  /** The station's name, from the server when this device hasn't seen it yet. */
  const lookUp = async (id: string) => {
    const known = names.get(id);
    if (known) return known;
    try {
      const { name, requests } = await get(id);
      return { id, name, requests };
    } catch {
      return { id, name: "Live station", requests: false };
    }
  };

  const refresh = async () => {
    const turn = ++reading;
    let id: string | null = null;
    try {
      id = (await api.get()) || null;
    } catch {
      // Outside the app, or an older build: nothing is followed.
    }
    if (turn !== reading) return;
    if (!id) {
      if (state.station) publish({ station: null, left: replaced ? null : state.station });
      return;
    }
    if (state.station?.id === id) return;
    const station = await lookUp(id);
    if (turn !== reading) return;
    names.set(id, station);
    heard = new Set();
    replaced = false;
    publish({ station, left: null });
  };

  const start = () => {
    let live = true;
    const stops: (() => void)[] = [];
    const keep = (listening: Promise<() => void>) =>
      void listening.then(
        (stop) => (live ? stops.push(stop) : stop()),
        () => undefined,
      );
    keep((async () => api.onChange(() => void refresh()))());
    keep(
      (async () =>
        api.onError((message) => {
          const station = state.station ?? state.left;
          for (const p of problems) p(message, station);
        }))(),
    );
    const visible = () => {
      if (!document.hidden) void refresh();
    };
    document.addEventListener("visibilitychange", visible);
    void refresh();
    return () => {
      live = false;
      for (const stop of stops) stop();
      document.removeEventListener("visibilitychange", visible);
    };
  };

  return {
    reset,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      release ??= start();
      return () => {
        listeners.delete(listener);
        if (listeners.size) return;
        release?.();
        release = undefined;
        reset();
      };
    },
    getSnapshot: () => state,
    onProblem: (listener: (message: string, station: TunedStation | null) => void) => {
      problems.add(listener);
      return () => void problems.delete(listener);
    },
    /** Keeps names and Requests current after a list, an edit or a live page loads. */
    know: (list: TunedStation[]) => {
      for (const { id, name, requests } of list) names.set(id, { id, name, requests });
      const update = (s: TunedStation | null) => {
        const next = s && names.get(s.id);
        return next && (next.name !== s.name || next.requests !== s.requests) ? next : s;
      };
      const next = { station: update(state.station), left: update(state.left) };
      if (next.station !== state.station || next.left !== state.left) publish(next);
    },
    hear: (ids: number[]) => {
      if (state.station && !replaced) heard = new Set(ids);
    },
    heard: (id: number) => heard.has(id),
    /** Something else was started: there is nothing to catch up with. */
    forget: () => {
      action++;
      heard.clear();
      replaced = true;
      if (state.left || state.joining) publish({ left: null, joining: null });
    },
    join: async (station: TunedStation) => {
      const mine = ++action;
      names.set(station.id, station);
      publish({ joining: station.id });
      try {
        await api.join(station.id);
        if (mine !== action) return;
        reading++;
        // The native change event can arrive before the command resolves.
        if (state.station?.id !== station.id) heard.clear();
        replaced = false;
        publish({ station: names.get(station.id) ?? station, left: null, joining: null });
      } catch (e) {
        if (mine !== action) return;
        publish({ joining: null });
        void refresh();
        throw e;
      }
      void refresh();
    },
    leave: async () => {
      const mine = ++action;
      try {
        await api.leave();
      } catch (e) {
        if (mine !== action) return;
        publish({ joining: null });
        void refresh();
        throw e;
      }
      if (mine !== action) return;
      reading++;
      heard.clear();
      publish(off);
    },
  };
}

export const tunerStore = createTunerStore();

export const useTuner = () => useSyncExternalStore(tunerStore.subscribe, tunerStore.getSnapshot);

/** Joins, leaves and explains what went wrong. */
export function joinLive(station: TunedStation, problem: (message: string) => void) {
  return tunerStore
    .join(station)
    .catch((e: unknown) => problem(`Couldn’t join ${station.name}: ${errorText(e)}`));
}
export function leaveLive(problem: (message: string) => void) {
  return tunerStore.leave().catch((e: unknown) => problem(errorText(e)));
}

/**
 * What the player surfaces show: Live and Leave while following, Rejoin live while a track from
 * the station still plays or waits after a private pause.
 */
export function useFollow(
  currentId: number | undefined,
  stopped: boolean,
  problem: (message: string) => void,
): StationFollow | null {
  const { station, left } = useTuner();
  const away =
    !station && left && !stopped && currentId !== undefined && tunerStore.heard(currentId)
      ? left
      : null;
  return useMemo(() => {
    if (station) return { name: station.name, live: true, onLeave: () => void leaveLive(problem) };
    if (away) return { name: away.name, live: false, onRejoin: () => void joinLive(away, problem) };
    return null;
  }, [station, away, problem]);
}

/** Shows why live playback ended, with a way back in. Mount once. */
export function useTunerNotices(notices: NoticeStore | null) {
  useEffect(
    () =>
      tunerStore.onProblem((message, station) => {
        const problem = (text: string) =>
          notices?.show({ id: "live-station", tone: "problem", message: text });
        notices?.show({
          id: "live-station",
          tone: "problem",
          message: station ? `${station.name} stopped: ${message}` : message,
          ...(station && {
            action: { label: "Rejoin live", onSelect: () => void joinLive(station, problem) },
          }),
        });
      }),
    [notices],
  );
}
