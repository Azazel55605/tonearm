/** These administrative endpoints never grant playback or return reader keys. */
export type Selection =
  { type: "album"; id: number } | { type: "playlist" | "station" | "scene"; id: string };
export type Kind = Selection["type"];

export interface Choice {
  selection: Selection;
  title: string;
  subtitle?: string;
}
export interface Card {
  id: string;
  username: string;
  label: string;
  shared: boolean;
  revision: number;
  updatedAt: number;
  selection: Selection;
  info: { title: string; subtitle: string; artworkId: number | null } | null;
}
export interface Page<T> {
  items: T[];
  next: number | null;
}
export interface PrintSettings {
  format: "wallet" | "square" | "postcard";
  paper: "a4" | "letter" | "single";
  style: "paper" | "ink" | "sleeve";
  cropMarks: boolean;
  artwork: boolean;
}
export interface Proof {
  html: string;
  pageWidthMm: number;
  pageHeightMm: number;
}
interface Edit {
  label: string;
  shared: boolean;
  selection?: Selection;
}
type Request = <T>(method: string, path: string, body?: unknown) => Promise<T>;

const base = "/jukebox/admin/cards";
const path = (id: string) => base + "/" + encodeURIComponent(id);
const query = (q: string, offset: number) =>
  new URLSearchParams({ q, offset: String(offset) }).toString();

export function musicCardsApi(request: Request) {
  return {
    musicCards: {
      list: (search: string, offset: number) =>
        request<Page<Card>>("GET", base + "?" + query(search, offset)),
      choices: (id: string, kind: Kind, search: string, offset: number) =>
        request<Page<Choice>>(
          "GET",
          path(id) + "/choices?kind=" + kind + "&" + query(search, offset),
        ),
      edit: (card: Card, edit: Edit) =>
        request<undefined>("PUT", path(card.id), { ...edit, revision: card.revision }),
      revoke: (card: Card) =>
        request<undefined>("DELETE", path(card.id) + "?revision=" + card.revision),
      print: (id: string, settings: PrintSettings) =>
        request<Proof>("POST", "/jukebox/admin/print", { cards: [id], ...settings }),
    },
  };
}
