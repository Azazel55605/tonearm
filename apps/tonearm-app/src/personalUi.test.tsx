import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Track } from "./bridge";
import type { personal, Folder, Inbox, PersonalNote, Review } from "./personal";
import type { Player } from "./usePlayer";
import type { Playlist } from "./playlists";

const ipc = vi.hoisted(() => ({ invoke: vi.fn(), passage: undefined as unknown }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: ipc.invoke,
  isTauri: () => true,
  convertFileSrc: (p: string) => p,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn((name: string, cb: unknown) => {
    if (name === "passage") ipc.passage = cb;
    return Promise.resolve(() => undefined);
  }),
  emit: vi.fn(),
}));

const { DownloadStore, DownloadsStoreProvider } = await import("./downloads");
const { NoticeProvider, NoticeStore } = await import("./notices");
const { PlaylistProvider, PlaylistStore, makePlaylistApi } = await import("./playlists");
const { PlaylistActionsHost, PlaylistsScreen, usePlaylistActions } = await import("./PlaylistsUi");
const { PersonalHost } = await import("./PersonalHost");
const { usePersonal } = await import("./personalTools");
const { ItemTags } = await import("./Tags");
const { NotesSection } = await import("./Notes");
const { MarksDialog, useLoop, usePlayFrom } = await import("./Marks");
const { InboxScreen, LibraryUpdatesSection } = await import("./NewMusic");
const { TrackSearch } = await import("./TrackSearch");
const { noFilters } = await import("./trackQuery");

const ref = { id: 1, name: "Kito & Rhee" };
const track = (id: number, extra: Partial<Track> = {}) =>
  ({
    id,
    title: `Track ${id}`,
    artist: ref,
    album: { id: 1, name: "Night Bus" },
    albumArtist: ref,
    durationMs: 200_000,
    artworkId: null,
    format: { codec: "flac", sampleRate: 44100, bitDepth: 16, channels: 2, lossless: true },
    ...extra,
  }) as Track;

type Api = ReturnType<typeof personal>;
type Fake = { [K in keyof Api]?: unknown };

beforeEach(() => {
  // Unknown to the types, as in the app.
  (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
  ipc.invoke.mockImplementation(() => Promise.resolve(null));
  ipc.passage = undefined;
});
afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.useRealTimers();
});

const settle = () => act(async () => void (await new Promise((r) => setTimeout(r, 0))));

/** jsdom has no showModal, so dialogs are found by their text. */
function dialogTitled(title: string): HTMLElement {
  const found = [...document.querySelectorAll("dialog")].find((d) =>
    d.textContent?.includes(title),
  );
  if (!found) throw new Error(`no dialog titled ${title}`);
  return found;
}
const button = (name: string | RegExp, within: HTMLElement = document.body) => {
  const found = [...within.querySelectorAll("button")].find((b) => {
    const label = b.getAttribute("aria-label") ?? b.textContent;
    return typeof name === "string" ? label === name : name.test(label);
  });
  if (!found) throw new Error(`no button ${String(name)}`);
  return found;
};

function setup(children: ReactNode, api: Fake, signedIn = true, detail?: () => Playlist) {
  const send = vi.fn((_: string, path: string) =>
    Promise.resolve(path === "playlists" ? lists : (detail?.() ?? null)),
  );
  const store = new PlaylistStore({
    server: makePlaylistApi(send as never),
    device: makePlaylistApi(send as never),
  });
  const notices = new NoticeStore();
  const view = render(
    <NoticeProvider value={notices}>
      <DownloadsStoreProvider value={new DownloadStore("test")}>
        <PlaylistProvider value={store}>
          <PersonalHost signedIn={signedIn} sheet={false} make={() => api as unknown as Api}>
            <PlaylistActionsHost sheet={false}>{children}</PlaylistActionsHost>
          </PersonalHost>
        </PlaylistProvider>
      </DownloadsStoreProvider>
    </NoticeProvider>,
  );
  return { notices, store, ...view };
}

const lists = [
  { id: "p1", name: "Road trip", role: "owner" },
  { id: "p2", name: "Rain", role: "owner" },
].map((p) => ({
  ...p,
  description: "",
  trackCount: 1,
  durationMs: 1,
  artworkIds: [],
  updatedAt: 1,
}));

describe("tags", () => {
  it("makes a tag from what was typed, assigns it and removes it from its chip", async () => {
    const on = new Set<string>();
    const tags = [{ id: "t1", name: "Late night" }];
    const api = {
      tags: vi.fn(() => Promise.resolve(tags.map((t) => ({ ...t, on: on.has(t.id) })))),
      saveTag: vi.fn((name: string) => {
        const made = { id: "t2", name };
        tags.push(made);
        return Promise.resolve(made);
      }),
      tagItem: vi.fn((_: unknown, id: string, add: boolean) => {
        if (add) on.add(id);
        else on.delete(id);
        return Promise.resolve();
      }),
    };
    setup(<ItemTags item={{ kind: "track", id: 7 }} scope="server" title="Track 7" />, api);
    await settle();
    fireEvent.click(button("Add tag"));
    await settle();
    const sheet = dialogTitled("Tags");
    fireEvent.change(sheet.querySelector("input:not([type=checkbox])") as HTMLInputElement, {
      target: { value: " Vinyl " },
    });
    fireEvent.click(button("Make tag “Vinyl”", sheet));
    await settle();
    expect(api.saveTag).toHaveBeenCalledWith("Vinyl");
    expect(api.tagItem).toHaveBeenCalledWith({ kind: "track", id: 7 }, "t2", true);
    await settle();
    fireEvent.click(button("Remove tag Vinyl"));
    await settle();
    expect(api.tagItem).toHaveBeenLastCalledWith({ kind: "track", id: 7 }, "t2", false);
  });

  it("leaves server tags out while signed out", async () => {
    const api = { tags: vi.fn() };
    setup(<ItemTags item={{ kind: "track", id: 7 }} scope="server" title="x" />, api, false);
    await settle();
    expect(api.tags).not.toHaveBeenCalled();
  });
});

describe("notes", () => {
  const notes = (published: boolean): PersonalNote[] => [
    { mine: true, author: "me", published, text: "Mine", updatedAt: 1 },
    { mine: false, author: "Ari", published: true, text: "<b>Loud</b>", updatedAt: 1 },
  ];

  it("keeps the publishing choice, shows reviews as text and deletes with empty text", async () => {
    const saveNote = vi.fn(() => Promise.resolve());
    setup(<NotesSection item={{ kind: "album", id: 4 }} title="Night Bus" />, {
      notes: () => Promise.resolve(notes(true)),
      saveNote,
    });
    await settle();
    expect(screen.getByText("<b>Loud</b>")).toBeTruthy();
    fireEvent.click(button("Edit note"));
    const editor = dialogTitled("Edit note");
    expect(editor.querySelector<HTMLInputElement>("input[type=checkbox]")?.checked).toBe(true);
    fireEvent.click(button("Delete note", editor));
    await settle();
    expect(saveNote).toHaveBeenCalledWith({ kind: "album", id: 4 }, "", false);
  });

  it("starts private and never offers publishing for device music", async () => {
    const saveNote = vi.fn(() => Promise.resolve());
    setup(<NotesSection item={{ kind: "track", id: -4 }} title="x" />, {
      notes: () => Promise.resolve([]),
      saveNote,
    });
    await settle();
    fireEvent.click(button("Write a note"));
    const editor = dialogTitled("Write a note");
    expect(editor.querySelector("input[type=checkbox]")).toBeNull();
    fireEvent.change(editor.querySelector("textarea") as HTMLTextAreaElement, {
      target: { value: "Quiet" },
    });
    fireEvent.click(button("Save", editor));
    await settle();
    expect(saveNote).toHaveBeenCalledWith({ kind: "track", id: -4 }, "Quiet", false);
  });
});

describe("bookmarks and chapters", () => {
  it("hides an empty chapter list, saves the position and jumps", async () => {
    const saveBookmark = vi.fn(() => Promise.resolve({}));
    const onJump = vi.fn();
    ipc.invoke.mockImplementation((cmd: string) => Promise.resolve(cmd === "api_get" ? [] : null));
    setup(
      <MarksDialog
        track={track(7)}
        positionMs={65_000}
        canJump
        sheet={false}
        onJump={onJump}
        onClose={vi.fn()}
      />,
      {
        bookmarks: () => Promise.resolve([{ id: "b1", trackId: 7, positionMs: 0, name: "Intro" }]),
        saveBookmark,
      },
    );
    await settle();
    expect(document.body.textContent).not.toContain("Chapters");
    fireEvent.click(button("Bookmark 1:05"));
    fireEvent.click(button("Save bookmark"));
    await settle();
    expect(saveBookmark).toHaveBeenCalledWith(7, 65_000, "Bookmark at 1:05", undefined);
    fireEvent.click(button(/Intro$/));
    expect(onJump).toHaveBeenCalledWith(expect.objectContaining({ id: 7 }), 0);
  });
});

describe("loop markers", () => {
  const start = (native = true) =>
    renderHook(({ at, id, output }) => useLoop(track(id), native, at, output), {
      initialProps: { at: 10_000, id: 7, output: "dac" },
    });

  it("waits for B, sends the passage and follows the engine", async () => {
    const { result, rerender } = start();
    await settle();
    act(() => result.current?.onSetA());
    expect(result.current?.markers).toEqual({ a: 10, b: null });
    expect(ipc.invoke).not.toHaveBeenCalledWith("passage_set", expect.anything());
    rerender({ at: 10_050, id: 7, output: "dac" });
    act(() => result.current?.onSetB());
    expect(ipc.invoke).not.toHaveBeenCalledWith("passage_set", expect.anything());
    rerender({ at: 20_000, id: 7, output: "dac" });
    act(() => result.current?.onSetB());
    expect(ipc.invoke).toHaveBeenCalledWith("passage_set", { track: 7, range: [10_000, 20_000] });
    const engine = ipc.passage as (e: { payload: unknown }) => void;
    act(() => engine({ payload: { id: "7", a: 10_000, b: 20_000 } }));
    expect(result.current?.markers).toEqual({ a: 10, b: 20 });
    act(() => result.current?.onClear());
    expect(ipc.invoke).toHaveBeenLastCalledWith("passage_set", { track: 7, range: null });
  });

  it("drops a waiting A with its track or output", async () => {
    const { result, rerender } = start();
    await settle();
    act(() => result.current?.onSetA());
    rerender({ at: 10_000, id: 7, output: "speakers" });
    expect(result.current?.markers).toBeNull();
    rerender({ at: 10_000, id: 7, output: "dac" });
    expect(result.current?.markers).toBeNull();
  });

  it("isn't offered on receivers", () => {
    expect(start(false).result.current).toBeUndefined();
  });
});

describe("playing from a line", () => {
  it("does not seek another receiver that happens to be playing the requested track", () => {
    const seek = vi.fn();
    const playTracks = vi.fn();
    const player = (id: number) =>
      ({
        current: track(id),
        state: "playing",
        playing: true,
        error: null,
        seek,
        playTracks,
      }) as unknown as Player;
    const receiver = (id: string) => ({ kind: "connect" as const, id, device: { id, name: id } });
    const first = receiver("desktop");
    const second = receiver("tv");
    const { result, rerender } = renderHook(({ p, output }) => usePlayFrom(p, output, false), {
      initialProps: { p: player(1), output: first },
    });
    act(() => result.current([track(2)], 0, 42000));
    expect(playTracks).toHaveBeenCalledTimes(1);
    rerender({ p: player(2), output: second });
    rerender({ p: player(2), output: first });
    expect(seek).not.toHaveBeenCalled();
    act(() => result.current([track(3)], 0, 11000));
    rerender({ p: player(3), output: first });
    expect(seek).toHaveBeenCalledExactlyOnceWith(11);
  });

  it("seeks only once the new track plays, also to zero", () => {
    const seek = vi.fn();
    const playTracks = vi.fn();
    const at = (id: number, playing: boolean, stages: unknown[]) =>
      ({
        current: track(id),
        playing,
        state: playing ? "playing" : "paused",
        signalPath: { stages },
        error: null,
        seek,
        playTracks,
        playPause: vi.fn(),
      }) as unknown as Player;
    const { result, rerender } = renderHook(({ p }) => usePlayFrom(p, null, false), {
      initialProps: { p: at(1, true, [{}]) },
    });
    act(() => result.current([track(2)], 0, 0));
    expect(playTracks).toHaveBeenCalled();
    rerender({ p: at(2, true, []) });
    expect(seek).not.toHaveBeenCalled();
    rerender({ p: at(2, true, [{}]) });
    expect(seek).toHaveBeenCalledExactlyOnceWith(0);
    // Already playing: seeks at once.
    act(() => result.current([track(2)], 0, 5000));
    expect(seek).toHaveBeenLastCalledWith(5);
  });
});

describe("playlist versions", () => {
  it("only restores when the visible comparison matches the revision being replaced", async () => {
    const first = lists[0];
    if (!first) throw new Error("Missing playlist fixture.");
    const playlist = { ...first, role: "owner" as const };
    const saved = {
      version: 1,
      operation: "create",
      name: "Original",
      description: "",
      trackCount: 0,
      author: "Ada",
    };
    const preview = { ...saved, updatedAt: 3, entries: [] };
    const restore = vi.fn(async () => ({ updatedAt: 4 }));
    let updatedAt = 2;
    function History() {
      const actions = usePlaylistActions();
      return <button onClick={() => actions?.history("server", playlist)}>Versions</button>;
    }
    setup(
      <History />,
      {
        history: async () => ({ updatedAt: 2, canRestore: true, versions: [saved], next: null }),
        version: async () => preview,
        restore,
      },
      true,
      () => ({ ...playlist, updatedAt, entries: [] }),
    );
    fireEvent.click(button("Versions"));
    await settle();
    fireEvent.click(button(/Made the playlist/));
    await settle();
    expect((button("Restore") as HTMLButtonElement).disabled).toBe(true);
    updatedAt = 3;
    fireEvent.click(button("Refresh comparison"));
    await settle();
    fireEvent.click(button("Restore"));
    await settle();
    expect(restore).toHaveBeenCalledExactlyOnceWith("p1", preview);
  });
});

describe("playlist folders", () => {
  it("files playlists in sections and keeps the rest in one list", async () => {
    const folders: Folder[] = [{ id: "f1", name: "Travel", playlists: ["p1"] }];
    setup(<PlaylistsScreen scope="server" editable mobile={false} onOpen={vi.fn()} />, {
      folders: () => Promise.resolve(folders),
    });
    await settle();
    expect(document.querySelector('[aria-label="Playlists in Travel"]')?.textContent).toContain(
      "Road trip",
    );
    const rest = document.querySelector('[aria-label="Playlists without a folder"]');
    expect(rest?.textContent).toContain("Rain");
    expect(rest?.textContent).not.toContain("Road trip");
  });
});

describe("importing a playlist", () => {
  function Import() {
    const actions = usePlaylistActions();
    return <button onClick={() => actions?.import("server")}>Go</button>;
  }

  it("imports only once every unclear entry has an answer", async () => {
    const entry = { path: "", startMs: 0, more: false };
    const review: Review = {
      entries: [
        { ...entry, path: "a/One.flac", candidates: [1], status: "matched" },
        { ...entry, path: "a/One.flac", candidates: [1], status: "duplicate" },
        { ...entry, path: "a/Lost.flac", candidates: [], status: "missing" },
      ],
    };
    const importPlaylist = vi.fn<(...args: unknown[]) => Promise<unknown>>(() =>
      Promise.resolve({ id: "p1", name: "Mix", trackCount: 1 }),
    );
    setup(<Import />, { review: () => Promise.resolve(review), importPlaylist });
    await settle();
    fireEvent.click(button("Go"));
    const input = document.querySelector<HTMLInputElement>("input[type=file]");
    const file = new File(["#EXTM3U"], "Mix.m3u8");
    Object.assign(file, { arrayBuffer: () => Promise.resolve(new TextEncoder().encode("x")) });
    fireEvent.change(input as HTMLInputElement, { target: { files: [file] } });
    await settle();
    await settle();
    const confirm = button("Import") as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    fireEvent.click(button("Skip the undecided"));
    expect(document.body.textContent).toContain("1 track");
    fireEvent.click(button("Import"));
    await settle();
    expect(importPlaylist).toHaveBeenCalledTimes(1);
    const [name, , choices] = importPlaylist.mock.calls[0] as [string, Review, Map<number, null>];
    expect(name).toBe("Mix");
    expect([...choices]).toEqual([[2, null]]);
  });
});

describe("track search", () => {
  it("ignores a late reply, and plays from timed lines only", async () => {
    vi.useFakeTimers();
    const replies: ((v: unknown) => void)[] = [];
    const search = vi.fn<(...args: unknown[]) => Promise<unknown>>(
      () => new Promise((r) => replies.push(r)),
    );
    const onPlayFrom = vi.fn();
    const el = (text: string) => (
      <TrackSearch
        scope="server"
        text={text}
        filters={noFilters}
        onFilters={vi.fn()}
        currentId={null}
        onPlay={vi.fn()}
        onPlayFrom={onPlayFrom}
      />
    );
    function Host() {
      const tools = usePersonal();
      return (
        <>
          <button onClick={tools?.changed}>Again</button>
          {el("tide")}
        </>
      );
    }
    setup(<Host />, { search });
    await act(() => vi.advanceTimersByTimeAsync(300));
    fireEvent.click(button("Again"));
    await act(() => vi.advanceTimersByTimeAsync(300));
    expect(search).toHaveBeenCalledTimes(2);
    const hit = (id: number, line: string, positionMs: number | null) => ({
      track: track(id),
      lyric: { line, index: 0, positionMs },
    });
    await act(async () => {
      replies[1]?.({ items: [hit(2, "the tide", 0), hit(3, "low tide", null)], next: null });
      replies[0]?.({ items: [hit(9, "old", 0)], next: null });
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(document.body.textContent).toContain("low tide");
    expect(document.body.textContent).not.toContain("Track 9");
    expect(screen.getAllByText("Play from line")).toHaveLength(1);
    fireEvent.click(button("Play Track 2 from this line"));
    expect(onPlayFrom).toHaveBeenCalledWith([expect.anything(), expect.anything()], 0, 0);
  });
});

describe("new music", () => {
  const inbox: Inbox = {
    sources: [
      { id: 1, name: "Music" },
      { id: 2, name: "Vinyl" },
    ],
    roots: null,
    unread: 5,
    next: null,
    readThrough: 0,
    entries: [
      { first: 11, last: 20, trackCount: 3, unread: 3, addedAt: Date.now() },
      { first: 1, last: 10, trackCount: 2, unread: 2, addedAt: Date.now() - 86_400_000 },
    ],
  };

  it("marks a group and everything older read", async () => {
    const markRead = vi.fn(() => Promise.resolve());
    const set = vi.fn();
    setup(
      <InboxScreen
        scope="server"
        inbox={{ data: inbox, error: null, loading: false, reload: vi.fn(), set }}
        currentId={null}
        onPlay={vi.fn()}
        onQueue={vi.fn()}
        onSettings={vi.fn()}
      />,
      { markRead },
    );
    fireEvent.click(button(/^Mark Yesterday/));
    expect(markRead).toHaveBeenCalledWith(10);
    expect(set).toHaveBeenCalledWith(expect.objectContaining({ unread: 3, readThrough: 10 }));
    fireEvent.click(button("Mark all read"));
    expect(markRead).toHaveBeenLastCalledWith(20);
    await settle();
  });

  it("follows chosen folders and keeps the switch off when notifications are refused", async () => {
    const setSources = vi.fn(() => Promise.resolve());
    const alerts = vi.fn((on?: boolean) =>
      on
        ? Promise.reject(new Error("Allow notifications in system settings."))
        : Promise.resolve(false),
    );
    setup(<LibraryUpdatesSection scope="server" title="Server library" />, {
      inbox: () => Promise.resolve(inbox),
      setSources,
      alerts,
    });
    await settle();
    fireEvent.click(screen.getByRole("checkbox", { name: /All folders/ }));
    expect(setSources).toHaveBeenLastCalledWith([1, 2]);
    await settle();
    const notify = screen.getByRole<HTMLInputElement>("checkbox", { name: /Notify me/ });
    fireEvent.click(notify);
    await settle();
    expect(notify.checked).toBe(false);
    expect(document.body.textContent).toContain("Allow notifications in system settings.");
  });
});
