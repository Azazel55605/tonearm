import { useCallback, useEffect, useRef } from "react";

/**
 * Forward, as in a browser: the places Back left, until you go somewhere else. Call
 * `leaving` right before Back changes the place; `forward` returns to the last one.
 */
export function useForward<T extends object>(place: T, restore: (place: T) => void) {
  const shown = useRef(place);
  const ahead = useRef<T[]>([]);
  const moving = useRef<"back" | "forward" | null>(null);
  useEffect(() => {
    const was = shown.current;
    const keys = Object.keys(place) as (keyof T)[];
    if (keys.every((k) => was[k] === place[k])) return;
    shown.current = place;
    if (moving.current === "back") ahead.current.push(was);
    else if (moving.current !== "forward") ahead.current = [];
    moving.current = null;
  });
  const leaving = useCallback(() => {
    moving.current = "back";
  }, []);
  return {
    leaving,
    forward: () => {
      const next = ahead.current.pop();
      if (!next) return;
      moving.current = "forward";
      restore(next);
    },
  };
}

/** The side buttons of a mouse, as Back and Forward. */
export function watchSideButtons(back: () => void, forward: () => void): () => void {
  // Both events, so the web view doesn't use them for its own history.
  const down = (e: MouseEvent) => {
    if (e.button === 3 || e.button === 4) e.preventDefault();
  };
  const up = (e: MouseEvent) => {
    down(e);
    if (e.button === 3) back();
    if (e.button === 4) forward();
  };
  window.addEventListener("mousedown", down);
  window.addEventListener("mouseup", up);
  return () => {
    window.removeEventListener("mousedown", down);
    window.removeEventListener("mouseup", up);
  };
}
