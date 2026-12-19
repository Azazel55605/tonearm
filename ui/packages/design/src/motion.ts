import { useSyncExternalStore } from "react";
import { flushSync } from "react-dom";

const reducedMotion = () =>
  typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

/**
 * Runs a state update inside a View Transition when the browser supports it,
 * so elements with matching `view-transition-name`s (e.g. the cover in the
 * mini player and in Now Playing) morph into each other. Falls back to a
 * plain update without the API or with reduced motion.
 */
export function withViewTransition(update: () => void) {
  if (!("startViewTransition" in document) || reducedMotion()) {
    update();
    return;
  }
  document.startViewTransition(() => flushSync(update));
}

const motionQuery = "(prefers-reduced-motion: reduce)";

/** True while the system asks for reduced motion; follows changes. */
export function useReducedMotion() {
  return useSyncExternalStore(
    (notify) => {
      const media = window.matchMedia?.(motionQuery);
      media?.addEventListener("change", notify);
      return () => media?.removeEventListener("change", notify);
    },
    () => !!window.matchMedia?.(motionQuery).matches,
    () => false,
  );
}
