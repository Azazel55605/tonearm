/** Client-side addresses under /player. A page load would discard the tab's queue. */
import { useSyncExternalStore } from "react";

export type Route =
  | { page: "albums" | "artists" | "tracks" | "playlists" }
  | { page: "album" | "artist"; id: number }
  | { page: "playlist"; id: string }
  | { page: "explore"; view: "map" | "universe" }
  | { page: "folders"; root?: number; path?: string }
  | { page: "search"; q: string };

export interface Place {
  route: Route;
  /** Now playing is open over the page, as its own step so Back closes it. */
  now: boolean;
  /** One visit to a page; its scroll position is kept under this. */
  visit: number;
}

const ROOT = "/player";

export function parseRoute(pathname: string, search: string): Route {
  const [section, raw] = pathname
    .slice(ROOT.length)
    .split("/")
    .filter(Boolean)
    .map((part) => {
      try {
        return decodeURIComponent(part);
      } catch {
        return "";
      }
    });
  const query = new URLSearchParams(search);
  const id = raw && /^\d+$/.test(raw) ? Number(raw) : null;
  switch (section) {
    case "albums":
      return id === null ? { page: "albums" } : { page: "album", id };
    case "artists":
      return id === null ? { page: "artists" } : { page: "artist", id };
    case "tracks":
      return { page: "tracks" };
    case "folders": {
      const root = query.get("root");
      if (!root || !/^\d+$/.test(root)) return { page: "folders" };
      return { page: "folders", root: Number(root), path: query.get("path") ?? "" };
    }
    case "explore":
      return { page: "explore", view: raw === "universe" ? "universe" : "map" };
    case "search":
      return { page: "search", q: query.get("q") ?? "" };
    case "playlists":
      return raw ? { page: "playlist", id: raw } : { page: "playlists" };
    default:
      return { page: "albums" };
  }
}

export function routeUrl(route: Route): string {
  switch (route.page) {
    case "albums":
      return ROOT;
    case "album":
      return `${ROOT}/albums/${route.id}`;
    case "artist":
      return `${ROOT}/artists/${route.id}`;
    case "playlist":
      return `${ROOT}/playlists/${encodeURIComponent(route.id)}`;
    case "folders": {
      if (route.root === undefined) return `${ROOT}/folders`;
      const query = new URLSearchParams({ root: String(route.root) });
      if (route.path) query.set("path", route.path);
      return `${ROOT}/folders?${query}`;
    }
    case "explore":
      return `${ROOT}/explore${route.view === "map" ? "" : "/universe"}`;
    case "search":
      return `${ROOT}/search${route.q ? "?" + new URLSearchParams({ q: route.q }) : ""}`;
    default:
      return `${ROOT}/${route.page}`;
  }
}

export class Nav {
  private place: Place;
  private listeners = new Set<() => void>();
  readonly scroll = new Map<number, number>();

  constructor() {
    history.scrollRestoration = "manual";
    this.place = this.read();
    window.addEventListener("popstate", this.moved);
  }
  dispose() {
    window.removeEventListener("popstate", this.moved);
  }
  getSnapshot = () => this.place;
  subscribe = (notify: () => void) => {
    this.listeners.add(notify);
    return () => {
      this.listeners.delete(notify);
    };
  };
  private read(): Place {
    const state = history.state as { now?: boolean; visit?: number } | null;
    return {
      route: parseRoute(location.pathname, location.search),
      now: state?.now === true,
      visit: state?.visit ?? 0,
    };
  }
  private moved = () => this.set(this.read());
  private set(place: Place) {
    this.place = place;
    this.listeners.forEach((fn) => fn());
  }
  go = (route: Route) => {
    if (!this.place.now && routeUrl(route) === routeUrl(this.place.route)) return;
    // Random, so visits from before a reload aren't mistaken for new ones.
    const visit = Math.floor(Math.random() * 2 ** 40) + 1;
    history.pushState({ visit }, "", routeUrl(route));
    this.set({ route, now: false, visit });
  };
  /** The same page with other details, such as what's being searched for. */
  replace = (route: Route) => {
    const { visit } = this.place;
    history.replaceState({ visit }, "", routeUrl(route));
    this.set({ route, now: false, visit });
  };
  openNow = () => {
    if (this.place.now) return;
    const { route, visit } = this.place;
    history.pushState({ visit, now: true }, "", routeUrl(route));
    this.set({ route, visit, now: true });
  };
  closeNow = () => {
    if (this.place.now) history.back();
  };
  back = () => history.back();
}

export const usePlace = (nav: Nav) => useSyncExternalStore(nav.subscribe, nav.getSnapshot);
