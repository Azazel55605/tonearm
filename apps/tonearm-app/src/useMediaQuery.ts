import { useMemo, useSyncExternalStore } from "react";

export function useMediaQuery(query: string) {
  const { subscribe, matches } = useMemo(() => {
    const media = matchMedia(query);
    return {
      subscribe(notify: () => void) {
        media.addEventListener("change", notify);
        return () => media.removeEventListener("change", notify);
      },
      matches: () => media.matches,
    };
  }, [query]);
  return useSyncExternalStore(subscribe, matches);
}
