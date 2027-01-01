import type { PlaylistScope } from "../playlists";
import type { ProviderPlace } from "../providers";
import type { TvCollection } from "./library";

/** The places on the rail. Everything else is pushed on top of one of them. */
export type TvSection =
  "home" | "search" | "library" | "discover" | "streaming" | "ambient" | "queue" | "settings";

/** What a detail page shows above its rows. The TV collection API returns only rows. */
export interface TvHeader {
  title: string;
  subtitle?: string | undefined;
  artworkId?: number | null | undefined;
}

export type TvRoute =
  | { name: TvSection }
  | { name: "collection"; collection: TvCollection; header: TvHeader }
  /** An album, playlist, artist or category from a streaming service. */
  | { name: "provider"; place: ProviderPlace }
  | { name: "map" }
  | { name: "universe" }
  | { name: "now" }
  | { name: "room" };

/** One stack entry. `offset` and `focus` let Back reopen a page where it was left. */
export interface TvEntry {
  route: TvRoute;
  offset?: number | undefined;
  focus?: string | undefined;
}

export interface TvNav {
  scope: PlaylistScope;
  /** Open a page on top of the current one. */
  push: (route: TvRoute) => void;
  /** Remember the first visible row of the current page for Back. */
  remember: (offset: number) => void;
  /** The offset saved for the current page, if it is being restored. */
  offset: number;
}

export const sectionLabel: Record<TvSection, string> = {
  home: "Home",
  search: "Search",
  library: "Library",
  discover: "Discover",
  streaming: "Streaming",
  ambient: "Ambient sound",
  queue: "Queue",
  settings: "Settings",
};

/** A stable DOM id for a focusable item, so focus can return to it after Back. */
export function tvId(...parts: (string | number | undefined)[]) {
  return ["tv", ...parts.filter((p) => p !== undefined)].join("-").replace(/[^\w-]/g, "_");
}
