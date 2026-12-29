import { useEffect, useEffectEvent } from "react";
import { watchScans } from "./api";

/** Calls back whenever a scan finishes, fails or is stopped. */
export function useScanEnd(done: () => void) {
  const ended = useEffectEvent(done);
  useEffect(
    () =>
      watchScans((p) => {
        if (p.status !== "running") ended();
      }),
    [],
  );
}
