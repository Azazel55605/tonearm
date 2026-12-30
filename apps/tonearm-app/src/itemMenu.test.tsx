import { afterEach, describe, expect, it, vi } from "vitest";
import type { Album, Artist, Folder, Track } from "./bridge";
import type { DownloadInfo, MenuItem } from "./ItemMenu";
import type { DownloadEntry } from "./downloads";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (p: string) => p,
}));

const { menuActions, shuffled } = await import("./ItemMenu");
const { serverSource } = await import("./sources");

afterEach(() => invoke.mockReset());

const ref = { id: 1, name: "Kito & Rhee" };
function track(id: number): Track {
  return {
    id,
    title: `Track ${id}`,
    artist: ref,
    album: { id: 7, name: "Slow Signal" },
    albumArtist: ref,
    trackNumber: id,
    discNumber: null,
    year: 2020,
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
    artworkId: null,
  };
}
const album: Album = {
  id: 7,
  title: "Slow Signal",
  artist: ref,
  year: 2020,
  trackCount: 2,
  durationMs: 2000,
  format: null,
  artwork: null,
};
const artist: Artist = { ...ref, albumCount: 1, trackCount: 2, artworkId: null };
const folder: Folder = {
  rootId: 3,
  path: "Kito & Rhee",
  name: "Kito & Rhee",
  trackCount: 2,
  artworkId: null,
};

function setup(item: MenuItem) {
  const h = {
    download: vi.fn(async () => {}),
    playTracks: vi.fn(),
    enqueue: vi.fn(),
    openAlbum: vi.fn(),
    openArtist: vi.fn(),
    showFolder: vi.fn(),
  };
  const pending: Promise<void>[] = [];
  const failures: string[] = [];
  const groups = menuActions(
    item,
    h,
    (title, f) => pending.push(f().catch(() => void failures.push(title))),
    vi.fn(),
  );
  const labels = groups.map((g) => g.map((a) => a.label));
  const select = async (label: string) => {
    groups
      .flat()
      .find((a) => a.label === label)
      ?.onSelect();
    await Promise.all(pending);
  };
  return { h, labels, select, failures };
}

/** Answers `api_get` by path. */
function serve(paths: Record<string, unknown>) {
  invoke.mockImplementation((cmd: string, args?: { path: string }) =>
    cmd === "api_get" && args && args.path in paths
      ? Promise.resolve(paths[args.path])
      : Promise.reject(new Error(`unexpected ${cmd} ${args?.path ?? ""}`)),
  );
}

describe("item menu actions", () => {
  it("gives streamed tracks provider links and no file actions", () => {
    const streamed: Track = {
      ...track(9),
      provider: {
        provider: "ytmusic",
        id: "v9",
        live: false,
        artistId: "UC1",
        albumId: null,
        explicit: null,
        lyricsAvailable: null,
      },
    };
    const openProvider = vi.fn();
    const groups = menuActions(
      { kind: "track", track: streamed },
      {
        playTracks: vi.fn(),
        enqueue: vi.fn(),
        openAlbum: vi.fn(),
        openArtist: vi.fn(),
        showFolder: vi.fn(),
        download: vi.fn(),
        addToPlaylist: vi.fn(),
        openProvider,
      },
      vi.fn(),
      vi.fn(),
    );
    // No album link without an album ID; no folder, download or file playlist.
    expect(groups.map((g) => g.map((a) => a.label))).toEqual([
      ["Play", "Play next", "Add to queue"],
      ["Go to artist"],
      ["Info"],
    ]);
    groups[1]?.[0]?.onSelect();
    expect(openProvider).toHaveBeenCalledWith({
      provider: "ytmusic",
      kind: "artist",
      id: "UC1",
      title: "Kito & Rhee",
    });
  });

  it("gives each kind of item its own actions", () => {
    expect(setup({ kind: "track", track: track(1) }).labels).toEqual([
      ["Play", "Play next", "Add to queue"],
      ["Go to album", "Go to artist", "Show in folder"],
      ["Download", "Info"],
    ]);
    expect(setup({ kind: "album", album }).labels).toEqual([
      ["Play", "Shuffle", "Play next", "Add to queue"],
      ["Go to artist", "Show in folder"],
      ["Download", "Info"],
    ]);
    expect(setup({ kind: "artist", artist }).labels[1]).toEqual([]);
    expect(setup({ kind: "folder", folder }).labels[1]).toEqual([]);
  });

  it("adds and removes favourites, and explains when it can't", () => {
    const onToggle = vi.fn();
    const favourite = vi.fn((_kind: string, id: number) =>
      id === 1
        ? { on: false, onToggle }
        : { on: true, onToggle, disabled: true, hint: "Needs the server" },
    );
    const h = { ...setup({ kind: "album", album }).h, favourite };
    const add = menuActions({ kind: "track", track: track(1) }, h, vi.fn(), vi.fn())[2]?.[0];
    expect(add?.label).toBe("Add to favourites");
    add?.onSelect();
    expect(onToggle).toHaveBeenCalled();
    expect(favourite).toHaveBeenCalledWith("track", 1);
    const locked = menuActions({ kind: "track", track: track(2) }, h, vi.fn(), vi.fn())[2]?.[0];
    expect(locked).toMatchObject({
      label: "Remove from favourites",
      disabled: true,
      hint: "Needs the server",
    });
    expect(menuActions({ kind: "folder", folder }, h, vi.fn(), vi.fn())[2]?.[0]?.label).not.toMatch(
      /favourites/,
    );
  });

  it("adds to playlists, and edits playlists only when it can", async () => {
    serve({ "albums/7": { ...album, tracks: [track(1), track(2)] } });
    const addToPlaylist = vi.fn();
    const groups = menuActions(
      { kind: "album", album },
      { ...setup({ kind: "album", album }).h, addToPlaylist },
      (_, f) => void f(),
      vi.fn(),
    );
    expect(groups[2]?.map((a) => a.label)).toEqual(["Add to playlist…", "Download", "Info"]);
    groups[2]?.[0]?.onSelect();
    await vi.waitFor(() => expect(addToPlaylist).toHaveBeenCalledWith([track(1), track(2)]));

    const playlist = {
      id: "p1",
      name: "Road trip",
      description: "",
      trackCount: 2,
      durationMs: 2000,
      artworkIds: [],
      updatedAt: 1,
    };
    const handlers = {
      ...setup({ kind: "album", album }).h,
      addToPlaylist,
      playlistTracks: vi.fn(async () => [track(1)]),
      editPlaylist: vi.fn(),
      deletePlaylist: vi.fn(),
    };
    const offline = menuActions(
      { kind: "playlist", playlist, scope: "server", editable: false },
      handlers,
      (_, f) => void f(),
      vi.fn(),
    );
    expect(offline.map((g) => g.map((a) => a.label))).toEqual([
      ["Play", "Shuffle", "Play next", "Add to queue"],
      ["Edit name and description…", "Delete playlist…"],
      ["Download", "Info"],
    ]);
    expect(offline[1]?.every((a) => a.disabled && a.hint === "Needs the server")).toBe(true);
    offline[0]?.[0]?.onSelect();
    await vi.waitFor(() => expect(handlers.playTracks).toHaveBeenCalledWith([track(1)], 0));
    expect(handlers.playlistTracks).toHaveBeenCalledWith("server", "p1");

    // Device playlists have nothing to download.
    const device = menuActions(
      { kind: "playlist", playlist, scope: "device", editable: true },
      handlers,
      (_, f) => void f(),
      vi.fn(),
    );
    expect(device[2]?.map((a) => a.label)).toEqual(["Info"]);
    expect(device[1]?.some((a) => a.disabled)).toBe(false);
  });

  it("downloads an item, or says why it can't", async () => {
    serve({ "albums/7": { ...album, tracks: [track(1)] } });
    const { h, select, failures } = setup({ kind: "album", album });
    h.download.mockRejectedValue(new Error("Not enough room under your 5 GB limit."));
    await select("Download");
    expect(h.download).toHaveBeenCalledWith({ kind: "album", album }, [track(1)]);
    expect(failures).toEqual(["Couldn't download Slow Signal"]);
  });

  it("shows the download's state instead of Download", () => {
    const item: MenuItem = { kind: "album", album };
    const entry = (state: DownloadEntry["state"]): DownloadEntry => ({
      key: "album:7",
      kind: "album",
      title: "Slow Signal",
      subtitle: "",
      artworkId: null,
      seed: "",
      tracks: [],
      state,
      addedAt: 0,
      failure: null,
    });
    const label = (dl: DownloadInfo) =>
      menuActions(item, {} as never, vi.fn(), vi.fn(), dl)[2]?.[0];
    const info = (state: DownloadEntry["state"], progress = 0) => ({
      entry: entry(state),
      progress,
      storedElsewhere: false,
    });
    expect(label(info("downloading", 0.4))?.label).toBe("Downloading… 40 %");
    expect(label(info("paused"))?.label).toBe("Download paused");
    expect(label(info("done"))?.label).toBe("Remove download");
    expect(label({ entry: undefined, progress: 0, storedElsewhere: true })).toMatchObject({
      label: "Downloaded",
      disabled: true,
    });
  });

  it("plays a track from its place in the list it was opened from", async () => {
    const list = [track(1), track(2), track(3)];
    const { h, select } = setup({ kind: "track", track: list[1] as Track, list, index: 1 });
    await select("Play");
    expect(h.playTracks).toHaveBeenCalledWith(list, 1);
  });

  it("plays everything in a folder, subfolders included", async () => {
    const tracks = [track(1), track(2)];
    serve({ "library/folders/tracks?root=3&path=Kito+%26+Rhee&playback=true": tracks });
    const { h, select } = setup({ kind: "folder", folder });
    await select("Play");
    expect(h.playTracks).toHaveBeenCalledWith(tracks, 0);
  });

  it("shuffles a folder's whole queue once when an admin made that the default", async () => {
    const tracks = [track(1), track(2), track(3)];
    serve({ "library/folders/tracks?root=3&path=Kito+%26+Rhee&playback=true": tracks });
    vi.spyOn(Math, "random").mockReturnValue(0);
    const settings = {
      rootId: 3,
      path: folder.path,
      description: "",
      artworkId: null,
      playOrder: "filename" as const,
      recursive: true,
      shuffle: true,
      excludedFromDiscovery: false,
    };
    const { h, select } = setup({ kind: "folder", folder: { ...folder, settings } });
    await select("Add to queue");
    expect(h.enqueue).toHaveBeenCalledWith([tracks[1], tracks[2], tracks[0]], "end");
    await select("Shuffle");
    expect(h.playTracks).toHaveBeenCalledWith([tracks[1], tracks[2], tracks[0]], 0);
    vi.mocked(Math.random).mockRestore();
  });

  it("queues an artist's tracks next", async () => {
    const tracks = [track(1), track(2)];
    serve({ "artists/1/tracks": tracks });
    const { h, select } = setup({ kind: "artist", artist });
    await select("Play next");
    expect(h.enqueue).toHaveBeenCalledWith(tracks, "next");
  });

  it("shows a track's folder", async () => {
    const place = { rootId: 3, path: "Kito & Rhee/Slow Signal", name: "Slow Signal" };
    serve({ "tracks/1/folder": place });
    const { h, select } = setup({ kind: "track", track: track(1) });
    await select("Show in folder");
    expect(h.showFolder).toHaveBeenCalledWith(place);
  });

  it("reports a failure with what it was doing", async () => {
    serve({});
    const { failures, select } = setup({ kind: "album", album });
    await select("Shuffle");
    expect(failures).toEqual(["Couldn't shuffle Slow Signal"]);
  });

  it("shuffles every item exactly once", () => {
    const out = shuffled([1, 2, 3, 4, 5], () => 0.3);
    expect(out.slice().sort()).toEqual([1, 2, 3, 4, 5]);
  });
});

describe("item menu by source", () => {
  const groupsFor = (kind: "offline" | "device", item: MenuItem) =>
    menuActions(
      item,
      {
        playTracks: vi.fn(),
        enqueue: vi.fn(),
        openAlbum: vi.fn(),
        openArtist: vi.fn(),
        showFolder: vi.fn(),
      },
      vi.fn(),
      vi.fn(),
      undefined,
      { ...serverSource, kind },
    ).flat();

  it("offline, disables what needs the server", () => {
    const actions = groupsFor("offline", { kind: "album", album });
    expect(actions.find((a) => a.label === "Download")).toMatchObject({
      disabled: true,
      hint: "Needs the server",
    });
    expect(actions.find((a) => a.label === "Show in folder")?.disabled).toBeFalsy();
    const legacy = groupsFor("offline", { kind: "track", track: track(4) });
    expect(legacy.find((a) => a.label === "Show in folder")?.disabled).toBe(true);
    expect(actions.find((a) => a.label === "Play")?.disabled).toBeFalsy();
  });

  it("leaves Download out for music on this device", () => {
    const labels = groupsFor("device", { kind: "track", track: track(-4) }).map((a) => a.label);
    expect(labels).not.toContain("Download");
    expect(labels).toContain("Show in folder");
  });
});

describe("shared playlists and rooms", () => {
  const base = {
    playTracks: vi.fn(),
    enqueue: vi.fn(),
    openAlbum: vi.fn(),
    openArtist: vi.fn(),
    showFolder: vi.fn(),
    editPlaylist: vi.fn(),
    deletePlaylist: vi.fn(),
    sharePlaylist: vi.fn(),
    leavePlaylist: vi.fn(),
  };
  const summary = {
    id: "p",
    name: "Road trip",
    description: "",
    trackCount: 1,
    durationMs: 1000,
    artworkIds: [],
    updatedAt: 1,
  };
  const labels = (role?: "owner" | "editor" | "viewer") =>
    menuActions(
      {
        kind: "playlist",
        playlist: role ? { ...summary, role } : summary,
        scope: "server",
        editable: true,
      },
      base,
      vi.fn(),
      vi.fn(),
    )
      .flat()
      .map((a) => a.label);

  it("offers what each role may do", () => {
    expect(labels("owner")).toEqual(
      expect.arrayContaining(["Edit name and description…", "Share…", "Delete playlist…"]),
    );
    expect(labels("owner")).not.toContain("Leave playlist…");
    expect(labels("editor")).toContain("Edit name and description…");
    expect(labels("editor")).toContain("Leave playlist…");
    expect(labels("editor")).not.toContain("Delete playlist…");
    expect(labels("viewer")).not.toContain("Edit name and description…");
    expect(labels("viewer")).toContain("Leave playlist…");
    // An older server: no sharing, as before.
    expect(labels()).not.toContain("Share…");
    expect(labels()).toContain("Delete playlist…");
  });

  it("requests server tracks in the open room", () => {
    const request = vi.fn();
    const h = { ...base, room: { name: "Kitchen", request } };
    const entry = menuActions({ kind: "track", track: track(5) }, h, vi.fn(), vi.fn())
      .flat()
      .find((a) => a.label === "Request in Kitchen");
    entry?.onSelect();
    expect(request).toHaveBeenCalledWith(expect.objectContaining({ id: 5 }));
    const device = menuActions({ kind: "track", track: track(-5) }, h, vi.fn(), vi.fn()).flat();
    expect(device.map((a) => a.label)).not.toContain("Request in Kitchen");
  });
});

describe("radio from the item menu", () => {
  function withRadio(item: MenuItem, ready = true, canSave = true, kind?: "device" | "offline") {
    const radio = {
      ready,
      start: vi.fn(),
      save: vi.fn(),
      canSave: vi.fn(() => canSave),
    };
    const groups = menuActions(
      item,
      {
        download: vi.fn(async () => {}),
        playTracks: vi.fn(),
        enqueue: vi.fn(),
        openAlbum: vi.fn(),
        openArtist: vi.fn(),
        showFolder: vi.fn(),
        radio,
      },
      vi.fn(),
      vi.fn(),
      undefined,
      kind ? { ...serverSource, kind } : serverSource,
    );
    const find = (label: string) => groups.flat().find((a) => a.label === label);
    return { radio, find };
  }

  it("starts and saves a station from the item and its library", () => {
    const { radio, find } = withRadio({ kind: "folder", folder });
    find("Start radio")?.onSelect();
    expect(radio.start).toHaveBeenCalledWith({
      library: "server",
      seed: { kind: "folder", rootId: 3, path: "Kito & Rhee" },
    });
    find("Save station…")?.onSelect();
    expect(radio.save).toHaveBeenCalledWith(
      { library: "server", seed: { kind: "folder", rootId: 3, path: "Kito & Rhee" } },
      "Kito & Rhee",
    );
    const device = withRadio({ kind: "album", album }, true, true, "device");
    device.find("Start radio")?.onSelect();
    expect(device.radio.start).toHaveBeenCalledWith({
      library: "device",
      seed: { kind: "album", id: 7 },
    });
  });

  it("uses a playlist's own library", () => {
    const playlist = {
      id: "p1",
      name: "Night drive",
      description: "",
      trackCount: 1,
      durationMs: 1,
      artworkIds: [],
      updatedAt: 0,
    };
    const { radio, find } = withRadio({
      kind: "playlist",
      playlist,
      scope: "device",
      editable: true,
    });
    find("Start radio")?.onSelect();
    expect(radio.start).toHaveBeenCalledWith({
      library: "device",
      seed: { kind: "playlist", id: "p1" },
    });
  });

  it("waits for the player and the server, and leaves out streams and offline copies", () => {
    const waiting = withRadio({ kind: "artist", artist }, false, false);
    expect(waiting.find("Start radio")?.disabled).toBe(true);
    expect(waiting.find("Save station…")?.disabled).toBe(true);
    const streamed: Track = {
      ...track(9),
      provider: { provider: "ytmusic", id: "v9", live: false, artistId: null, albumId: null },
    } as Track;
    expect(
      withRadio({ kind: "track", track: streamed, list: [streamed], index: 0 }).find("Start radio"),
    ).toBeUndefined();
    expect(
      withRadio({ kind: "album", album }, true, true, "offline").find("Start radio"),
    ).toBeUndefined();
  });
});

describe("mixes and live stations in the item menu", () => {
  const item: MenuItem = { kind: "track", track: track(4) };
  const actions = (h: object) =>
    menuActions(
      item,
      { playTracks: vi.fn(), enqueue: vi.fn(), ...h } as never,
      vi.fn(),
      vi.fn(),
    ).flat();

  it("builds a mix from the same source as a station", () => {
    const build = vi.fn();
    const action = (canBuild: boolean) =>
      actions({ mix: { build, canBuild: () => canBuild } }).find(
        (a) => a.label === "Build a mix from here",
      );
    action(true)?.onSelect();
    expect(build.mock.calls[0]?.[0]).toMatchObject({ seed: { kind: "track", id: 4 } });
    expect(action(false)?.disabled).toBe(true);
  });

  it("keeps the queue as it is while following a station, and offers a request", () => {
    const request = vi.fn();
    const list = actions({ following: { name: "House radio", request } });
    for (const label of ["Play next", "Add to queue"])
      expect(list.find((a) => a.label === label)).toMatchObject({
        disabled: true,
        hint: "Leave House radio to change the queue",
      });
    list.find((a) => a.label === "Request in House radio")?.onSelect();
    expect(request).toHaveBeenCalledWith(item.track);
  });
});
