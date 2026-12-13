import { useEffect, useState } from "react";
import type { TrackAnalysis } from "@tonearm/design";
import { server } from "./bridge";

/** Keep audio independent from metadata. Poll only while a server job is
 * pending and this window is visible. Never carry a response across tracks. */
export function useAnalysis(id?: number) {
  const [current, setCurrent] = useState<{ id: number; data: TrackAnalysis }>();
  useEffect(() => {
    if (!id || id < 0) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    let busy = false;
    let done = false;
    const load = () => {
      clearTimeout(timer);
      if (busy || done || document.hidden) return;
      busy = true;
      void server.get<TrackAnalysis>(`tracks/${id}/analysis`).then(
        (data) => {
          if (!live) return;
          busy = false;
          done = data.status !== "pending";
          setCurrent({ id, data });
          if (!done) timer = setTimeout(load, 2500);
        },
        () => {
          done = true;
          if (live) setCurrent({ id, data: { status: "unavailable" } });
        },
      );
    };
    load();
    document.addEventListener("visibilitychange", load);
    return () => {
      live = false;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", load);
    };
  }, [id]);
  return current && current.id === id ? current.data : undefined;
}
