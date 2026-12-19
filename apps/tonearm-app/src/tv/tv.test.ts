import { afterEach, describe, expect, it, vi } from "vitest";
import { createTvStore, tvPlayer, type TvMessage } from "./player";
import { tvArt, tvCollection, tvLibrary, type TvPage } from "./library";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  convertFileSrc: (path: string, scheme: string) => scheme + "/" + path,
  Channel: class {
    onmessage?: (message: TvMessage) => void;
  },
}));

afterEach(() => {
  invoke.mockReset();
  vi.restoreAllMocks();
});

describe("TV browsing", () => {
  it("uses small server and device pages, including artist filtering and URL-safe search", async () => {
    const server = tvLibrary("server");
    const device = tvLibrary("device");
    await server.albums();
    await device.albums("year", 24, 50, -9);
    await server.artists(12);
    await device.search(" A&B ♪ ");
    await server.recent(6500);
    expect(invoke.mock.calls).toEqual([
      ["api_get", { path: "albums?sort=added&offset=0&limit=12" }],
      ["local_get", { path: "albums?sort=year&offset=24&limit=32&artistId=-9" }],
      ["api_get", { path: "artists?offset=12&limit=12" }],
      ["local_get", { path: "search?q=A%26B%20%E2%99%AA&limit=8" }],
      ["api_get", { path: "plays?limit=12&before=6500" }],
    ]);
    expect(tvArt(null)).toBeUndefined();
    expect(tvArt(-8)).toBe("art/-8/256");
    expect(tvArt(5, "list")).toBe("art/5/96");
    expect(tvArt(6, "cover")).toBe("art/6/768");
  });

  it("plays the right track in a folder with subfolders without sending any track array", async () => {
    const folder = { kind: "folder", rootId: -7, path: "2023" } as const;
    await tvLibrary("device").open(folder);
    const page = { handle: 5, offset: 24, folderCount: 17 } as TvPage;
    await tvCollection.page(page.handle, page.offset);
    await tvCollection.play(page.handle, tvCollection.trackIndex(page, 4));
    await tvCollection.enqueue(page.handle, "next");
    await tvCollection.close(page.handle);
    expect(tvCollection.trackIndex({ ...page, offset: 12 }, 2)).toBe(2);
    expect(invoke.mock.calls).toEqual([
      ["tv_open", { scope: "device", collection: folder, offset: 0, limit: 12 }],
      ["tv_page", { handle: 5, offset: 24, limit: 12 }],
      ["tv_play", { handle: 5, action: "play", index: 11 }],
      ["tv_play", { handle: 5, action: "next", index: 0 }],
      ["tv_close", { handle: 5 }],
    ]);
  });
});

describe("TV playback", () => {
  it("shares a subscription, separates ticks and takes a fresh snapshot after hiding", async () => {
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
    invoke
      .mockResolvedValueOnce(1)
      .mockResolvedValueOnce(undefined)
      .mockResolvedValueOnce(2)
      .mockResolvedValueOnce(undefined);
    const store = createTvStore();
    const view = vi.fn();
    const clock = vi.fn();
    const offView = store.subscribe(view);
    const offClock = store.subscribeProgress(clock);
    expect(invoke).toHaveBeenCalledOnce();
    const initial = {
      type: "snapshot",
      index: 2,
      total: 4500,
      state: "playing",
      positionMs: 2000,
      bufferedMs: null,
    } as TvMessage;
    const channel = invoke.mock.calls[0]?.[1].channel as { onmessage: (m: TvMessage) => void };
    channel.onmessage(initial);
    const original = store.snapshot();
    const tick = { type: "progress", positionMs: 3000, bufferedMs: 5000 } as const;
    channel.onmessage(tick);
    expect(store.snapshot()).toBe(original);
    expect(view).toHaveBeenCalledOnce();
    expect(clock).toHaveBeenCalledTimes(2);
    expect(store.progress().positionMs).toBe(3000);
    hidden.mockReturnValue(true);
    document.dispatchEvent(new Event("visibilitychange"));
    await vi.waitFor(() => expect(invoke).toHaveBeenLastCalledWith("tv_unwatch", { id: 1 }));
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(invoke).toHaveBeenLastCalledWith("tv_watch", expect.anything());
    const next = invoke.mock.calls[2]?.[1].channel as typeof channel;
    next.onmessage({ ...initial, positionMs: 8000 });
    channel.onmessage(tick);
    expect(store.progress().positionMs).toBe(8000);
    offClock();
    expect(invoke).toHaveBeenCalledTimes(3);
    offView();
    await vi.waitFor(() => expect(invoke).toHaveBeenLastCalledWith("tv_unwatch", { id: 2 }));
    expect(store.snapshot()).toBeNull();
  });

  it("reports failed subscriptions and leaves ordinary transport on the engine", async () => {
    vi.spyOn(document, "hidden", "get").mockReturnValue(false);
    invoke.mockRejectedValueOnce("Unavailable");
    const store = createTvStore();
    const off = store.subscribe(vi.fn());
    await vi.waitFor(() => expect(store.problem()).toBe("Unavailable"));
    off();
    await tvPlayer.transport("pause");
    await tvPlayer.seek(5234);
    await tvPlayer.queue(32);
    expect(invoke.mock.calls.slice(-3)).toEqual([
      ["player_command", { command: "pause" }],
      ["player_seek", { ms: 5234 }],
      ["tv_queue", { offset: 32, limit: 12 }],
    ]);
  });
});
