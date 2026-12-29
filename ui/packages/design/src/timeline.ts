/** Playback traces: merging samples, and turning them into measurements and events to show. */

/** One entry of a playback trace. It never holds titles, paths, addresses or names. */
export interface PlaybackSample {
  /** Local to one journal. */
  seq: number;
  /** Unix time in milliseconds. */
  atMs: number;
  /** An opaque ID, shared between the journals of an app and its server. */
  session: string;
  metric:
    | "mark"
    | "playing"
    | "paused"
    | "stopped"
    | "track"
    | "positionMs"
    | "bufferedMs"
    | "outputMs"
    | "underruns"
    | "rateHz"
    | "channels"
    | "bits"
    | "route"
    | "error"
    | "readStallMs"
    | "reopened"
    | "retry"
    | "download"
    | "bytesPerSec"
    | "encoderPermille"
    | "driftMs"
    | "disconnected"
    | "reconnected"
    | "restored";
  value: number;
}

/** What a journal keeps. */
export const SAMPLE_LIMIT = 2048;

/** Adds samples by sequence number, dropping duplicates and the oldest above the limit. */
export function mergeSamples(
  kept: readonly PlaybackSample[],
  more: readonly PlaybackSample[],
): PlaybackSample[] {
  const bySeq = new Map(kept.map((s) => [s.seq, s]));
  for (const s of more) bySeq.set(s.seq, s);
  return [...bySeq.values()].sort((a, b) => a.seq - b.seq).slice(-SAMPLE_LIMIT);
}

export interface TimelinePoint {
  atMs: number;
  value: number;
}

export interface TimelineLane {
  id: "headroom" | "position" | "output" | "transfer" | "encoder" | "drift";
  label: string;
  points: TimelinePoint[];
  format: (value: number) => string;
}

const signed = (n: number) => `${n > 0 ? "+" : n < 0 ? "−" : ""}${Math.abs(n)}`;
const clock = (ms: number) => {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};
const rate = (bytes: number) =>
  bytes >= 1e6 ? `${(bytes / 1e6).toFixed(1)} MB/s` : `${Math.round(bytes / 1000)} kB/s`;

const lanes: Pick<TimelineLane, "id" | "label" | "format">[] = [
  { id: "headroom", label: "Buffered ahead", format: (ms) => `${(ms / 1000).toFixed(1)} s` },
  { id: "output", label: "Output queue", format: (ms) => `${ms} ms` },
  { id: "transfer", label: "Transfer rate", format: rate },
  { id: "encoder", label: "Encoder speed", format: (n) => `${(n / 1000).toFixed(2)}×` },
  { id: "drift", label: "Room timing", format: (ms) => `${signed(ms)} ms` },
  { id: "position", label: "Position", format: clock },
];

/** The measurements this route reported. One that is missing is unknown, so it has no lane. */
export function timelineLanes(samples: readonly PlaybackSample[]): TimelineLane[] {
  const points = new Map<TimelineLane["id"], TimelinePoint[]>();
  const add = (id: TimelineLane["id"], atMs: number, value: number) => {
    const list = points.get(id) ?? [];
    list.push({ atMs, value });
    points.set(id, list);
  };
  // Buffered audio and the playhead arrive separately, and both start again with each track.
  const heads = new Map<string, { position?: number; buffered?: number }>();
  for (const { session, metric, value, atMs } of samples) {
    const head = heads.get(session) ?? {};
    heads.set(session, head);
    switch (metric) {
      case "track":
      case "stopped":
        heads.delete(session);
        break;
      case "positionMs":
        head.position = value;
        add("position", atMs, value);
        if (head.buffered !== undefined) add("headroom", atMs, Math.max(0, head.buffered - value));
        break;
      case "bufferedMs":
        head.buffered = value;
        if (head.position !== undefined) add("headroom", atMs, Math.max(0, value - head.position));
        break;
      case "outputMs":
        add("output", atMs, value);
        break;
      case "bytesPerSec":
        add("transfer", atMs, value);
        break;
      case "encoderPermille":
        add("encoder", atMs, value);
        break;
      case "driftMs":
        add("drift", atMs, value);
        break;
    }
  }
  return lanes.flatMap((lane) => {
    const list = points.get(lane.id);
    return list ? [{ ...lane, points: list }] : [];
  });
}

export interface TimelineEvent {
  seq: number;
  atMs: number;
  label: string;
  mark: boolean;
}

const eventLabels: Partial<Record<PlaybackSample["metric"], string>> = {
  mark: "Glitch marked",
  playing: "Playing",
  paused: "Paused",
  stopped: "Stopped",
  track: "Track changed",
  route: "Output changed",
  error: "Playback error",
  retry: "Trying again",
  reopened: "Stream reopened",
  download: "Switched to the download",
  disconnected: "Disconnected",
  reconnected: "Reconnected",
  restored: "Queue restored",
};

/** Everything that happened, oldest first. Repeated states and counters appear once. */
export function timelineEvents(samples: readonly PlaybackSample[]): TimelineEvent[] {
  const events: TimelineEvent[] = [];
  const seen = new Map<string, { state?: string; underruns: number }>();
  let format: { session: string; atMs: number; parts: string[]; event: TimelineEvent } | null =
    null;
  for (const { seq, atMs, session, metric, value } of samples) {
    const add = (label: string) => {
      const event = { seq, atMs, label, mark: metric === "mark" };
      events.push(event);
      return event;
    };
    const last = seen.get(session) ?? { underruns: 0 };
    seen.set(session, last);
    if (metric === "playing" || metric === "paused" || metric === "stopped") {
      // Apps repeat their state with every report.
      if (last.state === metric) continue;
      last.state = metric;
    }
    if (metric === "underruns") {
      // Cumulative, and repeated after a track change.
      if (value > last.underruns) add(`Output ran out of audio, ${value} in total`);
      last.underruns = value;
    } else if (metric === "readStallMs") {
      add(`Waited ${(value / 1000).toFixed(1)} s for audio data`);
    } else if (metric === "rateHz" || metric === "bits" || metric === "channels") {
      // Reported one after the other; shown as one change.
      const part =
        metric === "rateHz"
          ? `${value / 1000} kHz`
          : metric === "bits"
            ? `${value}-bit`
            : `${value} ch`;
      if (format && format.session === session && atMs - format.atMs < 100) {
        format.parts.push(part);
        format.event.label = `Output format ${format.parts.join(" · ")}`;
      } else format = { session, atMs, parts: [part], event: add(`Output format ${part}`) };
    } else {
      const label = eventLabels[metric];
      if (label) add(label);
    }
  }
  return events;
}
