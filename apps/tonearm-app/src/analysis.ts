import { useEffect, useState } from "react";
import type { TrackDetailsData } from "@tonearm/design";
import { trackAnalysis } from "./bridge";

type Analysis = Awaited<ReturnType<typeof trackAnalysis>>;

/** The parts of Track Info that come from analysis. */
export function analysisDetails(
  data: Analysis | undefined,
): Pick<TrackDetailsData, "analysis" | "profile" | "texture"> {
  return { analysis: data, profile: data?.profile, texture: data?.textureHints };
}

/** Keep audio independent from metadata. Poll only while a server job is
 * pending and this window is visible. Never carry a response across tracks. */
export function useAnalysis(id?: number) {
  const [current, setCurrent] = useState<{ id: number; data: Analysis }>();
  useEffect(() => {
    if (!id) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    let busy = false;
    let done = false;
    const load = () => {
      clearTimeout(timer);
      if (busy || done || document.hidden) return;
      busy = true;
      void trackAnalysis(id).then(
        (data) => {
          if (!live) return;
          busy = false;
          done = id < 0 || data.status !== "pending";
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
