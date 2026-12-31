/**
 * Card events from the phone: QR results, stickers and links, including the one that opened
 * the app. Started once at the app root. A card waits here until someone is signed in, and
 * an external link always opens a preview.
 */
import { useEffect, useState, useSyncExternalStore } from "react";
import { errorText } from "./bridge";
import { androidMusicCards, type CardEvent } from "./musicCards";

export type NfcState =
  | { kind: "idle" }
  | { kind: "waiting" | "written"; id: string }
  | { kind: "error"; message: string };

interface State {
  /** A scanned card that hasn't been opened yet. */
  pending: string | null;
  nfc: NfcState;
  /** A problem with a scan rather than a sticker being written. */
  problem: { message: string } | null;
}

const idle: NfcState = { kind: "idle" };

export class CardLink {
  private state: State = { pending: null, nfc: idle, problem: null };
  private listeners = new Set<() => void>();
  /** The card whose sticker is being written, until its result arrives. */
  private writing: string | null = null;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  get = () => this.state;
  private set(change: Partial<State>) {
    this.state = { ...this.state, ...change };
    for (const listener of this.listeners) listener();
  }

  private active: ((id: string, current: () => boolean) => Promise<void>) | undefined;
  private generation = 0;
  intercept(play: NonNullable<CardLink["active"]>) {
    this.active = play;
    return () => {
      this.active = undefined;
      this.generation++;
    };
  }

  receive = (event: CardEvent) => {
    switch (event.type) {
      case "scan":
      case "preview": {
        const generation = ++this.generation;
        if (event.type === "scan" && this.active) {
          this.writing = null;
          this.set({ pending: null, nfc: idle, problem: null });
          const current = () => generation === this.generation;
          void this.active(event.id, current).catch((e: unknown) => {
            if (current()) this.set({ pending: event.id, problem: { message: errorText(e) } });
          });
          return;
        }
        this.writing = null;
        return this.set({ pending: event.id, nfc: idle, problem: null });
      }
      case "waiting":
        return this.set({ nfc: { kind: "waiting", id: event.id } });
      case "written":
        this.writing = null;
        return this.set({ nfc: { kind: "written", id: event.id } });
      case "cancelled":
        this.writing = null;
        return this.set({ nfc: idle });
      case "error":
        if (!this.writing) return this.set({ problem: { message: event.message } });
        this.writing = null;
        return this.set({ nfc: { kind: "error", message: event.message } });
    }
  };
  failed = (e: unknown) => this.receive({ type: "error", message: errorText(e) });

  /** Returns the function that stops listening. */
  start = () => {
    let live = true;
    let stop: (() => void) | undefined;
    androidMusicCards.subscribe(this.receive, this.failed).then((off) => {
      if (live) stop = off;
      else off();
    }, this.failed);
    return () => {
      live = false;
      stop?.();
    };
  };

  take = () => this.set({ pending: null });
  seen = () => this.set({ problem: null });

  scan = () => {
    this.writing = null;
    this.set({ problem: null });
    return androidMusicCards.scan().then(() => undefined, this.failed);
  };
  write = (id: string, replace = false) => {
    this.writing = id;
    this.set({ nfc: idle });
    return androidMusicCards.write(id, replace).then(() => undefined, this.failed);
  };
  /** Stops waiting for a sticker and forgets the last result. */
  cancel = () => {
    const waiting = this.writing !== null;
    this.writing = null;
    if (this.state.nfc.kind !== "idle") this.set({ nfc: idle });
    if (waiting) void androidMusicCards.cancel().catch(() => undefined);
  };
}

export const cardLink = new CardLink();
export const useCardLink = () => useSyncExternalStore(cardLink.subscribe, cardLink.get);

export type CardTools = Awaited<ReturnType<typeof androidMusicCards.status>>;

/** What this phone can do, read again when the app returns: NFC may have been turned on. */
export function useCardTools(android: boolean): CardTools | null {
  const [tools, setTools] = useState<CardTools | null>(null);
  useEffect(() => {
    if (!android) return;
    let live = true;
    const read = () => {
      if (document.hidden) return;
      androidMusicCards.status().then(
        (next) => live && setTools(next),
        () => live && setTools(null),
      );
    };
    read();
    document.addEventListener("visibilitychange", read);
    return () => {
      live = false;
      document.removeEventListener("visibilitychange", read);
    };
  }, [android]);
  return tools;
}
