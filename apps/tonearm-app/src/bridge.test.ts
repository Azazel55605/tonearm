import { describe, expect, it } from "vitest";
import {
  appInfo,
  createEngineVisualizer,
  engineSelfTest,
  engineVisualizer,
  inTauri,
  queueTracks,
} from "./bridge";

describe("bridge outside Tauri", () => {
  it("reports no backend instead of failing", async () => {
    expect(inTauri()).toBe(false);
    expect(await appInfo()).toBeNull();
    expect(await engineSelfTest()).toBeNull();
  });
});

describe("engine visualizer", () => {
  it("is absent outside Tauri", () => {
    expect(engineVisualizer).toBeUndefined();
  });

  it("streams frames over a channel and stops the same subscription", async () => {
    const calls: [string, Record<string, unknown>][] = [];
    const call = ((cmd: string, args: Record<string, unknown>) => {
      calls.push([cmd, args]);
      return Promise.resolve(cmd === "visualizer_subscribe" ? 7 : undefined);
    }) as never;
    class FakeChannel {
      onmessage: (message: unknown) => void = () => {};
    }
    const source = createEngineVisualizer(call, FakeChannel as never);
    const frames: unknown[] = [];
    const off = source.subscribe(["spectrum"], 60, (f) => frames.push(f));
    const [command, args] = calls[0] ?? ["", {}];
    expect(command).toBe("visualizer_subscribe");
    expect(args).toMatchObject({ kinds: ["spectrum"], fps: 60 });
    (args.channel as FakeChannel).onmessage({ available: true, spectrum: [] });
    expect(frames).toHaveLength(1);
    off();
    await new Promise((r) => setTimeout(r, 0));
    expect(calls[1]).toEqual(["visualizer_stop", { id: 7 }]);
    const laterFrames: unknown[] = [];
    const stopNext = source.subscribe(["meters"], 30, (f) => laterFrames.push(f));
    (args.channel as FakeChannel).onmessage({ available: true, spectrum: [] });
    expect(laterFrames).toEqual([]);
    stopNext();
  });
});

describe("queue payloads", () => {
  it("preserves levels in compact desktop queues and media session queues", () => {
    const levels = {
      loudness: { trackLufs: -12, trackPeakDb: -1, albumLufs: -15, albumPeakDb: -0.5 },
      replayGain: { trackGain: -6, trackPeak: 0.9, albumGain: -3, albumPeak: 1 },
    };
    for (const full of [false, true]) {
      expect(queueTracks([{ id: 1, album: { id: 2 }, ...levels } as never], full)[0]).toMatchObject(
        levels,
      );
    }
  });

  it("send each track's album, so one album never crossfades", () => {
    const track = {
      id: 1,
      fileName: "a.flac",
      startMs: 0,
      endMs: null,
      album: { id: 7, name: "A" },
    };
    expect(queueTracks([track as never], false)).toEqual([
      { id: 1, fileName: "a.flac", startMs: 0, endMs: null, albumId: 7 },
    ]);
    expect(queueTracks([track as never], true)[0]).toMatchObject({ albumId: 7, album: { id: 7 } });
  });
});
