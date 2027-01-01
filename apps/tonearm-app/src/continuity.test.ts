import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { player, type Track } from "./bridge";
import { usePlayer, useResume } from "./usePlayer";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  localStorage.clear();
});

function startup(android = false) {
  localStorage.setItem("old", JSON.stringify({ tracks: [{ id: 8 }], index: 0, positionMs: 2000 }));
  vi.spyOn(player, "listen").mockResolvedValue(() => {});
  vi.spyOn(player, "load").mockResolvedValue(undefined);
  return renderHook(() => {
    const p = usePlayer(android);
    useResume(p, "old");
    return p;
  });
}

it("subscribes before recovering and never replaces the recovered queue with a stale webview save", async () => {
  const recover = vi.spyOn(player, "recover").mockResolvedValue(true);
  const { result } = startup();
  await waitFor(() => expect(result.current.ready).toBe(true));
  expect(player.listen).toHaveBeenCalledBefore(recover);
  expect(player.load).not.toHaveBeenCalled();
});

it("uses the previous paused save on upgrade only when the native player has no session", async () => {
  vi.spyOn(player, "recover").mockResolvedValue(false);
  startup();
  await waitFor(() =>
    expect(player.load).toHaveBeenCalledWith([{ id: 8 }], 0, {
      play: false,
      positionMs: 2000,
      withMetadata: false,
    }),
  );
});

it("keeps a running Android queue on a new webview", async () => {
  vi.spyOn(player, "recover").mockResolvedValue(true);
  vi.spyOn(player, "androidSnapshot").mockResolvedValue({
    queue: [{ id: 9 } as Track],
    positionMs: 3100,
    state: "playing",
    index: 0,
    signalPath: { stages: [] },
    error: null,
  });
  const { result } = startup(true);
  await waitFor(() => expect(result.current.playing).toBe(true));
  expect(result.current.current?.id).toBe(9);
  expect(player.load).not.toHaveBeenCalled();
});

function playerEvents() {
  const emit = vi.mocked(player.listen).mock.calls[0]?.[0];
  if (!emit) throw new Error("Missing player listener");
  return emit;
}

it.each([true, false])(
  "leaves large queues and position checkpoints to Rust (previous native session %s)",
  async (recovered) => {
    vi.spyOn(player, "recover").mockResolvedValue(recovered);
    vi.spyOn(player, "listen").mockResolvedValue(() => {});
    vi.spyOn(player, "load").mockResolvedValue(undefined);
    const serialize = vi.fn();
    const tracks = Array.from(
      { length: 10_000 },
      (_, i) => ({ id: i + 1, toJSON: serialize }) as unknown as Track,
    );
    const write = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("Full", "QuotaExceededError");
    });
    const { result } = renderHook(() => {
      const p = usePlayer(false);
      useResume(p, "fresh");
      return p;
    });
    await waitFor(() => expect(result.current.ready).toBe(true));
    act(() => result.current.playTracks(tracks, 0));
    const emit = playerEvents();
    for (const ms of [5000, 10000, 15000]) act(() => emit({ type: "position", ms }));
    expect(result.current.positionMs).toBe(15000);
    expect(result.current.queue).toHaveLength(10_000);
    expect(serialize).not.toHaveBeenCalled();
    expect(write).not.toHaveBeenCalled();
  },
);

it("retires the old account save when a native queue arrives and keeps other accounts intact", async () => {
  vi.spyOn(player, "recover").mockResolvedValue(true);
  localStorage.setItem("other", "untouched");
  const { result } = startup();
  await waitFor(() => expect(result.current.ready).toBe(true));
  const emit = playerEvents();
  act(() => {
    emit({ type: "remember", tracks: [{ id: 2 } as Track] });
    emit({ type: "queue", ids: ["2"], index: 0 });
  });
  expect(localStorage.getItem("old")).toBeNull();
  expect(localStorage.getItem("other")).toBe("untouched");
});

it("keeps an old save when the native session could not be opened", async () => {
  vi.spyOn(player, "recover").mockRejectedValue(new Error("Missing file"));
  const { result } = startup();
  await waitFor(() => expect(result.current.ready).toBe(true));
  expect(result.current.error).toBe("Missing file");
  expect(player.load).not.toHaveBeenCalled();
  expect(localStorage.getItem("old")).toContain('"id":8');
});
