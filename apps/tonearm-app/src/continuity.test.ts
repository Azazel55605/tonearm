import { cleanup, renderHook, waitFor } from "@testing-library/react";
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
