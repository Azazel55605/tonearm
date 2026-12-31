import { PlayerError, type Command, type PlayerApi, type Remote, type RemoteState } from "./client";

export interface RemoteView {
  target: Remote | null;
  snapshot: RemoteState | null;
  busy: boolean;
  error: string | null;
}

/** One selected remote. Failed commands are never replayed against a new
 * queue or redirected to the local player. */
export class RemoteController {
  private view: RemoteView = { target: null, snapshot: null, busy: false, error: null };
  private generation = 0;
  private timer: number | undefined;
  private listeners = new Set<() => void>();
  private disposed = false;

  constructor(private readonly api: PlayerApi) {}
  getSnapshot = () => this.view;
  subscribe = (notify: () => void) => {
    this.listeners.add(notify);
    return () => {
      this.listeners.delete(notify);
    };
  };
  private update(patch: Partial<RemoteView>) {
    this.view = { ...this.view, ...patch };
    this.listeners.forEach((fn) => fn());
  }

  async select(target: Remote | null) {
    if (this.disposed) return;
    ++this.generation;
    window.clearTimeout(this.timer);
    this.update({ target, snapshot: null, error: null, busy: false });
    if (target) await this.refresh();
  }
  dispose() {
    void this.select(null);
    this.disposed = true;
    this.listeners.clear();
  }
  private follow(generation: number) {
    if (generation !== this.generation) return;
    this.timer = window.setTimeout(() => void this.refresh(), this.view.error ? 5000 : 1500);
  }
  async refresh() {
    const { target, busy } = this.view;
    if (!target || busy) return;
    window.clearTimeout(this.timer);
    const generation = ++this.generation;
    try {
      const snapshot = await this.api.outputs.state(target);
      if (generation === this.generation) this.update({ snapshot, error: null });
    } catch (e) {
      if (generation === this.generation)
        this.update({
          snapshot: null,
          error: e instanceof Error ? e.message : "Output unavailable.",
        });
    } finally {
      this.follow(generation);
    }
  }

  async command(command: Command, pauseHistory = false) {
    const { target, snapshot, busy } = this.view;
    if (!target || !snapshot || busy) throw new Error("Wait for the output to be ready.");
    window.clearTimeout(this.timer);
    const generation = ++this.generation;
    this.update({ busy: true, error: null });
    try {
      const result = await this.api.outputs.command(target, snapshot, command, pauseHistory);
      if (generation === this.generation) this.update({ snapshot: result, busy: false });
    } catch (e) {
      if (generation === this.generation) {
        this.update({
          busy: false,
          snapshot: null,
          error: e instanceof Error ? e.message : "The output didn't respond.",
        });
        if (e instanceof PlayerError && e.status === 409) await this.refresh();
      }
      throw e;
    } finally {
      this.follow(generation);
    }
  }
}
