/** Live preview, cost estimates and the shared catalogue for ambient sound. */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ambient,
  errorText,
  type AmbientCatalogue,
  type AmbientInspection,
  type AmbientMix,
} from "./bridge";
import { canonical } from "./ambientMix";

/** About 12 preview updates a second while dragging. */
const PREVIEW_MS = 80;

/** The local ambient track playing on this device, which live preview changes. */
export interface PreviewTarget {
  id: number;
  title: string;
}

/**
 * Changes kept on the track playing now, by track ID. They last for this
 * playback only: nothing is saved, and the queued recipe stays as it was.
 */
const applied = new Map<number, AmbientMix>();
export const appliedMix = (id: number) => applied.get(id);
export function setApplied(id: number, mix: AmbientMix | null) {
  if (mix) applied.set(id, mix);
  else applied.delete(id);
}

/**
 * Live preview of one local track: edits are throttled, the last one always
 * arrives, and a changed track cancels what's pending. The mixer puts the
 * queued mix back when it closes; with `keep`, changes stay on the playing
 * track until Revert or the next track.
 */
export function usePreview(target: PreviewTarget | null, keep = false) {
  const [on, setOn] = useState<number | null>(null);
  const id = target?.id ?? null;
  // Kept changes have no on switch: editing the playing sound is hearing it.
  const active = keep ? id !== null : on !== null && on === id;
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const last = useRef(0);
  const pending = useRef<AmbientMix | null | undefined>(undefined);
  const live = useRef<number | null>(null);
  useLayoutEffect(() => {
    const next = active ? id : null;
    // Cancel pending changes on a switch. Leave them for the cleanup
    // below on unmount so it can deliver a final slider movement.
    if (live.current !== next) {
      clearTimeout(timer.current);
      pending.current = undefined;
      last.current = 0;
      live.current = next;
    }
  }, [active, id]);
  // Leaving the editor puts the queued mix back, unless changes are kept; then the last one
  // still arrives.
  const keeping = useRef(keep);
  useLayoutEffect(
    () => () => {
      clearTimeout(timer.current);
      if (live.current === null) return;
      const last = keeping.current ? pending.current : (appliedMix(live.current) ?? null);
      if (last !== undefined) void ambient.preview(live.current, last).catch(() => undefined);
    },
    [],
  );
  const flush = () => {
    const mix = pending.current;
    pending.current = undefined;
    if (mix !== undefined && live.current !== null) {
      last.current = Date.now();
      void ambient.preview(live.current, mix).catch(() => undefined);
    }
  };
  /** Null plays the queued mix again without leaving preview. */
  const send = (mix: AmbientMix | null) => {
    pending.current = mix;
    clearTimeout(timer.current);
    const wait = PREVIEW_MS - (Date.now() - last.current);
    if (wait <= 0) flush();
    else timer.current = setTimeout(flush, wait);
  };
  return {
    active,
    start: () => setOn(id),
    send,
    /** Back to the queued mix, and preview ends. */
    revert: () => {
      clearTimeout(timer.current);
      pending.current = undefined;
      // Changes kept on the track, e.g. without the weather, are what it played before.
      if (live.current !== null)
        void ambient
          .preview(live.current, (!keep && appliedMix(live.current)) || null)
          .catch(() => undefined);
      setOn(null);
    },
    /** Play replaces the track, so the preview simply ends. */
    end: () => {
      clearTimeout(timer.current);
      pending.current = undefined;
      setOn(null);
    },
  };
}

/** What a draft costs, read from the backend once it settles. Stale answers are dropped. */
export function useInspection(mix: AmbientMix | null) {
  const key = mix ? canonical(mix) : "";
  const [result, setResult] = useState<{ key: string; value: AmbientInspection } | null>(null);
  const latest = useRef(mix);
  useEffect(() => {
    latest.current = mix;
  });
  useEffect(() => {
    if (!key || !latest.current) return;
    let live = true;
    const draft = latest.current;
    const t = setTimeout(() => {
      ambient.inspect(draft).then(
        (value) => {
          if (live) setResult({ key, value });
        },
        () => undefined,
      );
    }, 300);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [key]);
  return result && result.key === key ? result.value : null;
}

let catalogueLoad: Promise<AmbientCatalogue> | null = null;
/** The catalogue, loaded once and shared; `reload` after saving or deleting. */
export function useAmbientCatalogue() {
  const [state, setState] = useState<{ value: AmbientCatalogue | null; error: string | null }>({
    value: null,
    error: null,
  });
  const [round, setRound] = useState(0);
  useEffect(() => {
    let live = true;
    catalogueLoad ??= ambient.get();
    catalogueLoad.then(
      (value) => {
        if (live) setState({ value, error: null });
      },
      (e: unknown) => {
        catalogueLoad = null;
        if (live) setState({ value: null, error: errorText(e) });
      },
    );
    return () => {
      live = false;
    };
  }, [round]);
  return {
    catalogue: state.value,
    error: state.error,
    reload: () => {
      catalogueLoad = null;
      setRound((r) => r + 1);
    },
  };
}

/** Forget the shared catalogue, e.g. between tests. */
export function resetAmbientCatalogue() {
  catalogueLoad = null;
}
