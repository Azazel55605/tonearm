import { useCallback, useSyncExternalStore } from "react";

export const PAGE_IDS = [
  "overview",
  "library",
  "scans",
  "providers",
  "users",
  "streaming",
  "receivers",
  "cards",
  "integrations",
  "settings",
] as const;
export type Page = (typeof PAGE_IDS)[number];

/** The page an address names, e.g. `#/scans`. Anything else opens the overview. */
export function pageFromHash(hash: string): Page {
  const name = hash.replace(/^#\/?/, "");
  return PAGE_IDS.find((id) => id === name) ?? "overview";
}

const subscribe = (changed: () => void) => {
  window.addEventListener("hashchange", changed);
  return () => window.removeEventListener("hashchange", changed);
};
const current = () => pageFromHash(location.hash);

/** The open page, kept in the address so Back, reloading and bookmarks work. */
export function usePage(): [Page, (page: Page) => void] {
  const page = useSyncExternalStore(subscribe, current);
  const go = useCallback((next: Page) => {
    if (next !== current()) location.hash = `/${next}`;
  }, []);
  return [page, go];
}
