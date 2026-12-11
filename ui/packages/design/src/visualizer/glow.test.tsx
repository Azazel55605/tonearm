import { useRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, render, screen } from "@testing-library/react";
import { initializeMaterials } from "../materials";
import { restingGlow, shapeGlow, useReactiveGlow } from "./glow";
import type { VisualizerFrame, VisualizerSource } from "./types";

const run = (
  level: "subtle" | "lively",
  inputs: { loudness: number; bass: number }[],
  dt = 1 / 60,
) => {
  const mem = { env: 0.6, bass: 0, soft: 0 };
  return inputs.map((i) => shapeGlow(level, mem, i, dt));
};

describe("glow shaping", () => {
  it("rests at the normal glow with no music", () => {
    for (const level of ["lively", "subtle"] as const) {
      const [s] = run(level, [{ loudness: 0, bass: 0 }], 10);
      expect(s?.scale ?? NaN).toBeCloseTo(restingGlow.scale, 2);
      expect(s?.opacity ?? NaN).toBeCloseTo(restingGlow.opacity, 2);
    }
  });

  it("pulses harder on a kick when lively", () => {
    const kick = [{ loudness: 0.7, bass: 1 }];
    const [lively] = run("lively", kick);
    const [subtle] = run("subtle", kick);
    expect((lively?.scale ?? NaN) - 1).toBeGreaterThan(2 * ((subtle?.scale ?? NaN) - 1));
  });

  it("falls off gently after a kick when subtle", () => {
    const frames = [
      { loudness: 0.7, bass: 1 },
      ...Array<{ loudness: number; bass: number }>(15).fill({ loudness: 0.7, bass: 0 }),
    ];
    const share = (xs: { scale: number }[]) =>
      ((xs[15]?.scale ?? NaN) - 1) / Math.max(...xs.map((x) => x.scale - 1));
    expect(share(run("subtle", frames))).toBeGreaterThan(share(run("lively", frames)));
  });

  it("speeds up the colour drift only when lively", () => {
    const loud = Array<{ loudness: number; bass: number }>(60).fill({ loudness: 1, bass: 0.2 });
    expect(run("lively", loud).at(-1)?.drift).toBeGreaterThan(1.5);
    expect(run("subtle", loud).at(-1)?.drift).toBe(1);
  });
});

describe("reactive glow on the page", () => {
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    localStorage.clear();
    initializeMaterials();
  });

  it("moves only the glow element, on its own layer, and leaves no styles behind", () => {
    vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame", "performance"] });
    localStorage.setItem("tonearm.materials", JSON.stringify({ glow: "lively" }));
    initializeMaterials();
    let emit: (f: VisualizerFrame) => void = () => {};
    const source: VisualizerSource = {
      subscribe: (_kinds, _fps, onFrame) => {
        emit = onFrame;
        return () => {};
      },
    };
    function Host() {
      const ref = useRef<HTMLDivElement>(null);
      useReactiveGlow(ref, source);
      return (
        <div ref={ref} data-testid="root">
          <img className="ta-artwork__glow" alt="" data-testid="glow" />
        </div>
      );
    }
    const { unmount } = render(<Host />);
    const root = screen.getByTestId("root");
    const glow = screen.getByTestId("glow");
    act(() => emit({ available: true, glow: { loudness: 0.8, bass: 1 } }));
    act(() => void vi.advanceTimersByTime(50));
    expect(glow.style.transform).toMatch(/^scale\(1\.\d+\)$/);
    expect(Number(glow.style.opacity)).toBeGreaterThan(0.55);
    expect(glow.style.willChange).toBe("transform, opacity");
    // Nothing that every element inside the view would inherit.
    expect(root.getAttribute("style") ?? "").toBe("");
    unmount();
    expect(glow.getAttribute("style") ?? "").toBe("");
  });
});
