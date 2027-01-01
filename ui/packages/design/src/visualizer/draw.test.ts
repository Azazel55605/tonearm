import { describe, expect, it } from "vitest";
import { dbToUnit, draw, meterScale, newDrawState, type DrawColors, visibleArt } from "./draw";
import { simulatedFrame } from "./simulated";
import { VISUALIZER_STYLES } from "./types";

/** Records every call and property write; enough of a 2D context for the renderers. */
function recorder() {
  const calls: string[] = [];
  const gradient = { addColorStop: () => {} };
  const g = new Proxy({} as Record<string, unknown>, {
    get: (_, p: string) =>
      p === "createLinearGradient" || p === "createRadialGradient"
        ? () => gradient
        : p === "measureText"
          ? () => ({ width: 10 })
          : (...a: unknown[]) => {
              calls.push(`${p}(${a.length})`);
            },
    set: (_, p: string) => {
      calls.push(`set ${p}`);
      return true;
    },
  });
  return { g: g as unknown as CanvasRenderingContext2D, calls };
}

const colors: DrawColors = {
  art: "rgb(236 150 98)",
  text: "rgb(240 235 228)",
  muted: "rgb(186 178 168)",
  line: "rgb(255 246 236 / 0.08)",
  mono: "monospace",
};

describe("renderers", () => {
  it.each(VISUALIZER_STYLES.map((s) => s.id))("%s draws a frame", (style) => {
    const { g, calls } = recorder();
    const frame = simulatedFrame(0.5, ["spectrum", "spectrogram", "meters", "scope", "stereo"]);
    draw(style, g, 300, 150, frame, colors, newDrawState(), 1 / 60);
    expect(calls.some((c) => c.startsWith("fill") || c.startsWith("stroke"))).toBe(true);
  });

  it("draws the resting state when a part is missing", () => {
    const { g } = recorder();
    for (const s of VISUALIZER_STYLES)
      expect(() =>
        draw(s.id, g, 300, 150, { available: true }, colors, newDrawState(), 1 / 60),
      ).not.toThrow();
  });

  it("lets bar peak marks fall slowly", () => {
    const { g } = recorder();
    const state = newDrawState();
    const loud = { available: true, spectrum: Array<number>(64).fill(0) };
    const quiet = { available: true, spectrum: Array<number>(64).fill(-90) };
    draw("spectrum-bars", g, 300, 150, loud, colors, state, 1 / 60);
    draw("spectrum-bars", g, 300, 150, quiet, colors, state, 1 / 60);
    expect(state.peaks[0]).toBeGreaterThan(0.95);
    expect(state.peaks[0]).toBeLessThan(1);
  });

  it("keeps Clip lit for a moment after clipping", () => {
    const { g } = recorder();
    const state = newDrawState();
    const meters = (clips: number) => ({
      available: true,
      meters: {
        rms: [-10, -10] as [number, number],
        peak: [0, 0] as [number, number],
        peakHold: [0, 0] as [number, number],
        truePeak: 0.4,
        vu: [-10, -10] as [number, number],
        clips,
      },
    });
    draw("meters-bars", g, 300, 150, meters(3), colors, state, 1 / 60);
    draw("meters-bars", g, 300, 150, meters(0), colors, state, 0.5);
    expect(state.clipLit).toBeGreaterThan(0);
    draw("meters-bars", g, 300, 150, meters(0), colors, state, 2);
    expect(state.clipLit).toBe(0);
  });

  it.each(VISUALIZER_STYLES.map((s) => s.id))(
    "%s draws no shadow glow in low-power mode",
    (style) => {
      const { g, calls } = recorder();
      const frame = simulatedFrame(0.5, ["spectrum", "spectrogram", "meters", "scope", "stereo"]);
      draw(style, g, 300, 150, frame, colors, newDrawState(true), 1 / 60);
      expect(calls).not.toContain("set shadowColor");
    },
  );

  it("fills segments in a few batches rather than one call per cell", () => {
    const { g, calls } = recorder();
    const frame = simulatedFrame(0.5, ["spectrum"]);
    draw("spectrum-segments", g, 300, 150, frame, colors, newDrawState(), 1 / 60);
    // Unlit cells, peak marks and one batch per lit level, out of hundreds of cells.
    expect(calls.filter((c) => c.startsWith("fill")).length).toBeLessThanOrEqual(2 + 24);
  });

  it("maps decibels onto the scales", () => {
    expect(dbToUnit(-90, -90)).toBe(0);
    expect(dbToUnit(0, -90)).toBe(1);
    expect(meterScale(-120)).toBe(0);
    expect(meterScale(0)).toBe(1);
    expect(meterScale(-20)).toBeCloseTo(0.5, 5);
  });
});

describe("visibleArt", () => {
  const cream = "#e8e0cf";
  const black = "#151412";
  it("keeps colours that already show on the page", () => {
    expect(visibleArt("#e8734a", black, "#f2ede4")).toBe("#e8734a");
  });
  it("darkens a pale cover on the light theme and lifts a dark one on the dark theme", () => {
    expect(visibleArt("#ffffff", cream, "#1f1a14")).toMatch(/^rgb\((\d{1,2}|1[0-4]\d), /);
    expect(visibleArt("rgb(10, 10, 12)", black, "#f2ede4")).toMatch(/^rgb\((9\d|1\d\d), /);
  });
  it("leaves colours it can't read alone", () => {
    expect(visibleArt("gray", black, "white")).toBe("gray");
  });
});
