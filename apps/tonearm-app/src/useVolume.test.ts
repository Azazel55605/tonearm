import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { volume as desktop } from "./bridge";
import type { CastRoute } from "./useCastPlayer";
import { useVolume } from "./useVolume";

vi.mock("./bridge", () => ({
  inTauri: () => true,
  volume: { get: vi.fn(), set: vi.fn(), listen: vi.fn() },
}));

const speaker = { id: "sonos:1", protocol: "sonos", name: "Kitchen", address: "" };
const shared = { kind: "shared", id: 1, device: speaker };

function receiver(change: Partial<CastRoute> = {}) {
  return {
    target: shared,
    busy: false,
    volume: 30,
    muted: false,
    volumeIsGroup: false,
    setVolume: vi.fn(),
    adjustVolume: vi.fn(),
    setMuted: vi.fn(),
    ...change,
  } as unknown as CastRoute;
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.mocked(desktop.get).mockResolvedValue({ level: 80, muted: false });
  vi.mocked(desktop.set).mockImplementation((change) =>
    Promise.resolve({ level: 80, muted: false, ...change }),
  );
  vi.mocked(desktop.listen).mockResolvedValue(() => undefined);
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.clearAllMocks();
});

describe("useVolume", () => {
  it("sends a receiver one absolute level after the slider settles", () => {
    const route = receiver();
    const { result } = renderHook(() => useVolume(route, false, "Speakers"));
    act(() => {
      result.current?.onLevel(40);
      result.current?.onLevel(44);
    });
    expect(result.current?.level).toBe(44);
    expect(route.setVolume).not.toHaveBeenCalled();
    act(() => void vi.advanceTimersByTime(200));
    expect(route.setVolume).toHaveBeenCalledTimes(1);
    expect(route.setVolume).toHaveBeenCalledWith(44);
  });

  it("names a Sonos group and unmutes on a deliberate drag", () => {
    const route = receiver({ volumeIsGroup: true, muted: true });
    const { result } = renderHook(() => useVolume(route, false, "Speakers"));
    expect(result.current?.label).toBe("Group volume");
    act(() => result.current?.onLevel(10));
    expect(result.current?.muted).toBe(false);
    act(() => void vi.advanceTimersByTime(200));
    expect(route.setMuted).toHaveBeenCalledWith(false);
  });

  it("never falls back to the local player for a receiver without a level", () => {
    const route = receiver({ volume: null });
    const { result } = renderHook(() => useVolume(route, true, "Speakers"));
    expect(result.current).toBeNull();
  });

  it("leaves a Connect player's level to that device", () => {
    const route = receiver({ target: { kind: "connect", id: "x", device: speaker } } as never);
    const { result } = renderHook(() => useVolume(route, true, "Speakers"));
    expect(result.current).toBeNull();
  });

  it("exposes the Sendspin group level while leaving native Connect levels alone", () => {
    const group = (id: string) =>
      receiver({
        target: { kind: "connect", id, device: { id, name: "Study" } },
        volumeIsGroup: true,
      });
    const { result, rerender } = renderHook((id) => useVolume(group(id), false, "Phone"), {
      initialProps: "spin-" + "a".repeat(38),
    });
    expect(result.current).toBeNull();
    rerender("spin-" + "a".repeat(43));
    expect(result.current?.label).toBe("Group volume");
    expect(result.current?.level).toBe(30);
  });

  it("offers a browser tab fader only while it reports a controllable level", () => {
    const id = "web-" + "a".repeat(38) + "-";
    const route = (volume: number | null) =>
      receiver({ target: { kind: "connect", id, device: { id, name: "Web" } }, volume });
    const { result, rerender } = renderHook(
      (level: number | null) => useVolume(route(level), false, "Phone"),
      { initialProps: 32 as number | null },
    );
    expect(result.current?.level).toBe(32);
    rerender(null);
    expect(result.current).toBeNull();
  });

  it("drops a dragged level when the output changes", () => {
    let route = receiver();
    const { result, rerender } = renderHook(() => useVolume(route, false, "Speakers"));
    act(() => result.current?.onLevel(90));
    route = receiver({ target: { ...shared, id: 2 } as never, volume: 12 });
    rerender();
    expect(result.current?.level).toBe(12);
  });

  it("previews the desktop level once at a time and saves the last one", async () => {
    const route = { target: null } as unknown as CastRoute;
    const { result } = renderHook(() => useVolume(route, true, "USB DAC"));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(result.current?.level).toBe(80);
    act(() => {
      result.current?.onLevel(60);
      result.current?.onLevel(50);
      result.current?.onLevel(40);
    });
    // The first preview is in flight; 50 was replaced by 40 while it waited.
    expect(vi.mocked(desktop.set).mock.calls).toEqual([[{ level: 60 }, false]]);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(vi.mocked(desktop.set).mock.calls[1]).toEqual([{ level: 40 }, false]);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(vi.mocked(desktop.set).mock.calls.at(-1)).toEqual([{ level: 40 }]);
    expect(result.current?.level).toBe(40);
  });

  it("has no control for local Android playback", () => {
    const route = { target: null } as unknown as CastRoute;
    const { result } = renderHook(() => useVolume(route, false, "Phone"));
    expect(result.current).toBeNull();
    expect(desktop.get).not.toHaveBeenCalled();
  });
});
