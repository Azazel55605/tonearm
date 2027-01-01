import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Visualizer, meterReadout } from "./Visualizer";
import { readVisualizerSettings, setAuroraEnabled, setTemporaryStyle } from "./settings";
import { nextOffset } from "./temporary";
import type { VisualizerFrame, VisualizerKind, VisualizerSource } from "./types";

function fakeSource() {
  type Sub = { kinds: VisualizerKind[]; fps: number; onFrame: (f: VisualizerFrame) => void };
  const subs: Sub[] = [];
  // Looks for surround run beside every style.
  const probes: Sub[] = [];
  const source: VisualizerSource = {
    subscribe(kinds, fps, onFrame) {
      const s = { kinds, fps, onFrame };
      const list = kinds[0] === "spatial" ? probes : subs;
      list.push(s);
      return () => void list.splice(list.indexOf(s), 1);
    },
  };
  return { source, subs, probes };
}

beforeEach(() => {
  const gradient = { addColorStop() {} };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
    () =>
      new Proxy(
        {},
        {
          get: (_, p) => (p === "createLinearGradient" ? () => gradient : () => {}),
          set: () => true,
        },
      ) as never,
  );
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
  localStorage.clear();
  setTemporaryStyle(null);
});

const radio = (name: string) => screen.getByRole<HTMLInputElement>("radio", { name });

describe("Visualizer", () => {
  it("subscribes to the current style's data only", () => {
    const { source, subs } = fakeSource();
    render(<Visualizer source={source} pickers="inline" />);
    expect(subs).toHaveLength(1);
    expect(subs[0]?.kinds).toEqual(["spectrum"]);
    expect(subs[0]?.fps).toBe(60);
  });

  it("uses undecayed bands for the spectrogram", async () => {
    const { source, subs } = fakeSource();
    render(<Visualizer source={source} pickers="inline" />);
    await userEvent.setup().click(radio("Spectrogram"));
    expect(subs[0]?.kinds).toEqual(["spectrogram"]);
    expect(screen.getByText("20 kHz")).toBeTruthy();
  });

  it("switches mode and remembers each mode's style with the inline pickers", async () => {
    const { source, subs } = fakeSource();
    const user = userEvent.setup();
    render(<Visualizer source={source} pickers="inline" />);
    await user.click(radio("Meters"));
    await user.click(radio("Needles"));
    expect(subs[0]?.kinds).toEqual(["meters"]);
    await user.click(radio("Spectrum"));
    expect(radio("Bars").checked).toBe(true);
    await user.click(radio("Meters"));
    expect(radio("Needles").checked).toBe(true);
  });

  it("offers all seven styles in one menu on phones", async () => {
    const { source, subs } = fakeSource();
    const user = userEvent.setup();
    render(<Visualizer source={source} pickers="menu" />);
    await user.click(screen.getByRole("button", { name: "Visualizer style: Spectrum, Bars" }));
    expect(screen.getAllByRole("menuitemradio")).toHaveLength(8);
    await user.click(screen.getByRole("menuitemradio", { name: "Stereo field" }));
    expect(subs[0]?.kinds).toEqual(["stereo"]);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("explains when it's unavailable", () => {
    render(<Visualizer source={null} pickers="inline" />);
    expect(screen.getByText("Not available while casting")).toBeTruthy();
  });

  it("stops while inactive", () => {
    const { source, subs } = fakeSource();
    const { rerender } = render(<Visualizer source={source} pickers="menu" active={false} />);
    expect(subs).toHaveLength(0);
    rerender(<Visualizer source={source} pickers="menu" active />);
    expect(subs).toHaveLength(1);
  });

  it("slows to four frames a second with reduced motion", () => {
    vi.stubGlobal(
      "matchMedia",
      (q: string) =>
        ({
          matches: q.includes("reduced-motion"),
          addEventListener() {},
          removeEventListener() {},
        }) as unknown as MediaQueryList,
    );
    let tick: FrameRequestCallback = () => {};
    vi.spyOn(performance, "now").mockReturnValue(0);
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
      tick = cb;
      return 1;
    });
    const { source, subs } = fakeSource();
    render(<Visualizer source={source} pickers="inline" fps={60} />);
    expect(subs[0]?.fps).toBe(4);
    const canvas = screen.getByTestId<HTMLCanvasElement>("visualizer-canvas");
    Object.defineProperties(canvas, { clientWidth: { value: 120 }, clientHeight: { value: 60 } });
    const width = canvas.width;
    act(() => tick(249));
    expect(canvas.width).toBe(width);
    act(() => tick(250));
    expect(canvas.width).toBe(Math.round(120 * (window.devicePixelRatio || 1)));
  });

  it("gives the meters a text readout", () => {
    vi.useFakeTimers();
    const { source, subs } = fakeSource();
    localStorage.setItem("tonearm.visualizer", JSON.stringify({ mode: "meters" }));
    render(<Visualizer source={source} pickers="inline" />);
    act(() =>
      subs[0]?.onFrame({
        available: true,
        meters: {
          rms: [-20, -20],
          peak: [-6.2, -5.9],
          peakHold: [-6, -5],
          truePeak: -0.4,
          vu: [-20, -20],
          clips: 0,
        },
      }),
    );
    act(() => void vi.advanceTimersByTime(600));
    expect(screen.getByText("L −6.2 dB, R −5.9 dB, true peak −0.4 dB")).toBeTruthy();
  });

  it("formats silence as minus infinity", () => {
    expect(meterReadout(undefined)).toBe("No signal");
    expect(
      meterReadout({
        rms: [-120, -120],
        peak: [-120, -120],
        peakHold: [-120, -120],
        truePeak: -120,
        vu: [-120, -120],
        clips: 0,
      }),
    ).toBe("L −∞ dB, R −∞ dB, true peak −∞ dB");
  });

  it("swipes to the next style on phones", () => {
    const { source, subs } = fakeSource();
    render(<Visualizer source={source} pickers="menu" />);
    const stage = screen.getByTestId("visualizer-canvas").parentElement as HTMLElement;
    Object.defineProperty(stage, "clientWidth", { value: 300 });
    const pos = (x: number) => ({
      pointerId: 7,
      isPrimary: true,
      pointerType: "touch",
      button: 0,
      clientX: x,
      clientY: 40,
    });
    fireEvent.pointerDown(stage, pos(260));
    fireEvent.pointerMove(stage, pos(110));
    fireEvent.pointerUp(stage, pos(110));
    expect(screen.getByRole("button", { name: "Visualizer style: Spectrum, Curve" })).toBeTruthy();
    expect(subs[0]?.kinds).toEqual(["spectrum"]);
  });
});

describe("temporary styles", () => {
  const clock = { positionMs: 1000, durationMs: 200_000, playing: false };
  const surround: VisualizerFrame = {
    available: true,
    spatial: {
      layout: "5.1",
      speakers: ["FL", "FR", "FC", "LFE", "BL", "BR"],
      rms: Array<number>(6).fill(-20),
      peak: Array<number>(6).fill(-9),
    },
  };

  it("plays a record without audio data and keeps the saved style", async () => {
    const { source, subs } = fakeSource();
    const user = userEvent.setup();
    render(<Visualizer source={source} pickers="inline" clock={clock} />);
    await user.click(radio("Vinyl"));
    expect(screen.getByTestId("vinyl-canvas")).toBeTruthy();
    expect(subs).toHaveLength(0);
    expect(readVisualizerSettings()).toMatchObject({
      mode: "spectrum",
      styles: { spectrum: "spectrum-bars" },
    });
    await user.click(radio("Spectrum"));
    expect(screen.queryByTestId("vinyl-canvas")).toBeNull();
    expect(radio("Bars").checked).toBe(true);
  });

  it("offers the record while casting", async () => {
    render(<Visualizer source={null} pickers="menu" clock={clock} />);
    await userEvent.setup().click(screen.getByRole("button", { name: "Show a record instead" }));
    expect(screen.getByTestId("vinyl-canvas")).toBeTruthy();
  });

  it("offers speakers only while they're measured, then goes back", async () => {
    const { source, subs, probes } = fakeSource();
    render(<Visualizer source={source} pickers="inline" />);
    expect(screen.queryByRole("radio", { name: "Spatial" })).toBeNull();
    act(() => probes[0]?.onFrame(surround));
    await userEvent.setup().click(radio("Spatial"));
    expect(subs).toHaveLength(0);
    expect(probes).toHaveLength(1);
    expect(probes[0]?.fps).toBe(30);
    expect(screen.getByText(/Tonearm output · 5.1/)).toBeTruthy();
    act(() => probes[0]?.onFrame(surround));
    act(() => probes[0]?.onFrame({ available: true }));
    expect(screen.queryByRole("radio", { name: "Spatial" })).toBeNull();
    expect(subs[0]?.kinds).toEqual(["spectrum"]);
    // It doesn't come back by itself when surround does.
    act(() => probes[0]?.onFrame(surround));
    expect(radio("Spatial").checked).toBe(false);
  });

  it("lists Aurora only once it's turned on, and leaves it without WebGL", async () => {
    const { source, probes } = fakeSource();
    const { unmount } = render(<Visualizer source={source} pickers="inline" />);
    expect(screen.queryByRole("radio", { name: "Aurora" })).toBeNull();
    act(() => setAuroraEnabled(true));
    vi.mocked(HTMLCanvasElement.prototype.getContext).mockReturnValue(null);
    await userEvent.setup().click(radio("Aurora"));
    expect(radio("Aurora").checked).toBe(false);
    expect(radio("Spectrum").checked).toBe(true);
    unmount();
    expect(probes).toHaveLength(0);
  });

  it("eases towards late reports and jumps on a seek", () => {
    const offset = nextOffset(null, 5000, 1000);
    expect(offset).toBe(4000);
    expect(nextOffset(offset, 5200, 1300)).toBeCloseTo(3985);
    expect(nextOffset(offset, 60_000, 1300)).toBe(58_700);
  });
});
