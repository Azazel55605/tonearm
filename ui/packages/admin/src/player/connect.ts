import { PlayerError } from "./client";
import { MAX_QUEUE } from "./queue";
import type { Command, PlayerApi, RemoteState, Repeat, Track } from "./client";
import type { LocalPlayer, LocalState } from "./local";

type Action =
  | { type: "observe" }
  | { type: "transport"; control: { command: Command | { type: "adjustVolume"; delta: number } } }
  | {
      type: "transfer";
      queue: { ids: number[]; index: number; positionMs: number; shuffle: boolean; repeat: Repeat };
      play: boolean;
      output: string | null;
    }
  | { type: "output"; id: string };
interface Job {
  id: number;
  guest: boolean;
  request: { sessionId: string | null; revision: number | null; action: Action };
}
export interface Poll {
  refresh: boolean;
  job: Job | null;
}
interface Ack {
  id: number;
  error: string | null;
}
export interface TabReport {
  name: string;
  positionMs: number;
  snapshot:
    (Omit<RemoteState, "sessionId" | "connect"> & { signalPath: LocalState["signalPath"] }) | null;
  ack: Ack | null;
}
export interface ConnectStatus {
  enabled: boolean;
  name: string;
  status: "off" | "connecting" | "online" | "retrying" | "suspended";
  error: string | null;
}

function view(state: LocalState, volume: boolean): NonNullable<TabReport["snapshot"]> {
  return {
    revision: state.revision,
    queue: state.queue.map((t) => t.id),
    index: state.index,
    state: state.loading ? "paused" : state.state,
    positionMs: state.positionMs,
    repeat: state.repeat,
    shuffle: state.shuffle,
    signalPath: state.signalPath,
    volume: volume ? state.volume : null,
    muted: state.muted,
    error: state.needsGesture ? "Press Play in the browser to allow audio." : state.error,
  };
}

// A successful Transfer lets the controller pause the old player. A browser
// that needs a gesture or is still buffering must not acknowledge success.
function waitForStart(local: LocalPlayer, signal: AbortSignal, deadline: number) {
  return new Promise<void>((resolve, reject) => {
    const finish = (error?: string) => {
      unsubscribe();
      window.clearTimeout(timer);
      signal.removeEventListener("abort", cancel);
      if (error) reject(new Error(error));
      else resolve();
    };
    const revision = local.getSnapshot().revision;
    const cancel = () => {
      finish("The tab was disconnected.");
      if (local.getSnapshot().revision === revision) local.pause();
    };
    const check = () => {
      const s = local.getSnapshot();
      if (s.needsGesture) finish("Press Play in the browser to allow audio.");
      else if (s.error) finish(s.error);
      else if (s.revision !== revision || s.state !== "playing")
        finish("Playback changed in the browser.");
      else if (!s.loading) finish();
    };
    const unsubscribe = local.subscribe(check);
    const timer = window.setTimeout(
      () => {
        finish("The browser couldn't start in time.");
        local.pause();
      },
      Math.max(1, deadline - performance.now()),
    );
    signal.addEventListener("abort", cancel, { once: true });
    if (signal.aborted) cancel();
    else check();
  });
}

export class TabController {
  private state: ConnectStatus;
  private listeners = new Set<() => void>();
  private controlling = false;
  private hidden = false;
  private disposed = false;
  private poll: AbortController | null = null;
  private retry: number | undefined;

  constructor(
    private readonly api: PlayerApi,
    private readonly local: LocalPlayer,
  ) {
    this.state = {
      enabled: false,
      name: "Browser " + api.tab.id.slice(0, 4).toUpperCase(),
      status: "off",
      error: null,
    };
    window.addEventListener("pagehide", this.hide);
    window.addEventListener("pageshow", this.show);
  }
  subscribe = (notify: () => void) => {
    this.listeners.add(notify);
    return () => {
      this.listeners.delete(notify);
    };
  };
  getSnapshot = () => this.state;
  private update(patch: Partial<ConnectStatus>) {
    this.state = { ...this.state, ...patch };
    this.listeners.forEach((fn) => fn());
  }
  setName(name: string) {
    const value = name.trim();
    if (!value || Array.from(value).length > 64)
      throw new Error("Use a player name of 1–64 characters.");
    this.update({ name: value });
  }
  setEnabled(enabled: boolean) {
    if (this.disposed) return;
    this.update({ enabled });
    this.sync();
  }
  setControlling(value: boolean) {
    this.controlling = value;
    this.sync();
  }
  private hide = () => {
    this.hidden = true;
    this.sync();
  };
  private show = () => {
    this.hidden = false;
    this.sync();
  };
  private sync() {
    if (!this.state.enabled || this.controlling || this.hidden || this.disposed) {
      window.clearTimeout(this.retry);
      if (this.poll) {
        this.poll.abort();
        this.poll = null;
        void this.api.tab.withdraw().catch(() => {
          /* The server expires abandoned tabs. */
        });
      }
      this.update({ status: this.state.enabled ? "suspended" : "off", error: null });
    } else if (!this.poll) {
      this.poll = new AbortController();
      this.update({ status: "connecting", error: null });
      void this.run(this.poll.signal);
    }
  }
  dispose() {
    window.removeEventListener("pagehide", this.hide);
    window.removeEventListener("pageshow", this.show);
    this.listeners.clear();
    this.setEnabled(false);
    this.disposed = true;
  }
  private async run(signal: AbortSignal) {
    let ack: Ack | null = null;
    let previous: LocalState | undefined;
    while (!signal.aborted) {
      const state = this.local.getSnapshot();
      const changed =
        !previous ||
        state.revision !== previous.revision ||
        state.signalPath !== previous.signalPath ||
        state.needsGesture !== previous.needsGesture ||
        state.loading !== previous.loading;
      const snapshot = changed || ack ? view(state, this.local.capabilities.volume) : null;
      try {
        const reply = await this.api.tab.report(
          { name: this.state.name, positionMs: state.positionMs, snapshot, ack },
          signal,
        );
        if (signal.aborted) return;
        previous = reply.refresh ? undefined : state;
        ack = null;
        if (this.state.status !== "online") this.update({ status: "online", error: null });
        if (reply.job) {
          const job = reply.job;
          try {
            await this.execute(job, signal);
            ack = { id: job.id, error: null };
          } catch (e) {
            ack = {
              id: job.id,
              error: e instanceof Error ? e.message : "Browser playback failed.",
            };
          }
        }
      } catch (e) {
        if (signal.aborted) return;
        if (e instanceof PlayerError && [400, 413, 422].includes(e.status)) {
          // Reposting the same invalid snapshot cannot recover. Stop the
          // long poll and allow a fresh opt-in after correcting the queue.
          this.setEnabled(false);
          this.update({ error: `Browser control stopped. ${e.message}` });
          return;
        }
        this.update({ status: "retrying", error: "Can't reach Tonearm Connect. Retrying…" });
        this.retry = window.setTimeout(() => {
          if (!signal.aborted) void this.run(signal);
        }, 3000);
        return;
      }
    }
  }

  private async tracks(ids: number[], signal: AbortSignal, deadline: number) {
    const byId = new Map<number, Track>();
    const unique = [...new Set(ids)];
    if (!unique.length || ids.length > MAX_QUEUE)
      throw new Error("Choose up to 10,000 server tracks.");
    for (let i = 0; i < unique.length; i += 200) {
      for (const row of await this.api.outputs.tracks(unique.slice(i, i + 200))) {
        if (!("provider" in row)) byId.set(row.id, row);
      }
      if (signal.aborted || performance.now() >= deadline)
        throw new Error("The browser couldn't prepare the queue in time.");
    }
    return ids.map((id) => {
      const t = byId.get(id);
      if (!t) throw new Error("Choose tracks available in the server library.");
      return t;
    });
  }

  private async execute(job: Job, signal: AbortSignal) {
    if (job.guest) throw new Error("Browser control is private.");
    const { action, revision, sessionId } = job.request;
    const before = this.local.getSnapshot();
    if (
      (sessionId != null && sessionId !== this.api.tab.id) ||
      (revision != null && revision !== before.revision)
    )
      throw new Error("Playback changed. Try again.");
    const deadline = performance.now() + 10000;
    const resolve = async (ids: number[]) => {
      const tracks = await this.tracks(ids, signal, deadline);
      if (signal.aborted || before.revision !== this.local.getSnapshot().revision)
        throw new Error("Playback changed. Try again.");
      return tracks;
    };
    switch (action.type) {
      case "observe":
        return;
      case "output":
        if (action.id !== "Browser audio")
          throw new Error("Choose the audio device in the browser.");
        return;
      case "transfer": {
        if (action.output && action.output !== "Browser audio")
          throw new Error("Choose the browser output.");
        const q = action.queue;
        this.local.load(await resolve(q.ids), q.index, q.positionMs, {
          play: action.play,
          shuffle: q.shuffle,
          repeat: q.repeat,
        });
        break;
      }
      case "transport": {
        const c = action.control.command;
        switch (c.type) {
          case "load":
            this.local.load(await resolve(c.ids), c.index);
            break;
          case "insert":
            if (before.queue.length + c.ids.length > 10000) throw new Error("The queue is full.");
            this.local.insert(await resolve(c.ids), c.next);
            break;
          case "volume":
          case "adjustVolume":
            if (!this.local.capabilities.volume) throw new Error("Use the device volume controls.");
            this.local.setVolume(c.type === "volume" ? c.level : before.volume + c.delta);
            break;
          case "jump":
          case "remove":
            if (!before.queue[c.index]) throw new Error("The queue changed.");
            this.local.command(c);
            break;
          case "move":
            if (!before.queue[c.from] || !before.queue[c.to]) throw new Error("The queue changed.");
            this.local.command(c);
            break;
          case "play":
          case "seek":
          case "previous":
          case "next":
            if (!before.queue.length) throw new Error("Choose a track first.");
            this.local.command(c);
            break;
          case "pause":
          case "stop":
          case "clearUpcoming":
          case "mute":
          case "repeat":
          case "shuffle":
            this.local.command(c);
            break;
          default:
            throw new Error("This command isn't available for a browser player.");
        }
        break;
      }
      default:
        throw new Error("This action isn't available for a browser player.");
    }
    const current = this.local.getSnapshot();
    if (current.error) throw new Error(current.error);
    if (current.state === "playing" && current.loading)
      await waitForStart(this.local, signal, deadline);
  }
}
