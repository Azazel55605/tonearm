/** Settings that live elsewhere: read while they show, changed by calls that return the new state. */
import { useCallback, useEffect, useEffectEvent, useRef, useState, type RefObject } from "react";
import { errorText } from "./bridge";

/** Older servers have no route for it, so there's nothing to show. */
const MISSING = "The server answered with status 404.";

export interface Snapshot<T> {
  data: T | null;
  /** Why the last read failed. */
  problem: string | null;
  /** Why the last change failed; stays until the next one. */
  error: string | null;
  /** The server or app is too old to know about it. */
  missing: boolean;
  busy: boolean;
  /** A dialog can keep its own errors out of the surrounding screen. */
  run: (change: () => Promise<T>, onError?: (message: string) => void) => Promise<boolean>;
  reload: () => void;
}

/**
 * Reads while `active`, again every `everyMs`, and after a failed change. A read that a change
 * overtook is dropped, and so is everything after unmounting: give the component a new key when
 * the account changes.
 */
export function useSnapshot<T>(
  load: () => Promise<T>,
  { active = true, everyMs }: { active?: boolean; everyMs?: number | undefined } = {},
): Snapshot<T> {
  const [data, setData] = useState<T | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const live = useRef(true);
  const turn = useRef(0);
  const changing = useRef(false);
  const start = useEffectEvent(load);
  const [tick, setTick] = useState(0);
  const reload = useCallback(() => setTick((t) => t + 1), []);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  useEffect(() => {
    if (!active) return;
    const read = () => {
      if (changing.current || document.hidden) return;
      const mine = ++turn.current;
      const current = () => live.current && turn.current === mine;
      start().then(
        (next) => {
          if (!current()) return;
          setData(next);
          setProblem(null);
        },
        (e: unknown) => {
          if (current()) setProblem(errorText(e));
        },
      );
    };
    read();
    const timer = everyMs ? setInterval(read, everyMs) : undefined;
    document.addEventListener("visibilitychange", read);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", read);
    };
  }, [active, everyMs, tick]);
  const run = useCallback(
    async (change: () => Promise<T>, onError: (message: string) => void = setError) => {
      if (!live.current || changing.current) return false;
      changing.current = true;
      turn.current++;
      setBusy(true);
      setError(null);
      try {
        const next = await change();
        if (!live.current) return false;
        setData(next);
        setProblem(null);
        return true;
      } catch (e) {
        if (live.current) {
          onError(errorText(e));
          // It may have changed something before failing, such as a podcast's last refresh.
          reload();
        }
        return false;
      } finally {
        changing.current = false;
        if (live.current) setBusy(false);
      }
    },
    [reload],
  );
  return { data, problem, error, missing: !data && problem === MISSING, busy, run, reload };
}

/** Whether an element is on screen, so hidden settings don't keep asking the server. */
export function useOnScreen(ref: RefObject<HTMLElement | null>) {
  const known = typeof IntersectionObserver !== "undefined";
  const [on, setOn] = useState(!known);
  useEffect(() => {
    const el = ref.current;
    if (!el || !known) return;
    const io = new IntersectionObserver((entries) => setOn(!!entries.at(-1)?.isIntersecting));
    io.observe(el);
    return () => io.disconnect();
  }, [ref, known]);
  return on;
}
