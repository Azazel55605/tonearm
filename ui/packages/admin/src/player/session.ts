import { createPlayer, restoreSession, signIn, type BrowserPlayer, type Session } from "./index";

export type SessionView =
  | { status: "checking" }
  | { status: "signedOut"; expired: boolean }
  | { status: "ready"; player: BrowserPlayer }
  | { status: "unavailable"; error: string };

/** Tab lifetime. Browser cookies are shared across tabs. Never silently
 * transfer a tab's queue or private data to a newly signed-in account. */
export function createSessionStore(send: typeof fetch = fetch) {
  let view: SessionView = { status: "checking" };
  let generation = 0;
  const listeners = new Set<() => void>();
  const channel =
    typeof BroadcastChannel === "undefined"
      ? null
      : new BroadcastChannel("tonearm-browser-session");
  function update(next: SessionView) {
    view = next;
    listeners.forEach((fn) => fn());
  }
  function clear(expired: boolean) {
    ++generation;
    if (view.status === "ready") view.player.dispose();
    update({ status: "signedOut", expired });
  }
  function open(session: Session) {
    const player = createPlayer(
      session,
      () => {
        if (view.status === "ready" && view.player === player) clear(true);
      },
      send,
    );
    player.connect.setEnabled(true);
    update({ status: "ready", player });
  }
  async function restore() {
    if (view.status === "ready") return;
    const run = ++generation;
    update({ status: "checking" });
    try {
      const session = await restoreSession(send);
      if (run !== generation) return;
      if (session) open(session);
      else clear(false);
    } catch (e) {
      if (run === generation)
        update({
          status: "unavailable",
          error: e instanceof Error ? e.message : "Can't reach the server.",
        });
    }
  }
  async function login(username: string, password: string) {
    if (view.status !== "signedOut") throw new Error("Wait for the current session to finish.");
    const run = ++generation;
    const session = await signIn(username, password, send);
    if (run !== generation) return;
    channel?.postMessage(session.context);
    open(session);
  }
  async function logout() {
    if (view.status !== "ready") return;
    const { player } = view;
    await player.logout();
    if (view.status === "ready" && view.player === player) {
      channel?.postMessage(null);
      clear(false);
    }
  }
  function changed(e: MessageEvent) {
    if (view.status === "ready" && view.player.api.session.context !== e.data) clear(true);
  }
  channel?.addEventListener("message", changed);
  function dispose() {
    channel?.close();
    listeners.clear();
    clear(false);
  }
  return {
    getSnapshot: () => view,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    login,
    logout,
    restore,
    dispose,
  };
}
export type SessionStore = ReturnType<typeof createSessionStore>;
