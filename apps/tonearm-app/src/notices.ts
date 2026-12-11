/** Short notices shown in a corner, over the content, then dismissed on their own. */
import { createContext, useContext, useSyncExternalStore } from "react";
import type { ToastItem } from "@tonearm/design";

export interface Notice extends ToastItem {
  /** Seconds before it goes away; problems stay longer. */
  seconds?: number;
}

const MAX = 3;

export class NoticeStore {
  private items: Notice[] = [];
  private timers = new Map<string, ReturnType<typeof setTimeout>>();
  private listeners = new Set<() => void>();

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  getSnapshot = () => this.items;

  private publish(items: Notice[]) {
    this.items = items;
    for (const listener of this.listeners) listener();
  }

  /** Shows a notice; one with the same `id` replaces it and restarts its timer. */
  show(notice: Notice) {
    const others = this.items.filter((n) => n.id !== notice.id);
    const kept = others.slice(Math.max(0, others.length - (MAX - 1)));
    for (const dropped of others.filter((n) => !kept.includes(n))) this.clear(dropped.id);
    this.publish([...kept, notice]);
    this.clear(notice.id);
    const seconds = notice.seconds ?? (notice.tone === "problem" ? 8 : 5);
    this.timers.set(
      notice.id,
      setTimeout(() => this.dismiss(notice.id), seconds * 1000),
    );
  }

  private clear(id: string) {
    const timer = this.timers.get(id);
    if (timer) clearTimeout(timer);
    this.timers.delete(id);
  }

  dismiss = (id: string) => {
    this.clear(id);
    if (this.items.some((n) => n.id === id)) this.publish(this.items.filter((n) => n.id !== id));
  };
}

const NoticeContext = createContext<NoticeStore | null>(null);
export const NoticeProvider = NoticeContext.Provider;
export const useNoticeStore = () => useContext(NoticeContext);

const none = () => () => {};
const empty: Notice[] = [];

export function useNotices(): Notice[] {
  const store = useNoticeStore();
  return useSyncExternalStore(
    store ? store.subscribe : none,
    store ? store.getSnapshot : () => empty,
  );
}

/**
 * Wording for a playback error. An unreachable server is already shown by the
 * connection status, so it gets a short line instead of the raw error.
 */
export function playbackNotice(error: string): Notice {
  if (/can't reach the server/i.test(error))
    return {
      id: "playback",
      tone: "problem",
      message: "Couldn't play this track: the server can't be reached.",
    };
  return { id: "playback", tone: "problem", message: error };
}
