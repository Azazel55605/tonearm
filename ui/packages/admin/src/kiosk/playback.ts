/** Scope of a browser credential: receive one group's current output. */
export interface Now {
  name: string;
  group: string;
  groupId: string;
  generation: number;
  playing: boolean;
  state: "playing" | "stopped" | "paused";
  positionMs: number;
  nowUs: number;
  startUs: number;
  volume: number;
  error: string | null;
  track: null | {
    id: number;
    url: string;
    title: string;
    artist: string;
    album: string;
    cover: boolean;
    durationMs: number;
  };
}

export interface Session {
  token: string;
  name: string;
}

export async function pair(code: string, name: string): Promise<Session> {
  const response = await fetch("/api/v1/sendspin/pair", {
    method: "POST",
    credentials: "omit",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ code, name }),
  });
  const result = await response.json();
  if (!response.ok) throw new Error(result.error?.message ?? "Couldn’t pair this browser.");
  return { token: result.token, name };
}

export interface TimeSample {
  client_transmitted: number;
  server_received: number;
  server_transmitted: number;
}

// Estimate a clock mapping from the least congested round trip. Age out
// old samples so the mapping keeps following drift between the two clocks.
export class Clock {
  private samples: { delay: number; offset: number }[] = [];
  offset: number | undefined;
  sample(t: TimeSample, received: number) {
    const out = t.server_received - t.client_transmitted;
    const back = received - t.server_transmitted;
    const delay = out + back;
    if (delay < 0 || delay > 500_000) return;
    this.samples.push({ delay, offset: (out - back) / 2 });
    if (this.samples.length > 10) this.samples.shift();
    this.offset = this.samples.reduce((a, b) => (a.delay < b.delay ? a : b)).offset;
  }
}

export function chunk(data: ArrayBuffer) {
  const view = new DataView(data);
  if (data.byteLength < 17 || (data.byteLength - 13) % 4 !== 0 || view.getUint8(0) !== 4)
    return null;
  const stamp = Number(view.getBigInt64(1));
  const frames = (data.byteLength - 13) / 4;
  return { view, stamp, frames };
}

const micros = () => Math.round(performance.now() * 1000);

class Output {
  private nextTime = 0;
  private nextStamp = 0;
  private playing = new Set<AudioBufferSourceNode>();
  private gain: GainNode;
  readonly analyser: AnalyserNode;

  constructor(readonly ctx: AudioContext) {
    this.gain = ctx.createGain();
    this.analyser = ctx.createAnalyser();
    this.analyser.fftSize = 4096;
    this.gain.connect(this.analyser).connect(ctx.destination);
  }
  level(value: number) {
    this.gain.gain.setTargetAtTime(value / 100, this.ctx.currentTime, 0.008);
  }
  clear() {
    for (const source of this.playing) source.stop();
    this.playing.clear();
    this.nextTime = 0;
    this.nextStamp = 0;
  }
  write(data: ArrayBuffer, now: number) {
    const pcm = chunk(data);
    if (!pcm || this.ctx.state !== "running") return;
    const ctx = this.ctx;
    const latency = (ctx.outputLatency || 0) + (ctx.baseLatency || 0);
    const target = ctx.currentTime + (pcm.stamp - now) / 1e6 - latency;
    const duration = pcm.frames / 48000;
    if (target + duration <= ctx.currentTime || target > ctx.currentTime + 4) return;

    // Consecutive blocks meet at sample boundaries even when the JS event
    // loop wakes up in bursts. Correct small clock drift gradually.
    const delta = target - this.nextTime;
    const joined = Math.abs(delta) < 0.04 && Math.abs(pcm.stamp - this.nextStamp) < 2;
    const start = joined ? this.nextTime : target;
    const rate = joined ? 1 - Math.max(-0.003, Math.min(0.003, delta * 0.2)) : 1;
    const buffer = ctx.createBuffer(2, pcm.frames, 48000);
    for (let channel = 0; channel < 2; channel++) {
      const samples = buffer.getChannelData(channel);
      for (let i = 0; i < pcm.frames; i++)
        samples[i] = pcm.view.getInt16(13 + i * 4 + 2 * channel, true) / 32768;
    }
    const source = ctx.createBufferSource();
    source.buffer = buffer;
    source.playbackRate.value = rate;
    source.connect(this.gain);
    source.onended = () => this.playing.delete(source);
    this.playing.add(source);
    source.start(Math.max(ctx.currentTime, start), Math.max(0, ctx.currentTime - start) * rate);
    this.nextTime = start + duration / rate;
    this.nextStamp = pcm.stamp + duration * 1e6;
  }
}

export type Status =
  "Connecting" | "Connected" | "Reconnecting" | "Resume audio" | "Unsupported file";

/** Created only in a user gesture, including after a page reload. */
export class Receiver {
  private socket?: WebSocket;
  private last = 0;
  private timer = 0;
  private retry = 0;
  private stopped = false;
  private output?: Output;
  private audio?: HTMLAudioElement;
  private clock = new Clock();
  private fallbackStart = 0;
  private current: Now | undefined;
  private pending: ArrayBuffer[] = [];

  constructor(
    private readonly token: string,
    private readonly status: (s: Status) => void,
    private readonly onState: (s: Now | null) => void,
    private readonly revoked: () => void,
    private readonly replaced: () => void,
  ) {}

  get analyser() {
    return this.output?.analyser;
  }
  start(basic: boolean) {
    if (!basic && typeof AudioContext !== "undefined") {
      try {
        this.output = new Output(new AudioContext({ latencyHint: "interactive" }));
        this.output.ctx.onstatechange = () => {
          if (this.output?.ctx.state === "suspended") this.status("Resume audio");
        };
        this.resume();
      } catch {
        this.audio = new Audio();
      }
    } else this.audio = new Audio();
    this.open();
  }
  resume() {
    if (this.output)
      void this.output.ctx.resume().then(
        () => {
          if (this.current) this.status("Connected");
        },
        () => this.status("Resume audio"),
      );
    if (this.audio && this.current?.playing) this.playFile(this.audio);
  }
  private playFile(audio: HTMLAudioElement) {
    void audio.play().then(
      () => this.status("Connected"),
      (err) => {
        if (err.name !== "AbortError")
          this.status(err.name === "NotAllowedError" ? "Resume audio" : "Unsupported file");
      },
    );
  }
  private syncFile(audio: HTMLAudioElement, state: Now) {
    window.clearTimeout(this.fallbackStart);
    const track = state.track;
    if (!track || !state.playing) {
      audio.pause();
      return;
    }
    const src = track.url + "/audio";
    if (audio.getAttribute("src") !== src) audio.src = src;
    audio.volume = state.volume / 100;
    audio.muted = state.volume === 0;
    const position = state.positionMs / 1000;
    if (Math.abs(audio.currentTime - position) > 0.35 || audio.paused) audio.currentTime = position;
    if (audio.paused)
      this.fallbackStart = window.setTimeout(
        () => this.playFile(audio),
        Math.max(0, (state.startUs - state.nowUs) / 1000),
      );
  }
  private open() {
    this.status(this.retry ? "Reconnecting" : "Connecting");
    const url = new URL("/api/v1/sendspin/browser", location.href);
    url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(url);
    this.socket = socket;
    this.clock = new Clock();
    socket.binaryType = "arraybuffer";
    this.last = micros();
    const ping = () => {
      if (socket.readyState === WebSocket.OPEN)
        socket.send(
          JSON.stringify({ type: "client/time", payload: { client_transmitted: micros() } }),
        );
      if (micros() - this.last > 12_000_000) socket.close();
    };
    this.timer = window.setInterval(ping, 2000);
    socket.onopen = () => {
      socket.send(JSON.stringify({ token: this.token, fallback: !!this.audio }));
      ping();
    };
    socket.onmessage = ({ data }) => {
      this.last = micros();
      if (data instanceof ArrayBuffer) {
        if (this.clock.offset === undefined) {
          if (this.pending.length < 100) this.pending.push(data);
        } else this.output?.write(data, this.last + this.clock.offset);
        return;
      }
      const { type, payload } = JSON.parse(data);
      if (type === "replaced") {
        this.close();
        this.replaced();
      } else if (type === "denied") {
        this.close();
        this.revoked();
      } else if (type === "server/time") {
        this.clock.sample(payload, this.last);
        if (this.clock.offset !== undefined) {
          for (const block of this.pending)
            this.output?.write(block, this.last + this.clock.offset);
          this.pending = [];
        }
      } else if (type === "tonearm/state") {
        if (!this.current) {
          this.retry = 0;
          this.status("Connected");
        }
        this.current = payload;
        this.onState(payload);
        this.output?.level(payload.volume);
        if (this.audio) this.syncFile(this.audio, payload);
      } else if (type === "stream/clear") this.clear();
    };
    socket.onclose = () => {
      this.clear();
      window.clearInterval(this.timer);
      if (this.stopped) return;
      this.current = undefined;
      this.status("Reconnecting");
      this.onState(null);
      this.timer = window.setTimeout(() => this.open(), Math.min(10000, 500 * 2 ** this.retry++));
    };
  }
  private clear() {
    window.clearTimeout(this.fallbackStart);
    this.output?.clear();
    this.audio?.pause();
    this.pending = [];
  }
  close() {
    if (this.stopped) return;
    this.stopped = true;
    window.clearTimeout(this.timer);
    this.socket?.close();
    this.clear();
    if (this.output) void this.output.ctx.close();
    this.audio?.removeAttribute("src");
  }
}
