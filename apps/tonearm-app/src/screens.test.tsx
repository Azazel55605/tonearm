import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { BrowseCache, LibraryCache } from "./useLibraryData";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (p: string, scheme: string) => `${scheme}://localhost/${p}`,
}));

const { AlbumScreen, Connect, DevicesScreen, LibraryScreen, orderTracks } =
  await import("./screens");

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

function fill(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

describe("Connect", () => {
  it("signs in with what was typed", async () => {
    const info = { url: "http://nas.local:8350", username: "lena", role: "user" };
    invoke.mockResolvedValue(info);
    const onConnected = vi.fn();
    render(<Connect onConnected={onConnected} />);
    fill("Server address", "nas.local:8350");
    fill("Username", "lena");
    fill("Password", "listen closely");
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await vi.waitFor(() => expect(onConnected).toHaveBeenCalledWith(info));
    expect(invoke).toHaveBeenCalledWith("server_connect", {
      url: "nas.local:8350",
      username: "lena",
      password: "listen closely",
      checkCertificate: true,
    });
  });

  it("can accept a self-signed certificate", async () => {
    invoke.mockResolvedValue({ url: "https://nas", username: "lena", role: "user" });
    render(<Connect onConnected={() => {}} />);
    fill("Server address", "https://nas");
    fill("Username", "lena");
    fill("Password", "pw");
    fireEvent.click(screen.getByLabelText(/Accept a self-signed certificate/));
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await vi.waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "server_connect",
        expect.objectContaining({ checkCertificate: false }),
      ),
    );
  });

  it("shows the server's reason when sign-in fails", async () => {
    invoke.mockRejectedValue("That username and password don't match.");
    render(<Connect onConnected={() => {}} />);
    fill("Server address", "nas.local");
    fill("Username", "lena");
    fill("Password", "wrong");
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    expect((await screen.findByRole("alert")).textContent).toBe(
      "That username and password don't match.",
    );
  });
});

describe("Output device", () => {
  it("marks the device in use and switches on click", async () => {
    let selected = "default";
    invoke.mockImplementation((cmd: string, args?: { id: string }) => {
      if (cmd === "output_select" && args) selected = args.id;
      return Promise.resolve(
        cmd === "output_devices"
          ? {
              devices: [
                { id: "hw:CARD=DAC,DEV=0", name: "USB DAC", direct: true },
                { id: "default", name: "Default ALSA Output", direct: false },
              ],
              selected,
            }
          : undefined,
      );
    });
    render(<DevicesScreen />);
    const dac = await screen.findByRole("button", { name: /USB DAC/ });
    expect(dac.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(dac);
    await vi.waitFor(() => expect(dac.getAttribute("aria-pressed")).toBe("true"));
    expect(invoke).toHaveBeenCalledWith("output_select", { id: "hw:CARD=DAC,DEV=0" });
    // Grouped by how they play, with the one in use named beside the list.
    expect(screen.getByRole("region", { name: /Direct · 1/ }).textContent).toContain("USB DAC");
    expect(screen.getByRole("region", { name: /Shared · 1/ }).textContent).toContain(
      "Default ALSA Output",
    );
    await vi.waitFor(() =>
      expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("USB DAC"),
    );
  });
});

const track = (id: number, title: string, fileName: string, trackNumber: number) => ({
  id,
  title,
  fileName,
  trackNumber,
  artist: { id: 1, name: "Lena Osk" },
  album: { id: 1, name: "Quiet Machinery" },
  albumArtist: { id: 1, name: "Lena Osk" },
  discNumber: null,
  year: null,
  genre: null,
  durationMs: 1000,
  startMs: 0,
  endMs: null,
  format: {
    codec: "flac",
    sampleRate: 44100,
    bitDepth: 16,
    channels: 2,
    bitrateKbps: null,
    lossless: true,
  },
  fileSize: 1,
  artworkId: null,
});

describe("Library", () => {
  it("orders folder tracks by number, title or file name", () => {
    const tracks = [track(1, "Zebra", "10 b.flac", 1), track(2, "apple", "9 a.flac", 2)];
    expect(orderTracks(tracks, "number").map((t) => t.id)).toEqual([1, 2]);
    expect(orderTracks(tracks, "title").map((t) => t.id)).toEqual([2, 1]);
    // Numbers in file names sort naturally: 9 before 10.
    expect(orderTracks(tracks, "file").map((t) => t.id)).toEqual([2, 1]);
  });

  it("shows folders as tiles with covers, or as a list", async () => {
    invoke.mockResolvedValue({
      folder: { rootId: 1, path: "", name: "music", trackCount: 3, artworkId: 5 },
      parents: [],
      folders: [
        { rootId: 1, path: "Lena Osk", name: "Lena Osk", trackCount: 2, artworkId: 5 },
        { rootId: 1, path: "Podcasts", name: "Podcasts", trackCount: 1, artworkId: null },
      ],
      tracks: [],
    });
    const onFolders = vi.fn();
    const props = {
      view: "folders" as const,
      onView: () => {},
      onFolders,
      onOpenAlbum: () => {},
      onOpenArtist: () => {},
      query: "",
      onQuery: () => {},
      currentId: null,
      onPlay: () => {},
    };
    const { rerender, container } = render(
      <LibraryScreen {...props} folders={{ at: null, layout: "tiles", order: "number" }} />,
    );
    await screen.findByText("Lena Osk");
    expect(container.querySelector('img[src="art://localhost/5/384"]')).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "List" }));
    expect(onFolders).toHaveBeenCalledWith({ at: null, layout: "list", order: "number" });

    rerender(<LibraryScreen {...props} folders={{ at: null, layout: "list", order: "number" }} />);
    await screen.findByText("Podcasts");
    expect(container.querySelector('img[src="art://localhost/5/96"]')).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Podcasts/ }));
    expect(onFolders).toHaveBeenLastCalledWith({
      at: { rootId: 1, path: "Podcasts", name: "Podcasts" },
      layout: "list",
      order: "number",
    });
  });
});

const album = (id: number) => ({
  id,
  title: `Album ${id}`,
  artist: { id: 1, name: "Lena Osk" },
  year: null,
  trackCount: 1,
  durationMs: 1000,
  format: null,
  artwork: null,
});

describe("Library albums and search", () => {
  it("shows a tapped album immediately and keeps late track lists with the right album", async () => {
    const cache = new LibraryCache();
    const replies = new Map<string, (data: unknown) => void>();
    invoke.mockImplementation(
      (_cmd: string, args: { path: string }) =>
        new Promise((resolve) => replies.set(args.path, resolve)),
    );
    const view = (id: number) => (
      <BrowseCache.Provider value={cache}>
        <AlbumScreen
          album={album(id)}
          mobile
          currentId={null}
          onPlay={() => {}}
          onBack={() => {}}
          onOpenAlbum={() => {}}
        />
      </BrowseCache.Provider>
    );
    const { rerender } = render(view(1));
    expect(screen.getByRole("heading", { name: "Album 1" })).toBeTruthy();
    expect((screen.getByRole("button", { name: "Play album" }) as HTMLButtonElement).disabled).toBe(
      true,
    );
    rerender(view(2));
    await act(async () =>
      replies.get("albums/1")?.({ ...album(1), tracks: [track(1, "First song", "a.flac", 1)] }),
    );
    expect(screen.queryByText("First song")).toBeNull();
    await act(async () =>
      replies.get("albums/2")?.({ ...album(2), tracks: [track(2, "Second song", "b.flac", 1)] }),
    );
    expect(screen.getByText("Second song")).toBeTruthy();
    await act(async () => rerender(view(1)));
    expect(screen.getByText("First song")).toBeTruthy();
    const reads = invoke.mock.calls.filter(([, args]) => args.path.startsWith("albums/"));
    expect(reads).toHaveLength(2);
  });

  it("shares pending reads within a connection and retries failed or expired results", async () => {
    const cache = new LibraryCache();
    const fetch = vi
      .fn()
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce("old")
      .mockResolvedValueOnce("new");
    const first = cache.load("folder/1/test", fetch);
    expect(cache.load("folder/1/test", fetch)).toBe(first);
    await expect(first).rejects.toThrow("offline");
    await expect(cache.load("folder/1/test", fetch)).resolves.toBe("old");
    expect(new LibraryCache().peek("folder/1/test")).toBeUndefined();
    const clock = vi.spyOn(Date, "now").mockReturnValue(Date.now() + 60_000);
    try {
      await expect(cache.load("folder/1/test", fetch)).resolves.toBe("new");
    } finally {
      clock.mockRestore();
    }
  });
  const base = {
    view: "albums" as const,
    onView: () => {},
    folders: { at: null, layout: "tiles" as const, order: "number" as const },
    onFolders: () => {},
    onOpenAlbum: () => {},
    onOpenArtist: () => {},
    onQuery: () => {},
    currentId: null,
    onPlay: () => {},
  };

  it("switches the tracks in a leaf folder between playable tiles and rows on mobile", async () => {
    const at = { rootId: 1, path: "Records/Live", name: "Live" };
    const tracks = [track(1, "Opening", "01.flac", 1), track(2, "Finale", "02.flac", 2)];
    invoke.mockResolvedValue({
      folder: { ...at, artworkId: null },
      parents: [],
      folders: [],
      tracks,
    });
    const onPlay = vi.fn();
    const onQueue = vi.fn();
    const select = vi.fn();
    const props = {
      ...base,
      onPlay,
      onQueue,
      view: "folders" as const,
      query: "",
      mobileTools: { open: null, select },
    };
    const folder = { at, order: "number" as const };
    const { container, rerender } = render(
      <LibraryScreen {...props} folders={{ ...folder, layout: "tiles" }} />,
    );
    await screen.findByText("Finale");
    expect(container.querySelectorAll(".app-track-cover")).toHaveLength(2);
    fireEvent.click(screen.getByRole("button", { name: /Finale.*Lena/ }));
    expect(onPlay).toHaveBeenCalledWith(tracks, 1);
    fireEvent.click(screen.getByRole("button", { name: "Play Opening next" }));
    expect(onQueue).toHaveBeenCalledWith([tracks[0]], "next");
    expect(screen.queryByRole("searchbox")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Search the library" }));
    expect(select).toHaveBeenCalledWith("search");
    fireEvent.click(screen.getByRole("button", { name: "Library filters" }));
    expect(select).toHaveBeenCalledWith("filters");
    rerender(<LibraryScreen {...props} folders={{ ...folder, layout: "list" }} />);
    expect(container.querySelector(".app-track-cover")).toBeNull();
    expect(screen.getByText("Finale")).toBeTruthy();
  });

  it("selects a mobile tab on release when WebView skips the click after a swipe", async () => {
    invoke.mockResolvedValue({ items: [], total: 0 });
    const onView = vi.fn();
    render(
      <LibraryScreen
        {...base}
        query=""
        onView={onView}
        mobileTools={{ open: null, select: () => {} }}
      />,
    );
    await screen.findByText("No albums yet");
    const artists = screen.getByRole("tab", { name: "Artists" });
    const pointer = {
      pointerId: 2,
      isPrimary: true,
      pointerType: "touch",
      button: 0,
      clientX: 120,
      clientY: 40,
    };
    fireEvent.pointerDown(artists, pointer);
    fireEvent.touchStart(artists, { touches: [{ identifier: 2, clientX: 120, clientY: 40 }] });
    fireEvent.pointerUp(artists, pointer);
    fireEvent.touchEnd(artists, { changedTouches: [{ identifier: 2, clientX: 120, clientY: 40 }] });
    expect(onView.mock.calls).toEqual([["artists"]]);
    fireEvent.click(artists, { detail: 1 });
    expect(onView).toHaveBeenCalledOnce();
  });

  it("keeps the desktop path usable during loading and after a failed folder request", async () => {
    const cache = new LibraryCache();
    const root = { rootId: 8, path: "", name: "Records" };
    const child = { rootId: 8, path: "Live", name: "Live" };
    await cache.load("folder/8/", async () => ({
      folder: root,
      parents: [],
      tracks: [],
      folders: [{ ...child, trackCount: 0, artworkId: null }],
    }));
    let fail: ((reason: string) => void) | undefined;
    invoke.mockImplementation(
      () =>
        new Promise<never>((_, reject) => {
          fail = reject;
        }),
    );
    const onFolders = vi.fn();
    const view = (at: typeof root) => (
      <BrowseCache.Provider value={cache}>
        <LibraryScreen
          {...base}
          query=""
          view="folders"
          onFolders={onFolders}
          folders={{ ...base.folders, at }}
        />
      </BrowseCache.Provider>
    );
    const { rerender } = render(view(root));
    const path = screen.getByRole("navigation", { name: "Folder path" });
    rerender(view(child));
    expect(screen.getByRole("status").textContent).toContain("Loading folder");
    expect(path.querySelector('[aria-current="page"]')?.textContent).toBe("Live");
    await act(async () => fail?.("Folder unavailable"));
    expect(await screen.findByText("Folder unavailable")).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "Folder path" })).toBe(path);
    fireEvent.click(within(path).getByRole("button", { name: "Records" }));
    expect(onFolders).toHaveBeenCalledWith({ ...base.folders, at: root });
  });

  it("shows the parent behind a swipe and keeps it mounted when going up", async () => {
    const cache = new LibraryCache();
    const parent = { rootId: 8, path: "", name: "Records" };
    const child = { rootId: 8, path: "Live", name: "Live" };
    const inside = { rootId: 8, path: "Live/Set", name: "Set", trackCount: 1, artworkId: null };
    await cache.load("folder/8/", async () => ({
      folder: parent,
      parents: [],
      tracks: [],
      folders: [{ ...child, trackCount: 1, artworkId: null }],
    }));
    await cache.load("folder/8/Live", async () => ({
      folder: child,
      parents: [parent],
      tracks: [],
      folders: [inside],
    }));
    const onFolders = vi.fn();
    const library = (at: typeof child) => (
      <BrowseCache.Provider value={cache}>
        <LibraryScreen
          {...base}
          view="folders"
          query=""
          onFolders={onFolders}
          mobileTools={{ open: null, select: () => {} }}
          folders={{ at, layout: "tiles", order: "number" }}
        />
      </BrowseCache.Provider>
    );
    const { container, rerender } = render(library(child));
    const roles = () =>
      [...container.querySelectorAll<HTMLElement>(".app-folder-contents")].map(
        (layer) => layer.dataset.role,
      );
    const viewport = container.querySelector<HTMLElement>(".app-browse-viewport");
    if (!viewport) throw new Error("Missing folders");
    Object.defineProperty(viewport, "clientWidth", { value: 390 });
    expect(roles()).toEqual(["current"]);

    const touch = { pointerId: 1, pointerType: "touch", isPrimary: true, button: 0, clientY: 300 };
    fireEvent.pointerDown(viewport, { ...touch, clientX: 50 });
    fireEvent.pointerMove(viewport, { ...touch, clientX: 200 });
    expect(roles()).toEqual(["behind", "current"]);
    const behind = container.querySelector(".app-folder-contents");
    expect(behind?.getAttribute("aria-hidden")).toBe("true");
    // The swipe moves layers only: a variable on the library would restyle every row.
    fireEvent.pointerMove(viewport, { ...touch, clientX: 167 });
    const opacity = (selector: string) =>
      container.querySelector<HTMLElement>(selector)?.style.opacity;
    expect(opacity('[data-role="current"]')).toBe("0.625");
    expect(opacity('[data-role="behind"]')).toBe("0.5");
    expect(opacity(".app-folder-focus")).toBe("0.75");
    const root = container.querySelector(".app-library-mobile");
    expect(root?.getAttribute("style")).not.toContain("--browse-progress");
    fireEvent.pointerUp(viewport, { ...touch, clientX: 200 });
    expect(onFolders).toHaveBeenCalledWith(expect.objectContaining({ at: parent }));

    rerender(library(parent));
    expect(roles()).toEqual(["current", "leaving"]);
    expect(container.querySelector(".app-folder-contents")).toBe(behind);
    await vi.waitFor(() => expect(roles()).toEqual(["current"]), { timeout: 2000 });
  });

  it("keeps the mobile breadcrumb mounted while a child loads and across browse tabs", async () => {
    const cache = new LibraryCache();
    const parent = { rootId: 8, path: "", name: "Records" };
    const live = { rootId: 8, path: "Live", name: "Live" };
    const child = { rootId: 8, path: "Live/Set", name: "Set" };
    const onFolders = vi.fn();
    const listing = (folder: typeof child, parents: (typeof child)[]) => ({
      folder,
      parents,
      tracks: [],
      folders: [],
    });
    await cache.load("folder/8/", async () => listing(parent, []));
    let reply: ((value: unknown) => void) | undefined;
    invoke.mockImplementation((_cmd: string, { path }: { path: string }) =>
      path.startsWith("library/folders")
        ? new Promise((resolve) => {
            reply = resolve;
          })
        : Promise.resolve({ items: [], total: 0 }),
    );
    const library = (view: "folders" | "albums", at: typeof child) => (
      <BrowseCache.Provider value={cache}>
        <LibraryScreen
          {...base}
          view={view}
          query=""
          onFolders={onFolders}
          mobileTools={{ open: null, select: () => {} }}
          folders={{ at, layout: "tiles", order: "number" }}
        />
      </BrowseCache.Provider>
    );
    const { rerender } = render(library("folders", parent));
    const path = screen.getByRole("navigation", { name: "Folder path" });
    rerender(library("folders", child));
    expect(screen.getByRole("navigation", { name: "Folder path" })).toBe(path);
    expect(path.querySelector('[aria-current="page"]')?.textContent).toBe("Set");
    expect(within(path).getByRole("button", { name: "Live" })).toBeTruthy();
    expect(within(path).queryByRole("button", { name: "Records" })).toBeNull();
    expect(screen.getByRole("status").textContent).toMatch(/Loading folder/);
    // jsdom does not implement native dialog methods.
    const element = screen.getByText("Folder path", { selector: "dialog h2" }).closest("dialog");
    if (!element) throw new Error("Missing folder sheet");
    element.showModal = () => {
      element.open = true;
    };
    element.close = () => {
      element.open = false;
    };
    fireEvent.click(within(path).getByRole("button", { name: "Show parent folders" }));
    const sheet = screen.getByRole("dialog", { name: "Folder path" });
    expect(within(sheet).getByRole("button", { name: "All folders" })).toBeTruthy();
    await act(async () => reply?.(listing(child, [parent, live])));
    expect(screen.getByRole("dialog", { name: "Folder path" })).toBe(sheet);
    fireEvent.click(within(sheet).getByRole("button", { name: "Records" }));
    expect(onFolders).toHaveBeenLastCalledWith({ ...base.folders, at: parent });
    expect(screen.queryByRole("dialog", { name: "Folder path" })).toBeNull();
    await act(async () => rerender(library("albums", child)));
    expect(screen.getByRole("tab", { name: "Albums" }).getAttribute("aria-selected")).toBe("true");
    expect(screen.queryByRole("navigation", { name: "Folder path" })).toBeNull();
    rerender(library("folders", child));
    expect(screen.getByRole("navigation", { name: "Folder path" })).toBe(path);
    expect(
      invoke.mock.calls.filter(([, args]) => String(args.path).startsWith("library/folders")),
    ).toHaveLength(1);
  });

  it.each(["api_get", "local_get"])("pages through artists with %s", async (command) => {
    const { SourceProvider, serverSource } = await import("./sources");
    const { deviceLibrary } = await import("./bridge");
    const source =
      command === "local_get" ? { ...deviceLibrary, kind: "device" as const } : serverSource;
    invoke.mockImplementation((_cmd: string, args: { path: string }) => {
      const offset = Number(new URLSearchParams(args.path.split("?")[1]).get("offset"));
      const items = (offset === 0 ? [1, 2] : [3]).map((i) => ({
        id: command === "local_get" ? -i : i,
        name: `Performer ${i}`,
        albumCount: 1,
        trackCount: 1,
        artworkId: null,
      }));
      return Promise.resolve({ items, total: 3, offset, limit: 2 });
    });
    render(
      <SourceProvider value={source}>
        <LibraryScreen {...base} query="" view="artists" />
      </SourceProvider>,
    );
    await screen.findByText("Performer 2");
    fireEvent.click(screen.getByRole("button", { name: /Show more/ }));
    await screen.findByText("Performer 3");
    expect(invoke).toHaveBeenCalledWith(command, { path: "artists?offset=2&limit=120" });
    expect(screen.getByText("Performer 1")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Show more/ })).toBeNull();
  });

  it("loads more albums than one page", async () => {
    invoke.mockImplementation((_cmd: string, args: { path: string }) => {
      const offset = Number(new URLSearchParams(args.path.split("?")[1]).get("offset"));
      const items = offset === 0 ? [album(1), album(2)] : [album(3)];
      return Promise.resolve({ items, total: 3, offset, limit: 2 });
    });
    render(<LibraryScreen {...base} query="" />);
    expect(await screen.findByText("Album 2")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Show more \(1 left\)/ }));
    expect(await screen.findByText("Album 3")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Show more/ })).toBeNull();
  });

  it("keeps a visible cover mounted and refreshes all open pages when a scan adds an album", async () => {
    const cache = new LibraryCache();
    const cover = (id: number) => ({
      ...album(id),
      artwork: { id: id - 100, dominant: null, vibrant: null },
    });
    let order = [-1, -2, -3, -4];
    let unblock: (() => void) | undefined;
    invoke.mockImplementation(async (_cmd: string, args: { path: string }) => {
      const offset = Number(new URLSearchParams(args.path.split("?")[1]).get("offset"));
      if (order.length === 5 && offset === 0)
        await new Promise<void>((done) => {
          unblock = done;
        });
      return {
        items: order.slice(offset, offset + 2).map(cover),
        total: order.length,
        offset,
        limit: 2,
      };
    });
    const { container } = render(
      <BrowseCache.Provider value={cache}>
        <LibraryScreen {...base} query="" />
      </BrowseCache.Provider>,
    );
    await screen.findByText("Album -2");
    fireEvent.click(screen.getByRole("button", { name: /Show more/ }));
    await screen.findByText("Album -4");
    const image = () => container.querySelector('img[src="art://localhost/-101/384"]');
    const before = image();
    expect(before).toBeTruthy();
    order = [-5, ...order];
    act(() => cache.refresh(1));
    await vi.waitFor(() => expect(unblock).toBeTypeOf("function"));
    expect(image()).toBe(before);
    expect(screen.queryByText("Loading albums…")).toBeNull();
    await act(async () => unblock?.());
    await screen.findByText("Album -5");
    expect(image()).toBe(before);
    expect(screen.queryAllByText("Album -2")).toHaveLength(1);
    expect(screen.queryByText("Album -4")).toBeNull();
  });

  it("shows search results in place of the views while a query is typed", async () => {
    invoke.mockResolvedValue({
      artists: [{ id: 7, name: "Lena Osk", albumCount: 2, trackCount: 9, artworkId: null }],
      albums: [],
      tracks: [],
    });
    render(<LibraryScreen {...base} query="lena" />);
    expect(await screen.findByRole("heading", { name: "Artists" })).toBeTruthy();
    expect(screen.queryByRole("tablist")).toBeNull();
    expect(invoke).toHaveBeenCalledWith("api_get", { path: "search?q=lena" });
  });
});

it("shows embedded recording identifiers, edition tags, credits and partial ReplayGain", async () => {
  const { trackDetails } = await import("./ItemMenu");
  const { TrackDetails } = await import("@tonearm/design");
  const details = trackDetails({
    ...track(4, "A song", "04.flac", 4),
    composer: "Amelia",
    musicbrainzRecordingId: "recording-id",
    musicbrainzReleaseId: "release-id",
    recordingTags: {
      producer: "Drew",
      label: "Carousel",
      catalogNumber: "C-42",
      isrc: "GBXYZ2400001",
    },
    acoustidId: "acoustid-track-id",
    hasAcoustidFingerprint: true,
    replayGain: { trackGain: -2.3, albumGain: null, trackPeak: null, albumPeak: null },
  });
  render(<TrackDetails details={details} />);
  for (const name of [
    "Amelia",
    "Drew",
    "Carousel",
    "C-42",
    "GBXYZ2400001",
    "recording-id",
    "release-id",
    "acoustid-track-id",
    "In file",
    "2.30 dB",
  ]) {
    expect(screen.getByText(name, { exact: false })).toBeTruthy();
  }
  expect(screen.queryByText("Album gain")).toBeNull();
});
