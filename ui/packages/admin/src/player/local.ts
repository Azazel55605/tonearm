import { checkQueueSize } from "./queue";
import { overallStatus, type SignalPath } from "@tonearm/design";
import {
  candidates,
  capabilities,
  signalPath,
  type Capabilities,
  type Quality,
} from "./capabilities";
import type { Command, Format, PlayerApi, RemoteState, Repeat, Track } from "./client";

export interface LocalState {
  revision: number;
  queue: readonly Track[];
  index: number;
  positionMs: number;
  state: RemoteState["state"];
  loading: boolean;
  needsGesture: boolean;
  error: string | null;
  quality: Quality;
  format: Format | null;
  signalPath: SignalPath | null;
  volume: number;
  muted: boolean;
  shuffle: boolean;
  repeat: Repeat;
}

function position(track: Track, ms: number) {
  return Math.min(track.durationMs || Infinity, Math.max(0, Math.round(ms)));
}

/** A single media element, reused across tracks to retain user activation.
 * Public positions are always relative to the track, including on CUE sheets. */
export class LocalPlayer {
  readonly capabilities: Capabilities;
  private listeners = new Set<() => void>();
  private state: LocalState;
  private remaining: Format[] = [];
  private generation = 0;
  private disposed = false;
  private loaded = false;
  private endTimer: number | undefined;
  private heartbeat: number | undefined;
  private readonly device =
    "Browser " +
    Array.from(crypto.getRandomValues(new Uint8Array(4)), (x) =>
      x.toString(16).padStart(2, "0"),
    ).join("");
  private reporting = false;
  private pending: Parameters<PlayerApi["report"]>[0] | undefined;
  private unshuffled: Track[] = [];

  constructor(
    private readonly api: PlayerApi,
    private readonly audio = new Audio(),
  ) {
    this.capabilities = capabilities(audio, api.session.audio);
    this.state = {
      revision: 0,
      queue: [],
      index: 0,
      positionMs: 0,
      state: "stopped",
      loading: false,
      needsGesture: false,
      error: null,
      quality: "auto",
      format: null,
      signalPath: null,
      volume: Math.round(audio.volume * 100),
      muted: audio.muted,
      shuffle: false,
      repeat: "off",
    };
    for (const [name, handler] of Object.entries(this.events))
      audio.addEventListener(name, handler);
  }

  getSnapshot = () => this.state;
  subscribe = (notify: () => void) => {
    this.listeners.add(notify);
    return () => {
      this.listeners.delete(notify);
    };
  };
  private get track() {
    return this.state.queue[this.state.index];
  }
  private update(patch: Partial<LocalState>) {
    const s = { ...this.state, ...patch };
    // A natural progress tick never invalidates a controller's queue revision.
    if (
      "queue" in patch ||
      "index" in patch ||
      s.repeat !== this.state.repeat ||
      s.shuffle !== this.state.shuffle ||
      s.state !== this.state.state
    )
      s.revision++;
    if (
      "format" in patch ||
      "volume" in patch ||
      "muted" in patch ||
      "index" in patch ||
      "error" in patch ||
      "queue" in patch
    ) {
      const track = s.queue[s.index];
      s.signalPath =
        track && s.format
          ? signalPath(track, s.format, this.capabilities, s.volume, s.muted, s.error)
          : null;
    }
    this.state = s;
    this.listeners.forEach((fn) => fn());
  }

  command(c: Exclude<Command, { type: "load" | "insert" }>) {
    switch (c.type) {
      case "play":
      case "pause":
      case "stop":
      case "next":
      case "previous":
      case "clearUpcoming":
        return this[c.type]();
      case "jump":
      case "remove":
        return this[c.type](c.index);
      case "move":
        return this.move(c.from, c.to);
      case "seek":
        return this.seek(c.positionMs);
      case "volume":
        return this.setVolume(c.level);
      case "mute":
        return this.setMuted(c.muted);
      case "shuffle":
        return this.setShuffle(c.enabled);
      case "repeat":
        return this.setRepeat(c.mode);
    }
  }

  load(
    tracks: readonly Track[],
    index = 0,
    positionMs = 0,
    transfer?: { play: boolean; shuffle: boolean; repeat: Repeat },
    folderShuffle?: boolean,
  ) {
    if (this.disposed) return;
    checkQueueSize(tracks.length);
    const track = tracks[index];
    if (!track || !Number.isFinite(positionMs))
      throw new RangeError("Choose a track in the queue.");
    this.update({
      queue: [...tracks],
      shuffle: transfer?.shuffle ?? folderShuffle ?? this.state.shuffle,
      repeat: transfer?.repeat ?? this.state.repeat,
      index,
      format: null,
      positionMs: position(track, positionMs),
    });
    this.unshuffled = [];
    // A transferred queue is already in playback order.
    if (this.state.shuffle && !transfer) this.shuffleUpcoming(true);
    this.start(transfer?.play ?? true);
  }

  insert(tracks: readonly Track[], next = false) {
    if (!tracks.length || this.disposed) return;
    if (!this.state.queue.length) {
      this.load(tracks);
      return;
    }
    checkQueueSize(this.state.queue.length + tracks.length);
    const queue = [...this.state.queue];
    queue.splice(next ? this.state.index + 1 : queue.length, 0, ...tracks);
    this.update({ queue });
  }
  remove(i: number) {
    const queue = [...this.state.queue];
    if (!queue[i]) return;
    queue.splice(i, 1);
    const current = this.state.index === i;
    const index = Math.max(
      0,
      Math.min(queue.length - 1, this.state.index - Number(i < this.state.index)),
    );
    const playing = this.state.state === "playing";
    if (current) this.stop();
    this.update({ queue, index });
    if (current && playing && queue[i]) this.jump(index);
  }
  move(from: number, to: number) {
    const queue = [...this.state.queue];
    if (!queue[from] || !queue[to] || from === to) return;
    queue.splice(to, 0, ...queue.splice(from, 1));
    const i = this.state.index;
    const index = i === from ? to : i + Number(to <= i && i < from) - Number(from < i && i <= to);
    this.update({ queue, index });
  }
  clearUpcoming() {
    this.update({ queue: this.state.queue.slice(0, this.state.index + 1) });
  }
  // Match a shared receiver. The displayed queue is the actual play order.
  private shuffleUpcoming(enabled: boolean) {
    const queue = [...this.state.queue];
    const start = this.state.index + 1;
    if (enabled) {
      this.unshuffled = queue.slice(start);
      for (let i = queue.length - 1; i > start; i--) {
        const j = start + Math.floor(Math.random() * (i - start + 1));
        const first = queue[i],
          second = queue[j];
        if (first && second) {
          queue[i] = second;
          queue[j] = first;
        }
      }
    } else {
      const positions = new Map(this.unshuffled.map((track, i) => [track, i]));
      const upcoming = queue.splice(start);
      upcoming.sort((a, b) => (positions.get(a) ?? Infinity) - (positions.get(b) ?? Infinity));
      queue.push(...upcoming);
      this.unshuffled = [];
    }
    this.update({ shuffle: enabled, queue });
  }
  setShuffle(shuffle: boolean) {
    if (shuffle !== this.state.shuffle) this.shuffleUpcoming(shuffle);
  }
  setRepeat(repeat: Repeat) {
    this.update({ repeat });
  }
  setQuality(quality: Quality) {
    if (quality === this.state.quality) return;
    this.update({ quality });
    if (this.track && this.state.state !== "stopped") this.start(this.state.state === "playing");
  }
  setVolume(level: number) {
    if (!this.capabilities.volume || !Number.isFinite(level)) return;
    this.audio.volume = Math.max(0, Math.min(100, level)) / 100;
    this.events.volumechange();
  }
  setMuted(muted: boolean) {
    this.audio.muted = muted;
    this.events.volumechange();
  }
  jump(index: number) {
    if (this.disposed || !this.state.queue[index]) return;
    this.update({ index, positionMs: 0, format: null });
    this.start(true);
  }
  previous() {
    const i = this.state.index;
    if (this.state.positionMs > 3000 || i <= 0) this.seek(0);
    else this.jump(i - 1);
  }
  next() {
    const next = this.state.index + 1;
    if (next < this.state.queue.length) this.jump(next);
    else if (this.state.repeat === "all" && this.state.queue.length) this.jump(0);
    else this.stop();
  }
  seek(ms: number) {
    if (!this.track || !Number.isFinite(ms)) return;
    this.update({ positionMs: position(this.track, ms), revision: this.state.revision + 1 });
    if (this.loaded) this.align();
  }
  play() {
    if (!this.track || this.disposed || this.state.state === "playing") return;
    if (!this.state.format || this.state.error || this.state.state === "stopped") this.start(true);
    else this.requestPlay();
  }
  pause() {
    if (this.state.state !== "playing") return;
    this.generation++;
    window.clearTimeout(this.endTimer);
    this.audio.pause();
    this.update({ state: "paused", loading: false });
    this.report();
  }
  stop() {
    if (this.state.state === "stopped" && !this.state.error) return;
    this.resetElement();
    this.update({
      state: "stopped",
      loading: false,
      positionMs: 0,
      error: null,
      needsGesture: false,
    });
    this.report();
    this.update({ format: null });
  }
  dispose() {
    if (this.disposed) return;
    this.disposed = true;
    for (const [name, handler] of Object.entries(this.events))
      this.audio.removeEventListener(name, handler);
    this.listeners.clear();
    this.stop();
    this.unshuffled = [];
    this.update({ queue: [], index: 0 });
  }

  private resetElement() {
    this.generation++;
    this.loaded = false;
    window.clearTimeout(this.endTimer);
    this.audio.pause();
    this.audio.removeAttribute("src");
    this.audio.load();
  }
  private start(playing: boolean) {
    if (!this.track) return;
    this.remaining = candidates(this.track, this.capabilities, this.state.quality);
    this.open(playing);
  }
  private open(playing: boolean) {
    this.resetElement();
    const format = this.remaining.shift();
    const t = this.track;
    if (!t) return;
    if (!format) {
      this.update({
        state: "stopped",
        loading: false,
        needsGesture: false,
        error: "No playable format is available. Check the browser and server formats.",
      });
      this.report();
      return;
    }
    this.update({
      format,
      loading: true,
      state: playing ? "playing" : "paused",
      error: null,
      needsGesture: false,
    });
    const from = (t.startMs + this.state.positionMs) / 1000;
    // The fragment is a hint for seeking before the first sample. The event
    // handlers below enforce boundaries on browsers which ignore fragments.
    const fragment =
      from || t.endMs != null ? "#t=" + from + (t.endMs != null ? "," + t.endMs / 1000 : "") : "";
    this.audio.preload = "auto";
    this.audio.src = this.api.audio(t.id, format) + fragment;
    if (playing) this.requestPlay();
  }
  private requestPlay() {
    const generation = ++this.generation;
    this.update({ state: "playing", loading: true, needsGesture: false });
    void this.audio.play().catch((e: unknown) => {
      if (generation !== this.generation) return;
      const name = e instanceof DOMException || e instanceof Error ? e.name : "";
      if (name === "NotAllowedError") {
        this.update({ state: "paused", loading: false, needsGesture: true });
        this.report();
      } else if (name === "AbortError") {
        this.pause();
      } else this.fail(name === "NotSupportedError");
    });
  }
  private fail(decode: boolean) {
    if (this.state.state === "stopped" || this.state.error) return;
    if (decode && this.remaining.length) {
      this.open(this.state.state === "playing");
      return;
    }
    this.resetElement();
    this.update({
      state: "stopped",
      loading: false,
      needsGesture: false,
      error: decode
        ? "The browser couldn't decode this track in the available formats."
        : "The audio stream was interrupted. Check the connection and try again.",
    });
    this.report();
  }
  private align() {
    if (!this.track) return;
    const seconds = (this.track.startMs + this.state.positionMs) / 1000;
    if (Math.abs(this.audio.currentTime - seconds) > 0.001) this.audio.currentTime = seconds;
    this.scheduleEnd();
  }
  private scheduleEnd() {
    window.clearTimeout(this.endTimer);
    const end = this.track?.endMs;
    if (end == null || this.audio.paused || !this.loaded || this.state.state !== "playing") return;
    const ms = (end - this.audio.currentTime * 1000) / this.audio.playbackRate;
    this.endTimer = window.setTimeout(
      () => {
        this.progress();
        this.scheduleEnd();
      },
      Math.max(15, Math.min(ms, 2_147_483_647)),
    );
  }
  private finish() {
    if (!this.loaded || this.state.state !== "playing") return;
    if (this.state.repeat === "one") this.jump(this.state.index);
    else this.next();
  }
  private progress() {
    if (!this.loaded || !this.track || this.audio.seeking) return;
    const ms = Math.round(this.audio.currentTime * 1000);
    if (this.track.endMs != null && ms >= this.track.endMs && this.state.state === "playing")
      this.finish();
    else this.update({ positionMs: position(this.track, ms - this.track.startMs) });
  }
  private events = {
    loadedmetadata: () => {
      if (!this.state.format || this.state.state === "stopped") return;
      this.loaded = true;
      this.align();
      if (this.state.state === "paused") this.update({ loading: false });
    },
    playing: () => {
      if (this.audio.paused || this.state.state === "stopped") return;
      this.update({ state: "playing", loading: false, needsGesture: false });
      this.scheduleEnd();
      this.report();
    },
    pause: () => {
      if (!this.loaded || !this.audio.paused || this.state.state !== "playing") return;
      if (
        this.audio.ended ||
        (this.track?.endMs != null && this.audio.currentTime * 1000 >= this.track.endMs - 1)
      )
        this.finish();
      else this.pause();
    },
    waiting: () => {
      if (this.state.state === "playing") this.update({ loading: true });
    },
    timeupdate: () => this.progress(),
    seeked: () => {
      this.progress();
      this.scheduleEnd();
    },
    ended: () => this.finish(),
    volumechange: () => {
      const volume = Math.round(this.audio.volume * 100);
      if (volume !== this.state.volume || this.audio.muted !== this.state.muted)
        this.update({ volume, muted: this.audio.muted });
    },
    error: () => {
      const code = this.audio.error?.code;
      if (code && code !== 1) this.fail(code === 3 || code === 4);
    },
  };

  // Serialize reports so a late "playing" can't undo a stop. A blocked or
  // buffering element must not advance the admin's Now streaming clock.
  private report() {
    window.clearTimeout(this.heartbeat);
    if (!this.disposed && this.state.state !== "stopped")
      this.heartbeat = window.setTimeout(() => this.report(), 10000);
    const { format, state, positionMs, signalPath, loading } = this.state;
    if (this.track && format) {
      this.pending = {
        device: this.device,
        trackId: this.track.id,
        positionMs,
        state: loading ? "paused" : state,
        signalPath: signalPath ? overallStatus(signalPath) : "unknown",
        format,
      };
      if (!this.reporting) void this.flushReports();
    }
  }
  private async flushReports() {
    this.reporting = true;
    try {
      while (this.pending) {
        const body = this.pending;
        this.pending = undefined;
        const { command } = await this.api.report(body).catch(() => ({ command: null }));
        if (command === "pause") this.pause();
        if (command === "stop") this.stop();
      }
    } finally {
      this.reporting = false;
    }
  }
}
