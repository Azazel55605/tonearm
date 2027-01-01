import { checkQueueSize, randomFirst, shuffled } from "./queue";
import { playerApi, type Command, type Remote, type Session, type Track } from "./client";
import { TabController } from "./connect";
import { LocalPlayer } from "./local";
import { RemoteController } from "./remote";

export * from "./client";
export * from "./capabilities";
export type { LocalState } from "./local";
export type { RemoteView } from "./remote";

/** Create once per signed-in tab, outside the render cycle. */
export function createPlayer(
  session: Session,
  onExpired: () => void,
  send: typeof fetch = fetch,
  audio = new Audio(),
) {
  let closed = false;
  const api = playerApi(
    session,
    () => {
      if (!closed) {
        dispose();
        onExpired();
      }
    },
    send,
  );
  const local = new LocalPlayer(api, audio);
  const remote = new RemoteController(api);
  const connect = new TabController(api, local);

  function dispose() {
    if (closed) return;
    closed = true;
    connect.dispose();
    remote.dispose();
    local.dispose();
  }
  async function logout() {
    connect.setEnabled(false);
    local.stop();
    await remote.select(null);
    await api.logout();
    dispose();
  }
  async function selectOutput(target: Remote | null) {
    connect.setControlling(target !== null);
    if (target) local.pause();
    await remote.select(target);
  }

  // Local playback intentionally starts before the first await so the
  // browser can associate play() with a click, key or touch gesture.
  async function load(
    tracks: readonly Track[],
    index = 0,
    pauseHistory = false,
    folderShuffle?: boolean,
  ) {
    checkQueueSize(tracks.length);
    if (!tracks[index]) throw new RangeError("Choose a track in the queue.");
    const { target, snapshot } = remote.getSnapshot();
    if (target) {
      // A receiver with shuffle on randomizes upcoming tracks itself. Only
      // choose its first track. Otherwise send the finished one-time order.
      if (folderShuffle === false && snapshot?.shuffle) {
        await remote.command({ type: "shuffle", enabled: false });
        if (remote.getSnapshot().target !== target) throw new Error("Output changed. Try again.");
      }
      const queue = folderShuffle
        ? snapshot?.shuffle
          ? randomFirst(tracks)
          : shuffled(tracks)
        : tracks;
      await remote.command({ type: "load", ids: queue.map((t) => t.id), index }, pauseHistory);
    } else if (folderShuffle !== undefined) {
      local.load(folderShuffle ? randomFirst(tracks) : tracks, index, 0, undefined, folderShuffle);
    } else local.load(tracks, index);
  }
  async function insert(tracks: readonly Track[], next = false, pauseHistory = false) {
    const { target, snapshot } = remote.getSnapshot();
    if (target) checkQueueSize((snapshot?.queue.length ?? 0) + tracks.length);
    if (target)
      await remote.command({ type: "insert", ids: tracks.map((t) => t.id), next }, pauseHistory);
    else local.insert(tracks, next);
  }
  async function command(c: Exclude<Command, { type: "load" | "insert" }>) {
    if (remote.getSnapshot().target) return remote.command(c);
    return local.command(c);
  }
  return { api, local, remote, connect, selectOutput, load, insert, command, logout, dispose };
}
export type BrowserPlayer = ReturnType<typeof createPlayer>;
