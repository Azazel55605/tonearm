import { createContext, useContext } from "react";
import type { MenuPoint } from "@tonearm/design";
import type { BrowserPlayer } from "../index";
import type { Album, Artist, PlaylistSummary, Track } from "../client";
import type { DataCache } from "./data";
import type { Nav } from "./nav";

export interface FolderPlace {
  rootId: number;
  settings?: { shuffle: boolean };
  path: string;
  name: string;
}
export type MenuTarget =
  | { kind: "track"; track: Track; play?: () => void; remove?: () => void }
  | { kind: "album"; album: Album }
  | { kind: "artist"; artist: Artist }
  | { kind: "folder"; folder: FolderPlace }
  | { kind: "playlist"; playlist: PlaylistSummary };

export type PlaylistStep =
  | { kind: "create"; ids: number[] }
  | { kind: "add"; ids: number[] }
  | { kind: "edit" | "share" | "delete" | "leave"; playlist: PlaylistSummary };

/** Shared by the screens. Everything here keeps its identity for the whole login. */
export interface AppApi {
  player: BrowserPlayer;
  cache: DataCache;
  nav: Nav;
  notify: (message: string, tone?: "info" | "problem") => void;
  /** Replaces the queue on the selected output. Call it straight from a click. */
  play: (tracks: readonly Track[], index?: number, folderShuffle?: boolean) => void;
  enqueue: (tracks: readonly Track[], next: boolean, name: string) => void;
  openMenu: (target: MenuTarget, at: MenuPoint) => void;
  playlist: (step: PlaylistStep) => void;
}

export const AppContext = createContext<AppApi | null>(null);
export function useApp() {
  const app = useContext(AppContext);
  if (!app) throw new Error("Outside the player.");
  return app;
}

/** Phone layout; changes with the window, so it's apart from the stable parts. */
export const CompactContext = createContext(false);
export const useCompact = () => useContext(CompactContext);

/** The track the selected output is on, to mark it in lists. */
export const CurrentContext = createContext<number | null>(null);
export const useCurrent = () => useContext(CurrentContext);
