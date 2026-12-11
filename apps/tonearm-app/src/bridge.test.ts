import { describe, expect, it } from "vitest";
import {
  appInfo,
  createEngineVisualizer,
  engineSelfTest,
  engineVisualizer,
  inTauri,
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
