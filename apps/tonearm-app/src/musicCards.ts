/** Revocable server references. External links always require confirmation. */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { server } from "./bridge";
import type { Station } from "./radio";
import type { RoomTarget } from "./roomApi";
import type { Scene } from "./scenes";

export type CardSelection =
  { type: "album"; id: number } | { type: "playlist" | "station" | "scene"; id: string };
export interface CardDraft {
  selection: CardSelection;
  label?: string;
  shared?: boolean;
}
interface Reference {
  id: string;
  revision: number;
}
export interface MusicCard extends Reference {
  uri: string;
  label: string;
  shared: boolean;
  mine: boolean;
  updatedAt: number;
  /** Only the owner sees the underlying private item ID. */
  selection?: CardSelection;
}
export interface CardPreview extends MusicCard {
  info: { kind: CardSelection["type"]; title: string; subtitle: string; artworkId: number | null };
}
export interface CardOutput {
  name: string;
  output: RoomTarget;
  mine: boolean;
  here: boolean;
  kind: "group" | "cast" | "connect";
  available: boolean;
  status?: "available" | "offline" | "unknown" | "busy" | "playing";
  volume: boolean;
  scenes: Array<{ id: string; name: string }>;
}
export type CardResult =
  | { type: "started"; output: RoomTarget }
  | { type: "tracks"; ids: number[] }
  | { type: "radio"; station: Station }
  | { type: "scene"; id: string; definition: Scene };
export interface PrintJob {
  /** Ordered card IDs. Repeat an ID for extra copies. */
  cards: string[];
  format?: "wallet" | "square" | "postcard";
  paper?: "a4" | "letter" | "single";
  style?: "paper" | "ink" | "sleeve";
  cropMarks?: boolean;
  artwork?: boolean;
}
export interface PrintPreview {
  /** Render only as srcDoc of an iframe with an empty sandbox attribute. */
  html: string;
  widthMm: number;
  heightMm: number;
  pageWidthMm: number;
  pageHeightMm: number;
  pages: number;
  perPage: number;
}
export interface OutputGrant {
  output: RoomTarget;
  transport?: boolean;
  metadata?: boolean;
  volume?: boolean;
  scenes?: string[];
  cards?: Reference[];
}
export type PairingPolicy =
  | { type: "reader"; name: string; output: RoomTarget; pauseHistory?: boolean }
  | { type: "homeAssistant"; name: string; outputs: OutputGrant[] };
export interface Pairing {
  id: string;
  createdAt: number;
  policy: PairingPolicy;
}

export function musicCardId(value: string): string | null {
  return /^(?:tonearm:\/\/card\/)?([a-f0-9]{32})$/.exec(value.trim())?.[1] ?? null;
}
function checked(value: string): string {
  const id = musicCardId(value);
  if (!id) throw new Error("Scan a Tonearm music card.");
  return id;
}
const path = (id: string) => "jukebox/cards/" + checked(id);

export const musicCards = {
  list: () => server.get<MusicCard[]>("jukebox/cards"),
  preview: (id: string) => server.get<CardPreview>(path(id)),
  create: (draft: CardDraft) => server.send<CardPreview>("POST", "jukebox/cards", draft),
  reassign: ({ id, revision }: Reference, draft: CardDraft) =>
    server.send<CardPreview>("PUT", path(id), { ...draft, revision }),
  revoke: (id: string) => server.send<null>("DELETE", path(id)),
  outputs: () => server.get<CardOutput[]>("jukebox/outputs"),
  /** null delegates to this app. A remote start is already applied on success. */
  play: ({ id, revision }: Reference, output: RoomTarget | null, pauseHistory: boolean) =>
    server.send<CardResult>("POST", path(id) + "/play", { revision, output, pauseHistory }),
  print: (job: PrintJob) => server.send<PrintPreview>("POST", "jukebox/print", job),
  export: (preview: PrintPreview) => invoke<string | null>("music_card_export", { preview }),
  pairings: () => server.get<Pairing[]>("jukebox/pairings"),
  pair: (policy: PairingPolicy) =>
    server.send<Pairing & { token: string }>("POST", "jukebox/pairings", policy),
  updateReader: (id: string, policy: Extract<PairingPolicy, { type: "reader" }>) =>
    server.send<Pairing>("PUT", "jukebox/pairings/" + checked(id), policy),
  unpair: (id: string) => server.send<null>("DELETE", "jukebox/pairings/" + checked(id)),
};

export type CardEvent =
  | { type: "scan" | "preview" | "waiting" | "written"; id: string }
  | { type: "cancelled" }
  | { type: "error"; message: string };
const android = <T = void>(request: object) => invoke<T>("android_music_card", { request });
export const androidMusicCards = {
  status: () => android<{ nfc: boolean; enabled: boolean; scanner: boolean }>({ type: "status" }),
  scan: () => android({ type: "scan" }),
  write: (id: string, replace = false) => android({ type: "write", id: checked(id), replace }),
  cancel: () => android({ type: "cancel" }),
  /** Register once at app start. Drain pending cold-start and live events exactly once. */
  async subscribe(receive: (event: CardEvent) => void, failed: (error: unknown) => void) {
    let live = true;
    const take = () =>
      void android<CardEvent | { type?: never }>({ type: "take" })
        .then((event) => {
          if (live && event.type) receive(event);
        })
        .catch(failed);
    const stop = await listen("music-card-changed", take);
    // The scanner activity can finish before Android resumes the WebView.
    // Native take is atomic, so a delayed event can't re-open the same card.
    const resume = () => {
      if (!document.hidden) take();
    };
    document.addEventListener("visibilitychange", resume);
    take();
    return () => {
      live = false;
      document.removeEventListener("visibilitychange", resume);
      stop();
    };
  },
};
