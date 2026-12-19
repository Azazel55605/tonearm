import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), convertFileSrc: () => "" }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

const { offlineSource, NEEDS_SERVER } = await import("./sources");
const { ConnectionMonitor, classify, RETRY_DELAYS } = await import("./connection");
const { DeviceStore } = await import("./device");
import type { Track } from "./bridge";
import type { DownloadEntry } from "./downloads";

afterEach(() => {
  vi.useRealTimers();
  vi.mocked(invoke).mockReset();
});

function track(id: number, album: number, n: number, artist = 7): Track {
  return {
    id,
    title: `Track ${id}`,
    artist: { id: artist, name: `Artist ${artist}` },
    album: { id: album, name: `Album ${album}` },
    albumArtist: { id: artist, name: `Artist ${artist}` },
    trackNumber: n,
    discNumber: 1,
    year: 2000 + album,
    genre: null,
    durationMs: 1000,
    startMs: 0,
    endMs: null,
    format: {
      codec: "flac",
      sampleRate: 96000,
      bitDepth: 24,
      channels: 2,
      bitrateKbps: null,
      lossless: true,
    },
    fileSize: 1,
    fileName: `${id}.flac`,
    artworkId: album * 10,
  };
}

function entry(key: string, title: string): DownloadEntry {
  return {
    key,
    kind: key.startsWith("folder") ? "folder" : "album",
    title,
    subtitle: "",
    artworkId: null,
    seed: "",
    tracks: [],
    state: "done",
    addedAt: 0,
    failure: null,
  };
}

describe("offline library", () => {
  const source = offlineSource(() =>
    Promise.resolve({
      entries: [
        entry("album:1", "Album 1"),
        entry("folder:3:Live/2001", "2001"),
        entry("track:9", ""),
      ],
      tracks: new Map([
        ["album:1", [track(2, 1, 2), track(1, 1, 1)]],
        ["folder:3:Live/2001", [track(5, 2, 1, 8)]],
        // The same track stored through two entries counts once.
        ["track:9", [track(1, 1, 1)]],
      ]),
    }),
  );

  it("groups stored tracks into albums and artists", async () => {
    const albums = await source.albums("title", 0, 10);
    expect(albums.items.map((a) => [a.title, a.trackCount])).toEqual([
      ["Album 1", 2],
      ["Album 2", 1],
    ]);
    const album = await source.album(1);
    expect(album.tracks.map((t) => t.id)).toEqual([1, 2]);
    expect(album.artwork?.id).toBe(10);
    const artists = await source.artists(0, 10);
    expect(artists.items.map((a) => [a.name, a.albumCount])).toEqual([
      ["Artist 7", 1],
      ["Artist 8", 1],
    ]);
    expect((await source.artistTracks(7)).map((t) => t.id)).toEqual([1, 2]);
  });

  it("lists downloaded folders as top-level folders with their tracks", async () => {
    const root = await source.folders();
    expect(root.folders).toHaveLength(1);
    const folder = root.folders[0];
    expect(folder).toMatchObject({ name: "2001", path: "", trackCount: 1 });
    if (!folder) return;
    const inside = await source.folders(folder);
    expect(inside.parents).toEqual([]);
    expect(inside.tracks.map((t) => t.id)).toEqual([5]);
    expect((await source.folderTracks(folder)).map((t) => t.id)).toEqual([5]);
  });

  it("searches downloaded tracks and refuses what needs the server", async () => {
    const found = await source.search("album 2");
    expect(found.albums.map((a) => a.id)).toEqual([2]);
    expect(found.tracks.map((t) => t.id)).toEqual([5]);
    await expect(source.trackFolder(1)).rejects.toThrow(NEEDS_SERVER);
  });
});

/** A track as the server sends it, with the folder it's in. */
const placed = (t: Track, rootId: number, rootName: string, path: string): Track => ({
  ...t,
  folder: { rootId, rootName, path },
});

describe("offline folders", () => {
  const source = offlineSource(() =>
    Promise.resolve({
      entries: [
        entry("folder:3:Live", "Live"),
        entry("album:4", "Album 4"),
        entry("folder:3:Old", "Old"),
      ],
      tracks: new Map([
        [
          "folder:3:Live",
          [
            placed(track(11, 2, 2), 3, "music", "Live/2001"),
            placed(track(10, 2, 1), 3, "music", "Live/2001"),
            placed(track(12, 3, 1), 3, "music", "Live"),
          ],
        ],
        ["album:4", [placed(track(20, 4, 1), 5, "more", "Singles")]],
        // Downloaded before the server said where tracks are.
        ["folder:3:Old", [track(30, 6, 1)]],
      ]),
    }),
  );
  const music = { rootId: 3, path: "", name: "music" };
  const live = { rootId: 3, path: "Live", name: "Live" };

  it("lists library folders with downloads, then older downloaded folders", async () => {
    const top = await source.folders();
    expect(top.folder).toBeNull();
    expect(top.folders.map((f) => [f.name, f.path, f.trackCount])).toEqual([
      ["more", "", 1],
      ["music", "", 3],
      ["Old", "", 1],
    ]);
    expect(top.folders[0]?.rootId).toBe(5);
  });

  it("finds the original folder of an offline track without contacting the server", async () => {
    expect(await source.trackFolder(10)).toEqual({ rootId: 3, path: "Live/2001", name: "2001" });
    expect(invoke).not.toHaveBeenCalled();
  });

  it("rebuilds the folders inside with breadcrumbs", async () => {
    const root = await source.folders(music);
    expect(root.parents).toEqual([]);
    expect(root.folders.map((f) => [f.name, f.path, f.trackCount])).toEqual([["Live", "Live", 3]]);
    expect(root.tracks).toEqual([]);

    const inLive = await source.folders(live);
    expect(inLive.folder).toMatchObject({ rootId: 3, path: "Live", name: "Live", trackCount: 3 });
    expect(inLive.parents).toEqual([music]);
    expect(inLive.folders.map((f) => f.path)).toEqual(["Live/2001"]);
    expect(inLive.tracks.map((t) => t.id)).toEqual([12]);

    const year = await source.folders({ rootId: 3, path: "Live/2001", name: "2001" });
    expect(year.parents).toEqual([music, live]);
    expect(year.tracks.map((t) => t.id)).toEqual([10, 11]);
  });

  it("puts albums and tracks downloaded on their own in their folders", async () => {
    const singles = await source.folders({ rootId: 5, path: "Singles", name: "Singles" });
    expect(singles.tracks.map((t) => t.id)).toEqual([20]);
  });

  it("plays a folder's tracks folder by folder", async () => {
    expect((await source.folderTracks(live)).map((t) => t.id)).toEqual([12, 10, 11]);
    await expect(source.folders({ rootId: 3, path: "Studio", name: "Studio" })).rejects.toThrow(
      "This folder isn't downloaded.",
    );
  });

  it("keeps older downloaded folders as they were", async () => {
    const old = (await source.folders()).folders[2];
    if (!old) throw new Error("missing");
    expect((await source.folders(old)).tracks.map((t) => t.id)).toEqual([30]);
  });
});

describe("connection", () => {
  it("tells an unreachable server from a refused session", () => {
    expect(classify("Can't reach the server: timed out")).toBe("offline");
    expect(classify("Sign in to the server again.")).toBe("signedOut");
    expect(classify("Album not found")).toBe("online");
  });

  it("retries on a growing schedule and resets once the server answers", async () => {
    vi.useFakeTimers();
    const answers = ["offline", "offline", "online"] as const;
    let n = 0;
    const check = vi.fn(() => Promise.resolve(answers[n++] ?? "online"));
    const monitor = new ConnectionMonitor(check, () => Date.now());
    await monitor.tryNow();
    expect(monitor.getSnapshot()).toMatchObject({ status: "offline", lastSeen: null });
    expect(monitor.getSnapshot().nextCheck).toBe(Date.now() + (RETRY_DELAYS[0] ?? 0) * 1000);
    await vi.advanceTimersByTimeAsync((RETRY_DELAYS[0] ?? 0) * 1000);
    expect(check).toHaveBeenCalledTimes(2);
    expect(monitor.getSnapshot().nextCheck).toBe(Date.now() + (RETRY_DELAYS[1] ?? 0) * 1000);
    await vi.advanceTimersByTimeAsync((RETRY_DELAYS[1] ?? 0) * 1000);
    expect(monitor.getSnapshot()).toMatchObject({ status: "online", nextCheck: null });
    expect(monitor.getSnapshot().lastSeen).not.toBeNull();
  });

  it("manual offline wins over late probes, survives focus and checks on exit", async () => {
    vi.useFakeTimers();
    let finish!: (status: "online") => void;
    const check = vi
      .fn()
      .mockImplementationOnce(
        () =>
          new Promise((r) => {
            finish = r;
          }),
      )
      .mockResolvedValue("online");
    const monitor = new ConnectionMonitor(check);
    const stop = monitor.start();
    monitor.setOfflineMode(true);
    finish("online");
    window.dispatchEvent(new Event("focus"));
    monitor.report("Sign in to the server again.");
    await vi.advanceTimersByTimeAsync(120_000);
    expect(monitor.getSnapshot()).toMatchObject({
      status: "offline",
      offlineMode: true,
      nextCheck: null,
    });
    expect(check).toHaveBeenCalledTimes(1);
    monitor.setOfflineMode(false);
    await monitor.tryNow();
    expect(check).toHaveBeenCalledTimes(2);
    expect(monitor.getSnapshot().status).toBe("online");
    stop();
    const restored = new ConnectionMonitor(check, Date.now, true);
    const close = restored.start();
    await restored.tryNow();
    expect(check).toHaveBeenCalledTimes(2);
    close();
  });

  it("checks when a library request can't reach the server, once at a time", async () => {
    const check = vi.fn(() => Promise.resolve("offline" as const));
    const monitor = new ConnectionMonitor(check);
    monitor.report("Can't reach the server: refused");
    monitor.report("Can't reach the server: refused");
    await monitor.tryNow();
    expect(check).toHaveBeenCalledTimes(1);
    monitor.report("Sign in to the server again.");
    expect(monitor.getSnapshot().status).toBe("signedOut");
  });
});

describe("device folders", () => {
  it("reports a build without the device library as unavailable", async () => {
    vi.mocked(invoke).mockRejectedValueOnce("Command local_state not found");
    const store = new DeviceStore();
    await store.refresh();
    expect(store.getSnapshot()).toMatchObject({ loaded: true, unavailable: true, error: null });
  });

  it("refreshes after an action", async () => {
    vi.mocked(invoke)
      .mockResolvedValueOnce(undefined)
      .mockResolvedValueOnce({ folders: [], scan: { found: 12 } });
    const store = new DeviceStore();
    await store.act({ kind: "addFolder" });
    expect(invoke).toHaveBeenCalledWith("local_action", { action: { kind: "addFolder" } });
    expect(store.getSnapshot().scan).toEqual({ found: 12 });
  });
});
