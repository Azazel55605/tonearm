import { afterEach, describe, expect, it, vi } from "vitest";
import { createVisualizerHub } from "./hub";
import { readVisualizerSettings, updateVisualizerSettings } from "./settings";
import { simulatedFrame } from "./simulated";
import type { VisualizerFrame, VisualizerKind } from "./types";

afterEach(() => localStorage.clear());

describe("visualizer hub", () => {
  it("opens one subscription with every consumer's kinds and the highest rate", () => {
    const calls: [VisualizerKind[], number][] = [];
    const closes: number[] = [];
    let emit: (f: VisualizerFrame) => void = () => {};
    const hub = createVisualizerHub((kinds, fps, onFrame) => {
      calls.push([kinds, fps]);
      emit = onFrame;
      const n = calls.length;
      return () => closes.push(n);
    });
    const a = vi.fn();
    const b = vi.fn();
    const offA = hub.subscribe(["glow"], 30, a);
    const offB = hub.subscribe(["spectrum"], 60, b);
    expect(calls.at(-1)).toEqual([["glow", "spectrum"], 60]);
    expect(closes).toEqual([1]);
    emit({ available: true, glow: { loudness: 1, bass: 1 } });
    expect(a).toHaveBeenCalledOnce();
    expect(b).toHaveBeenCalledOnce();
    offB();
    expect(calls.at(-1)).toEqual([["glow"], 30]);
    offA();
    expect(closes).toEqual([1, 2, 3]);
  });

  it("doesn't reopen when the set doesn't change", () => {
    const open = vi.fn(() => () => {});
    const hub = createVisualizerHub(open);
    const off1 = hub.subscribe(["glow"], 30, () => {});
    const off2 = hub.subscribe(["glow"], 30, () => {});
    expect(open).toHaveBeenCalledOnce();
    off1();
    off2();
  });
});

describe("visualizer settings", () => {
  it("remembers the mode and each mode's style", () => {
    expect(readVisualizerSettings()).toEqual({
      mode: "spectrum",
      styles: { spectrum: "spectrum-bars", meters: "meters-bars", scope: "scope-waveform" },
    });
    updateVisualizerSettings({ style: "meters-needles" });
    updateVisualizerSettings({ style: "spectrum-curve" });
    updateVisualizerSettings({ mode: "meters" });
    const s = readVisualizerSettings();
    expect(s.mode).toBe("meters");
    expect(s.styles.meters).toBe("meters-needles");
    expect(s.styles.spectrum).toBe("spectrum-curve");
  });

  it("choosing a style also switches to its mode", () => {
    updateVisualizerSettings({ style: "scope-stereo" });
    expect(readVisualizerSettings().mode).toBe("scope");
  });

  it("ignores broken saved values", () => {
    localStorage.setItem("tonearm.visualizer", '{"mode":"lasers","styles":{"spectrum":"x"}}');
    expect(readVisualizerSettings().mode).toBe("spectrum");
    expect(readVisualizerSettings().styles.spectrum).toBe("spectrum-bars");
  });
});

describe("simulated frames", () => {
  it("contain only the asked parts, in range", () => {
    const f = simulatedFrame(1.2, ["spectrum", "glow"]);
    expect(f.spectrum).toHaveLength(64);
    expect(f.meters).toBeUndefined();
    expect(f.glow?.bass).toBeGreaterThanOrEqual(0);
    expect(f.glow?.bass).toBeLessThanOrEqual(1);
  });
});
