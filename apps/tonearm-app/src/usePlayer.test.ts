import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, renderHook } from "@testing-library/react";
import {
  emptyPath,
  initialPlayer,
  reduce,
  useServerReports,
  type PlaybackState,
} from "./usePlayer";
import { player, server, type Track } from "./bridge";

const track = (id: number): Track => ({
  id,
  title: `Track ${id}`,
  artist: { id: 1, name: "Lena Osk" },
  album: { id: 1, name: "Quiet Machinery" },
  albumArtist: { id: 1, name: "Lena Osk" },
  trackNumber: id,
  discNumber: null,
  year: 2024,
  genre: null,
  durationMs: 194_000,
  startMs: 0,
  endMs: null,
  format: {
    codec: "flac",
    sampleRate: 96_000,
    bitDepth: 24,
    channels: 2,
    bitrateKbps: null,
    lossless: true,
  },
  fileSize: 1,
  fileName: `0${id}.flac`,
  artworkId: null,
});

const path = {
  stages: [
    {
      kind: "source",
      status: "bitPerfect",
      summary: "FLAC · 24-bit / 96 kHz",
      input: null,
      output: { sampleRate: 96000, bitDepth: 24, channels: 2, encoding: "pcmInt" },
      properties: [],
      notes: [],
    },
  ],
};

describe("Now streaming", () => {
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  function useReports({ id, state }: { id: number | null; state: PlaybackState }) {
    useServerReports({ ...initialPlayer, current: id === null ? null : track(id), state }, "DAC");
  }

  it.each(["playing", "paused"] as const)(
    "retires a %s stream without reporting device music",
    async (state) => {
      vi.useFakeTimers();
      const report = vi.spyOn(server, "report").mockResolvedValue(null);
      const { rerender } = renderHook(useReports, { initialProps: { id: 8, state } });
      await act(() => vi.advanceTimersByTimeAsync(0));
      expect(report).toHaveBeenCalledWith(expect.objectContaining({ trackId: 8, state }));
      rerender({ id: -8, state });
      await act(() => vi.advanceTimersByTimeAsync(15_000));
      expect(report).toHaveBeenLastCalledWith(null);
      expect(report).toHaveBeenCalledTimes(2);
    },
  );

  it("orders retirement after the in-flight report and ignores its command after the switch", async () => {
    let resolve!: (command: "stop") => void;
    const pending = new Promise<"stop">((done) => {
      resolve = done;
    });
    const command = vi.spyOn(player, "command").mockResolvedValue(undefined);
    const report = vi.spyOn(server, "report").mockResolvedValue(null).mockReturnValueOnce(pending);
    const { rerender } = renderHook(useReports, { initialProps: { id: 9, state: "playing" } });
    await act(async () => {});
    rerender({ id: -2, state: "playing" });
    expect(report).toHaveBeenCalledTimes(1);
    await act(async () => resolve("stop"));
    expect(report).toHaveBeenLastCalledWith(null);
    expect(command).not.toHaveBeenCalled();
    report.mockResolvedValueOnce("pause");
    rerender({ id: 10, state: "playing" });
    await act(async () => {});
    expect(command).toHaveBeenCalledWith("pause");
    rerender({ id: null, state: "stopped" });
    await act(async () => {});
    expect(report).toHaveBeenLastCalledWith(null);
  });
});

describe("player state", () => {
  it("uses Connect metadata only once the engine confirms a queue, including repeats", () => {
    const s = reduce(initialPlayer, {
      type: "event",
      event: { type: "remember", tracks: [track(1), track(2)] },
    });
    expect(s.queue).toEqual([]);
    const q = reduce(s, {
      type: "event",
      event: { type: "queue", ids: ["2", "1", "2"], index: 1 },
    });
    expect(q.queue.map((t) => t.id)).toEqual([2, 1, 2]);
    expect(q.index).toBe(1);
  });
  it("keeps a mobile scrub target through old position ticks until the decoder confirms it", () => {
    let s = reduce(initialPlayer, { type: "seek", ms: 71000, waitForDecoder: true });
    s = reduce(s, { type: "event", event: { type: "position", ms: 5000 } });
    expect(s.seekTargetMs).toBe(71000);
    expect(s.positionMs).toBe(5000);
    s = reduce(s, { type: "event", event: { type: "position", ms: 71000 } });
    expect(s.seekTargetMs).toBeNull();
    expect(s.positionMs).toBe(71000);
    s = reduce(s, { type: "event", event: { type: "buffered", ms: 80000 } });
    expect(s.bufferedMs).toBe(80000);
    s = reduce(s, { type: "event", event: { type: "track", index: 1, id: "2" } });
    expect(s.bufferedMs).toBeNull();
  });
  it("reattaches to the native Android queue after the WebView returns", () => {
    const state = reduce(initialPlayer, {
      type: "snapshot",
      snapshot: {
        queue: [track(1), track(2)],
        index: 1,
        positionMs: 12500,
        state: "playing",
        signalPath: path,
        error: null,
      },
    });
    expect(state.state).toBe("playing");
    expect(state.queue[state.index]?.title).toBe("Track 2");
    expect(state.positionMs).toBe(12500);
    expect(state.signalPath.stages).toHaveLength(1);
    expect(
      reduce(state, { type: "event", event: { type: "queue", ids: ["2"], index: 0 } }).queue,
    ).toEqual([track(2)]);
  });
  it("keeps a background skip notice through Android queue snapshots until dismissed", () => {
    const snapshot = {
      queue: [track(-1)],
      index: 0,
      state: "playing" as const,
      positionMs: 2000,
      signalPath: path,
      error: null,
    };
    const resumed = reduce(initialPlayer, {
      type: "snapshot",
      snapshot: { ...snapshot, skippedOffline: 3 },
    });
    const refreshed = reduce(resumed, {
      type: "snapshot",
      snapshot: { ...snapshot, skippedOffline: 0 },
    });
    expect(refreshed.queue[0]?.id).toBe(-1);
    expect(refreshed.skippedOffline).toBe(3);
    expect(reduce(refreshed, { type: "clearNotice" }).skippedOffline).toBe(0);
  });
  it("follows engine events through a queue", () => {
    let s = reduce(initialPlayer, { type: "load", queue: [track(1), track(2)], index: 0 });
    s = reduce(s, { type: "event", event: { type: "state", state: "playing" } });
    s = reduce(s, { type: "event", event: { type: "signalPath", path } });
    s = reduce(s, { type: "event", event: { type: "position", ms: 1500 } });
    expect(s.state).toBe("playing");
    expect(s.positionMs).toBe(1500);
    expect(s.signalPath.stages).toHaveLength(1);

    // The next track starts from zero, and its Signal Path is awaited afresh.
    s = reduce(s, { type: "event", event: { type: "track", index: 1, id: "2" } });
    expect(s.index).toBe(1);
    expect(s.positionMs).toBe(0);
    expect(s.signalPath).toBe(emptyPath);
  });

  it("keeps engine errors until playback moves on", () => {
    let s = reduce(initialPlayer, {
      type: "event",
      event: { type: "error", index: 0, message: "hw:1,0: Device or resource busy." },
    });
    expect(s.error).toContain("busy");
    s = reduce(s, { type: "event", event: { type: "track", index: 1, id: "2" } });
    expect(s.error).toBeNull();
  });

  it("ignores a malformed Signal Path instead of crashing", () => {
    const s = reduce(initialPlayer, {
      type: "event",
      event: { type: "signalPath", path: { nonsense: true } },
    });
    expect(s.signalPath).toBe(emptyPath);
  });

  it("retains transport, queue and read-ahead during an output change", () => {
    const before = {
      ...initialPlayer,
      queue: [track(1)],
      state: "playing" as const,
      positionMs: 4400,
      bufferedMs: 30000,
    };
    const after = reduce(before, { type: "event", event: { type: "output", id: "usb:12" } });
    expect(after).toEqual({ ...before, signalPath: emptyPath });
  });
});

describe("queue edits", () => {
  it("shows inserted tracks at once and follows the engine's order", () => {
    let s = reduce(initialPlayer, { type: "load", queue: [track(1), track(2)], index: 0 });
    s = reduce(s, { type: "insert", tracks: [track(3)], at: 1 });
    expect(s.queue.map((t) => t.id)).toEqual([1, 3, 2]);
    expect(s.index).toBe(0);
    // The engine moved 3 to the end and removed 2.
    s = reduce(s, { type: "event", event: { type: "queue", ids: ["1", "3"], index: 0 } });
    expect(s.queue.map((t) => t.id)).toEqual([1, 3]);
  });

  it("keeps the current track when inserting before it", () => {
    let s = reduce(initialPlayer, { type: "load", queue: [track(1), track(2)], index: 1 });
    s = reduce(s, { type: "insert", tracks: [track(5)], at: 0 });
    expect(s.queue[s.index]?.id).toBe(2);
  });
});

describe("shuffle and repeat", () => {
  it("restores handoff modes from the Android service when the webview is recreated", () => {
    const s = reduce(initialPlayer, {
      type: "snapshot",
      snapshot: {
        queue: [track(1)],
        index: 0,
        state: "paused",
        positionMs: 2000,
        signalPath: path,
        error: null,
        shuffle: true,
        repeat: "all",
      },
    });
    expect([s.shuffle, s.repeat]).toEqual([true, "all"]);
  });
  it("follow the engine's modes", () => {
    const s = reduce(initialPlayer, {
      type: "event",
      event: { type: "modes", shuffle: true, repeat: "one" },
    });
    expect([s.shuffle, s.repeat]).toEqual([true, "one"]);
  });
});

it("keeps station state while native playback extends the remembered queue", () => {
  const radio = { discovery: 70, continuing: true, pending: false, exhausted: false, error: null };
  let s = reduce(initialPlayer, { type: "event", event: { type: "radio", radio } });
  s = reduce(s, { type: "event", event: { type: "remember", tracks: [track(1), track(2)] } });
  s = reduce(s, { type: "event", event: { type: "queue", ids: ["1", "2"], index: 0 } });
  expect(s.radio).toEqual(radio);
  expect(s.queue.map((t) => t.id)).toEqual([1, 2]);
  s = reduce(s, { type: "event", event: { type: "remember", tracks: [track(3)] } });
  s = reduce(s, { type: "event", event: { type: "queue", ids: ["2"], index: 0 } });
  expect(Object.keys(s.known)).toEqual(["2", "3"]);
  expect(reduce(s, { type: "event", event: { type: "radio", radio: null } }).radio).toBeNull();
});
