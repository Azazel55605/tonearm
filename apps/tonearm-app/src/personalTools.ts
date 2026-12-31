/** Shared by the personal library screens: which library to ask, and loading without stale replies. */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { errorText, onDevice } from "./bridge";
import { useNoticeStore } from "./notices";
import type { personal, PersonalNote, Subject, TagTarget } from "./personal";
import type { PlaylistScope } from "./playlists";

export type PersonalApi = ReturnType<typeof personal>;

export interface PersonalTools {
  /** Null for the server while it can't be reached or nobody is signed in. */
  api: (scope: PlaylistScope) => PersonalApi | null;
  /** Rises after a change to tags, folders, notes or the inbox, so open pages read again. */
  version: number;
  changed: () => void;
  /** Opens the tag sheet for an item. */
  tag: (item: TagTarget, scope: PlaylistScope, title: string) => void;
  /** Opens your note on an item. */
  note: (item: Subject, title: string, mine: PersonalNote | null) => void;
  /** One of these dialogs is open, so Android's Back closes it. */
  open: boolean;
}

export const PersonalContext = createContext<PersonalTools | null>(null);

/** Null outside a `PersonalHost`; tags, notes and the like are then left out. */
export const usePersonal = () => useContext(PersonalContext);

export const scopeOf = (id: number): PlaylistScope => (onDevice(id) ? "device" : "server");

/**
 * Loads once per key and again when `version` rises. A reply for an earlier key is dropped,
 * and data never shows under another key. A null key loads nothing.
 */
export function useKeyed<T>(key: string | null, load: () => Promise<T>, version = 0) {
  const [state, setState] = useState<{ key: string; data: T | null; error: string | null } | null>(
    null,
  );
  const [tick, setTick] = useState(0);
  const start = useEffectEvent(load);
  useEffect(() => {
    if (key === null) return;
    let live = true;
    start().then(
      (data) => live && setState({ key, data, error: null }),
      (e: unknown) =>
        live &&
        setState((s) => ({ key, data: s?.key === key ? s.data : null, error: errorText(e) })),
    );
    return () => {
      live = false;
    };
  }, [key, version, tick]);
  const shown = key !== null && state?.key === key ? state : null;
  return {
    data: shown?.data ?? null,
    error: shown?.error ?? null,
    loading: key !== null && !shown,
    reload: useCallback(() => setTick((t) => t + 1), []),
    /** Shows a change at once; the next load confirms it. */
    set: (data: T) => key !== null && setState({ key, data, error: null }),
  };
}

const PARALLEL = 6;

/** Details for these IDs, a few requests at a time. Null for one that's gone. */
export function useDetails<T>(ids: readonly number[], load: (id: number) => Promise<T>) {
  const [found, setFound] = useState<ReadonlyMap<number, T | null>>(() => new Map());
  const asked = useRef(new Set<number>());
  const key = ids.join(",");
  const get = useEffectEvent(load);
  useEffect(() => {
    const want = (key ? key.split(",").map(Number) : []).filter((id) => !asked.current.has(id));
    for (const id of want) asked.current.add(id);
    let next = 0;
    const work = async () => {
      for (let id = want[next++]; id !== undefined; id = want[next++]) {
        const got = await get(id).catch(() => null);
        const at = id;
        setFound((m) => new Map(m).set(at, got));
      }
    };
    for (let i = 0; i < Math.min(PARALLEL, want.length); i++) void work();
  }, [key]);
  return found;
}

/** Shows a failed change as a notice. */
export function useProblem() {
  const notices = useNoticeStore();
  return useCallback(
    (what: string, e: unknown) =>
      notices?.show({ id: "personal", tone: "problem", message: `${what}: ${errorText(e)}` }),
    [notices],
  );
}

export const NAME_MAX = 120;
