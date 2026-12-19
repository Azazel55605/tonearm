import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Track } from "./bridge";
import type { Playlist, Send } from "./playlists";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

const { DownloadStore, DownloadsStoreProvider } = await import("./downloads");
const { NoticeProvider, NoticeStore } = await import("./notices");
const { PlaylistProvider, PlaylistStore, makePlaylistApi } = await import("./playlists");
const {
  PlaylistActionsHost,
  PlaylistScreen,
  PlaylistsScreen,
  addedText,
  splitByScope,
  usePlaylistActions,
} = await import("./PlaylistsUi");

afterEach(cleanup);

const ref = { id: 1, name: "Kito & Rhee" };
const track = (id: number) =>
  ({
    id,
    title: `Track ${id}`,
    artist: ref,
    album: ref,
    albumArtist: ref,
    durationMs: 60_000,
    artworkId: null,
  }) as Track;

function playlist(id: string, name: string, ids: number[]): Playlist {
  return {
    id,
    name,
    description: "",
    trackCount: ids.length,
    durationMs: ids.length * 60_000,
    artworkIds: [],
    updatedAt: 1,
    entries: ids.map((t) => ({ entryId: `e${t}`, trackId: t, track: track(t) })),
  };
}

/** jsdom has no showModal, so find a dialog by its title. */
function dialogTitled(title: string): HTMLElement {
  const found = [...document.querySelectorAll("dialog")].find((d) =>
    d.textContent?.includes(title),
  );
  if (!(found instanceof HTMLElement)) throw new Error(`no dialog titled ${title}`);
  return found;
}

function setup(children: ReactNode, lists: Playlist[] = [], fail = false) {
  const requests: [string, string, unknown][] = [];
  const send = vi.fn(async (method: string, path: string, body?: unknown) => {
    requests.push([method, path, body]);
    if (fail) throw new Error("Can't reach the server");
    if (method === "GET" && path === "playlists") return lists;
    const target = lists.find((l) => path.startsWith(`playlists/${l.id}`)) ?? lists[0];
    if (path.endsWith("/tracks")) return { playlist: target, added: 2, skipped: 1 };
    return target;
  }) as unknown as Send;
  const store = new PlaylistStore({ server: makePlaylistApi(send), device: makePlaylistApi(send) });
  const notices = new NoticeStore();
  const downloads = new DownloadStore("test");
  render(
    <NoticeProvider value={notices}>
      <DownloadsStoreProvider value={downloads}>
        <PlaylistProvider value={store}>
          <PlaylistActionsHost sheet={false}>{children}</PlaylistActionsHost>
        </PlaylistProvider>
      </DownloadsStoreProvider>
    </NoticeProvider>,
  );
  return { requests, notices, store };
}

describe("playlist screens", () => {
  it("says how to make a playlist when there are none", async () => {
    setup(<PlaylistsScreen scope="server" editable mobile={false} onOpen={vi.fn()} />);
    expect(await screen.findByText("No playlists yet")).toBeTruthy();
    expect(screen.getByRole("button", { name: "New playlist" })).toBeTruthy();
  });

  it("can't make server playlists offline", async () => {
    setup(<PlaylistsScreen scope="server" editable={false} mobile={false} onOpen={vi.fn()} />, [
      playlist("1", "Road trip", [1]),
    ]);
    expect(await screen.findByText("Road trip")).toBeTruthy();
    expect(screen.getByRole("button", { name: "New playlist" }).hasAttribute("disabled")).toBe(
      true,
    );
  });

  it("marks tracks that can't play offline and plays the rest", async () => {
    const onPlay = vi.fn();
    const p = playlist("1", "Road trip", [1, 2]);
    p.entries.push({ entryId: "gone", trackId: 9, track: null });
    setup(
      <PlaylistScreen
        scope="server"
        summary={p}
        editable
        offline={false}
        mobile={false}
        onPlay={onPlay}
        onBack={vi.fn()}
      />,
      [p],
    );
    expect(await screen.findByText("Unavailable track")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    expect(onPlay).toHaveBeenCalledWith([track(1), track(2)], 0);
    expect(
      screen.getByRole("button", { name: "Remove Unavailable track from Road trip" }),
    ).toBeTruthy();
  });
});

function AddButton({ tracks }: { tracks: Track[] }) {
  const actions = usePlaylistActions();
  return (
    <button type="button" onClick={() => actions?.addTracks(tracks)}>
      Add
    </button>
  );
}

describe("adding to a playlist", () => {
  it("picks a playlist and says what was added", async () => {
    const { requests, notices } = setup(<AddButton tracks={[track(1), track(2), track(3)]} />, [
      playlist("1", "Road trip", [3]),
    ]);
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    const picker = dialogTitled("Add 3 tracks to playlist");
    fireEvent.click(await within(picker).findByRole("button", { name: /Road trip/, hidden: true }));
    await act(async () => {});
    expect(requests).toContainEqual(["POST", "playlists/1/tracks", { trackIds: [1, 2, 3] }]);
    expect(notices.getSnapshot()[0]?.message).toBe(
      "Added 2 tracks to Road trip · 1 was already there",
    );
  });

  it("names a new playlist before making it", async () => {
    const { requests } = setup(<AddButton tracks={[track(1)]} />, [playlist("1", "Mix", [1])]);
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    fireEvent.click(
      within(dialogTitled("Add to playlist")).getByRole("button", {
        name: "New playlist…",
        hidden: true,
      }),
    );
    const form = dialogTitled("New playlist");
    fireEvent.click(
      within(form).getByRole("button", { name: "Make playlist with 1 track", hidden: true }),
    );
    expect(within(form).getByText("Give the playlist a name.")).toBeTruthy();
    fireEvent.change(within(form).getByLabelText("Name"), { target: { value: " Mix " } });
    fireEvent.submit(form.querySelector("form") as HTMLFormElement);
    await act(async () => {});
    expect(requests).toContainEqual([
      "POST",
      "playlists",
      { name: "Mix", description: "", trackIds: [1] },
    ]);
  });
});

describe("wording", () => {
  it("says what was added", () => {
    expect(addedText("Mix", 1, 0)).toBe("Added 1 track to Mix");
    expect(addedText("Mix", 0, 1)).toBe("It's already in Mix");
    expect(addedText("Mix", 0, 3)).toBe("They're already in Mix");
  });
  it("keeps a playlist to one library", () => {
    const mixed = [track(1), track(-2), track(3)];
    expect(splitByScope(mixed)).toMatchObject({ scope: "server", left: 1 });
    expect(splitByScope([track(-1)]).scope).toBe("device");
  });
});

describe("shared playlists", () => {
  it("leaves playlists you can only view out of Add to playlist", async () => {
    setup(<AddButton tracks={[track(1)]} />, [
      { ...playlist("1", "Mine", []), role: "owner" },
      { ...playlist("2", "Sam's", []), role: "viewer", ownerName: "Sam" },
      { ...playlist("3", "Ours", []), role: "editor", ownerName: "Sam" },
    ]);
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    const dialog = await vi.waitFor(() => {
      const d = dialogTitled("Add to playlist");
      if (!d.textContent?.includes("Mine")) throw new Error("not loaded");
      return d;
    });
    expect(dialog.textContent).not.toContain("Sam's");
    expect(dialog.textContent).toContain("Ours");
  });

  it("shows a viewer who shared it, without reordering or removing", async () => {
    const p = { ...playlist("1", "Sam's", [1, 2]), role: "viewer" as const, ownerName: "Sam" };
    setup(
      <PlaylistScreen
        scope="server"
        summary={p}
        editable
        offline={false}
        mobile={false}
        onPlay={vi.fn()}
        onBack={vi.fn()}
      />,
      [p],
    );
    expect(await screen.findByText("Shared by Sam · View only")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Remove Track 1/ })).toBeNull();
    expect(screen.queryByRole("button", { name: "Share" })).toBeNull();
  });

  it("lets the owner share by username and keeps the owner row fixed", async () => {
    const p = { ...playlist("1", "Road trip", [1]), role: "owner" as const, memberCount: 1 };
    let members = [
      { userId: 1, username: "me", name: "Me", role: "owner" },
      { userId: 2, username: "sam", name: "Sam", role: "viewer" },
    ];
    const requests: [string, string, unknown][] = [];
    const send = vi.fn(async (method: string, path: string, body?: unknown) => {
      requests.push([method, path, body]);
      if (path === "playlists") return [p];
      if (path.endsWith("/members")) {
        if (method === "PUT") {
          const b = body as { username: string; role: string };
          members = [...members, { userId: 3, username: b.username, name: "Ana", role: b.role }];
        }
        return members;
      }
      return p;
    }) as unknown as Send;
    const store = new PlaylistStore({
      server: makePlaylistApi(send),
      device: makePlaylistApi(send),
    });
    render(
      <NoticeProvider value={new NoticeStore()}>
        <DownloadsStoreProvider value={new DownloadStore("test")}>
          <PlaylistProvider value={store}>
            <PlaylistActionsHost sheet={false}>
              <PlaylistScreen
                scope="server"
                summary={p}
                editable
                offline={false}
                mobile={false}
                onPlay={vi.fn()}
                onBack={vi.fn()}
              />
            </PlaylistActionsHost>
          </PlaylistProvider>
        </DownloadsStoreProvider>
      </NoticeProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Share" }));
    const dialog = await vi.waitFor(() => {
      const d = dialogTitled("Share Road trip");
      if (!d.textContent?.includes("Sam")) throw new Error("not loaded");
      return d;
    });
    expect(dialog.textContent).toContain("Owner");
    expect(dialog.querySelector('[aria-label="Remove Me"]')).toBeNull();
    expect(dialog.querySelector('[aria-label="Remove Sam"]')).toBeTruthy();
    fireEvent.change(dialog.querySelector("input") as HTMLInputElement, {
      target: { value: " ana " },
    });
    fireEvent.submit(dialog.querySelector("form") as HTMLFormElement);
    await vi.waitFor(() =>
      expect(requests).toContainEqual([
        "PUT",
        "playlists/1/members",
        { username: "ana", role: "viewer" },
      ]),
    );
    await vi.waitFor(() => expect(dialog.textContent).toContain("Ana"));
  });
});
