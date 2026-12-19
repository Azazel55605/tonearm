/** Whether the saved server can be reached, with retries in the background. */
import { createContext, useContext, useSyncExternalStore } from "react";
import { errorText, server } from "./bridge";

export type Reachability = "online" | "offline" | "signedOut";

/**
 * `checking` only before the first answer; later checks keep the last status
 * and set `checking`.
 */
export interface ConnectionState {
  offlineMode?: boolean;
  status: Reachability | "unknown";
  checking: boolean;
  /** When the server last answered, in ms since the epoch. */
  lastSeen: number | null;
  /** When the next automatic check runs, while offline. */
  nextCheck: number | null;
}

/** Seconds between checks while offline; the last one repeats. */
export const RETRY_DELAYS = [5, 15, 30, 60];
const CHECK_TIMEOUT_MS = 4000;

export function classify(error: unknown): Reachability {
  const text = errorText(error);
  if (text.startsWith("Can't reach the server")) return "offline";
  if (text.startsWith("Sign in to the server again")) return "signedOut";
  // The server answered, even if with an error.
  return "online";
}

/** Asks the server who is signed in; no answer within a few seconds counts as offline. */
export async function checkServer(timeoutMs = CHECK_TIMEOUT_MS): Promise<Reachability> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<Reachability>((resolve) => {
    timer = setTimeout(() => resolve("offline"), timeoutMs);
  });
  try {
    return await Promise.race([server.get("auth/me").then(() => "online" as const), timeout]);
  } catch (e) {
    return classify(e);
  } finally {
    clearTimeout(timer);
  }
}

export class ConnectionMonitor {
  private s: ConnectionState = {
    status: "unknown",
    checking: false,
    lastSeen: null,
    nextCheck: null,
  };
  private listeners = new Set<() => void>();
  private timer: ReturnType<typeof setTimeout> | null = null;
  private attempt = 0;
  private running: Promise<void> | null = null;
  private stopped = false;
  private epoch = 0;

  constructor(
    private readonly check: () => Promise<Reachability> = checkServer,
    private readonly now: () => number = Date.now,
    offlineMode = false,
  ) {
    if (offlineMode) this.s = { ...this.s, status: "offline", offlineMode: true };
  }

  setOfflineMode(enabled: boolean) {
    if (!!this.s.offlineMode === enabled) return;
    this.epoch++;
    this.running = null;
    this.attempt = 0;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.set({ offlineMode: enabled, status: "offline", nextCheck: null, checking: false });
    if (!enabled) void this.tryNow();
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
  getSnapshot = () => this.s;

  private set(patch: Partial<ConnectionState>) {
    this.s = { ...this.s, ...patch };
    for (const listener of this.listeners) listener();
  }

  private schedule() {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    if (this.stopped || this.s.offlineMode || this.s.status !== "offline") {
      if (this.s.nextCheck !== null) this.set({ nextCheck: null });
      return;
    }
    const delay = (RETRY_DELAYS[Math.min(this.attempt, RETRY_DELAYS.length - 1)] ?? 60) * 1000;
    this.attempt += 1;
    this.set({ nextCheck: this.now() + delay });
    this.timer = setTimeout(() => void this.tryNow(), delay);
  }

  /** Checks now, unless a check is already running. */
  tryNow(): Promise<void> {
    if (this.stopped || this.s.offlineMode) return Promise.resolve();
    const epoch = this.epoch;
    this.running ??= (async () => {
      this.set({ checking: true });
      const status = await this.check().catch(classify);
      if (this.stopped || this.epoch !== epoch) return;
      if (status !== "offline") this.attempt = 0;
      this.set({
        status,
        checking: false,
        lastSeen: status === "offline" ? this.s.lastSeen : this.now(),
      });
      this.schedule();
    })().finally(() => {
      if (epoch === this.epoch) this.running = null;
    });
    return this.running;
  }

  /**
   * A library request failed. Network failures mean the server went away;
   * a check confirms it before the library switches to downloads.
   */
  report(error: unknown) {
    if (this.s.offlineMode) return;
    const status = classify(error);
    if (status === "offline" && this.s.status !== "offline") void this.tryNow();
    else if (status === "signedOut") this.set({ status });
  }

  /** Checks at once, then whenever the app returns or the network changes. */
  start() {
    this.stopped = false;
    void this.tryNow();
    const again = () => {
      if (this.s.status === "offline") void this.tryNow();
    };
    const visible = () => {
      if (document.visibilityState === "visible") again();
    };
    window.addEventListener("online", again);
    window.addEventListener("focus", again);
    document.addEventListener("visibilitychange", visible);
    return () => {
      this.stopped = true;
      if (this.timer) clearTimeout(this.timer);
      window.removeEventListener("online", again);
      window.removeEventListener("focus", again);
      document.removeEventListener("visibilitychange", visible);
    };
  }
}

const ConnectionContext = createContext<ConnectionMonitor | null>(null);
export const ConnectionProvider = ConnectionContext.Provider;
export const useConnectionMonitor = () => useContext(ConnectionContext);

const noServer: ConnectionState = {
  status: "unknown",
  checking: false,
  lastSeen: null,
  nextCheck: null,
};
const none = () => () => {};

/** The connection state; `unknown` when there's no server. */
export function useConnection(): ConnectionState {
  const monitor = useConnectionMonitor();
  return useSyncExternalStore(
    monitor ? monitor.subscribe : none,
    monitor ? monitor.getSnapshot : () => noServer,
  );
}
