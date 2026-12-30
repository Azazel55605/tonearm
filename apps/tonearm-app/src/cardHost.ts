/** Opens the music card editor and sheet from anywhere in the app. */
import { createContext, useContext } from "react";
import type { CardPreview, CardSelection, MusicCard } from "./musicCards";

export interface CardHost {
  /** Opens the editor for a new card, with this selection filled in if there is one. */
  make: (selection?: CardSelection, title?: string) => void;
  /** Opens a card by its ID or link. */
  open: (id: string) => void;
  /** Changes an existing card. */
  edit: (card: MusicCard, preview: CardPreview | null) => void;
  revoke: (card: MusicCard) => void;
  /** Rises when a card is made, changed or revoked, so lists read again. */
  version: number;
  /** The server can't be reached. */
  offline: boolean;
}

const Host = createContext<CardHost | null>(null);
export const CardHostProvider = Host.Provider;
/** Null without a server account: card actions are then left out. */
export const useCardHost = () => useContext(Host);

/** Some WebViews have no clipboard API. Report this like a rejected write. */
export async function copyCardText(value: string) {
  await navigator.clipboard.writeText(value);
}

export const kindNames: Record<CardSelection["type"], string> = {
  album: "Album",
  playlist: "Playlist",
  station: "Station",
  scene: "Scene",
};
