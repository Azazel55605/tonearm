import { describe, expect, it, vi } from "vitest";
import type { Track } from "./bridge";
import {
  PlaylistStore,
  canEdit,
  canManage,
  makePlaylistApi,
  roleOf,
  sharingText,
  playableTracks,
  playlistLength,
  type Playlist,
  type Send,
} from "./playlists";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), convertFileSrc: (p: string) => p }));

const ref = { id: 1, name: "Artist" };
const track = (id: number) =>
  ({ id, title: `T${id}`, artist: ref, album: ref, albumArtist: ref, durationMs: 1000 }) as Track;

function playlist(id: string, trackIds: number[]): Playlist {
  return {
    id,
    name: `List ${id}`,
    description: "",
    trackCount: trackIds.length,
    durationMs: trackIds.length * 1000,
    artworkIds: [],
    updatedAt: 1,
    entries: trackIds.map((t) => ({ entryId: `e${t}`, trackId: t, track: track(t) })),
  };
}

/** A send that serves one playlist and records requests. */
function fakeServer(start: Playlist) {
  let p = start;
  const calls: [string, string, unknown][] = [];
  const send = vi.fn(async (method: string, path: string, body?: unknown) => {
    calls.push([method, path, body]);
    if (method === "GET" && path === "playlists") return [p];
    if (method === "PUT") {
      const ids = (body as { entryIds: string[] }).entryIds;
      p = { ...p, entries: ids.flatMap((id) => p.entries.filter((e) => e.entryId === id)) };
      return p;
    }
    return p;
  });
  return { send: send as unknown as Send, calls };
}

class Memory {
  data = new Map<string, string>();
  getItem = (k: string) => this.data.get(k) ?? null;
  setItem = (k: string, v: string) => void this.data.set(k, v);
}

describe("playlist requests", () => {
  it("uses the documented paths", async () => {
    const { send, calls } = fakeServer(playlist("a b", [1]));
    const api = makePlaylistApi(send);
    await api.add("a b", [3]);
    await api.reorder("a b", ["e1"], 23);
    await api.remove("a b", ["e1"]);
    expect(calls).toEqual([
      ["POST", "playlists/a%20b/tracks", { trackIds: [3] }],
      ["PUT", "playlists/a%20b/order", { entryIds: ["e1"], expectedUpdatedAt: 23 }],
      ["POST", "playlists/a%20b/tracks/remove", { entryIds: ["e1"] }],
    ]);
  });
});

describe("PlaylistStore", () => {
  it("shows the saved copy of server playlists when the server can't be reached", async () => {
    const memory = new Memory();
    const { send } = fakeServer(playlist("1", [1, 2]));
    const online = new PlaylistStore(
      { server: makePlaylistApi(send), device: makePlaylistApi(send) },
      memory,
    );
    await online.refresh("server");
    await online.load("server", "1");

    const failing: Send = () => Promise.reject(new Error("Can't reach the server"));
    const offline = new PlaylistStore(
      { server: makePlaylistApi(failing), device: makePlaylistApi(failing) },
      memory,
    );
    await offline.refresh("server");
    expect(offline.scope("server")).toMatchObject({ stale: true, error: null });
    expect(offline.scope("server").list?.map((p) => p.id)).toEqual(["1"]);
    await offline.load("server", "1");
    expect(offline.view("server", "1").data?.entries).toHaveLength(2);
    expect(offline.view("server", "1").stale).toBe(true);

    // Device playlists are never saved as a copy: an error is an error.
    await offline.refresh("device");
    expect(offline.scope("device").error).toBe("Can't reach the server");
  });

  it("moves at once and keeps the server's order", async () => {
    const { send } = fakeServer(playlist("1", [1, 2, 3]));
    const store = new PlaylistStore({
      server: makePlaylistApi(send),
      device: makePlaylistApi(send),
    });
    await store.load("server", "1");
    const moving = store.move("server", "1", 0, 2);
    expect(store.view("server", "1").data?.entries.map((e) => e.trackId)).toEqual([2, 3, 1]);
    await moving;
    expect(store.view("server", "1").data?.entries.map((e) => e.trackId)).toEqual([2, 3, 1]);
  });

  it("puts back the old order when a move fails", async () => {
    const { send } = fakeServer(playlist("1", [1, 2]));
    const store = new PlaylistStore({
      server: makePlaylistApi(send),
      device: makePlaylistApi(send),
    });
    await store.load("server", "1");
    (send as unknown as ReturnType<typeof vi.fn>).mockRejectedValueOnce(new Error("no"));
    await expect(store.move("server", "1", 0, 1)).rejects.toThrow("no");
    expect(store.view("server", "1").data?.entries.map((e) => e.trackId)).toEqual([1, 2]);
  });

  it("puts a changed playlist first and forgets a deleted one", async () => {
    const memory = new Memory();
    const { send } = fakeServer(playlist("2", [1]));
    const store = new PlaylistStore(
      { server: makePlaylistApi(send), device: makePlaylistApi(send) },
      memory,
    );
    await store.refresh("server");
    await store.create("server", "List 2");
    expect(store.scope("server").list?.map((p) => p.id)).toEqual(["2"]);
    await store.delete("server", "2");
    expect(store.scope("server").list).toEqual([]);
    expect(JSON.parse(memory.data.get("tonearm.playlists") ?? "")).toEqual({
      list: [],
      details: {},
    });
  });

  it("without a server only device playlists are available", async () => {
    const { send } = fakeServer(playlist("1", [1]));
    const store = new PlaylistStore({ server: null, device: makePlaylistApi(send) });
    expect(store.available("server")).toBe(false);
    await expect(store.create("server", "x")).rejects.toThrow("Connect to a server");
  });
});

describe("helpers", () => {
  it("plays only tracks that exist and can be played", () => {
    const p = playlist("1", [1, 2, 3]);
    p.entries[1] = { entryId: "gone", trackId: 9, track: null };
    expect(playableTracks(p, (t) => t.id !== 3).map((t) => t.id)).toEqual([1]);
  });
  it("writes lengths plainly", () => {
    expect(playlistLength(20_000)).toBe("under a minute");
    expect(playlistLength(45 * 60_000)).toBe("45 min");
    expect(playlistLength(120 * 60_000)).toBe("2 h");
    expect(playlistLength(135 * 60_000)).toBe("2 h 15 min");
  });
});

describe("shared playlists", () => {
  it("keeps the role, owner and member count in summaries and the saved copy", async () => {
    const shared = {
      ...playlist("s", [1]),
      role: "editor" as const,
      ownerName: "Sam",
      memberCount: 2,
    };
    const { send } = fakeServer(shared);
    const memory = new Memory();
    const store = new PlaylistStore(
      { server: makePlaylistApi(send), device: makePlaylistApi(send) },
      memory,
    );
    await store.update("server", "s", { name: "Renamed" });
    expect(store.scope("server").list?.[0]).toMatchObject({
      role: "editor",
      ownerName: "Sam",
      memberCount: 2,
    });
    const saved = JSON.parse(memory.data.get("tonearm.playlists") ?? "") as { list: unknown[] };
    expect(saved.list[0]).toMatchObject({ role: "editor", ownerName: "Sam", memberCount: 2 });
  });

  it("reads missing sharing fields as a private playlist of your own", () => {
    const p = playlist("1", []);
    expect(roleOf(p)).toBe("owner");
    expect(canEdit(p)).toBe(true);
    expect(canManage(p)).toBe(true);
    expect(sharingText(p)).toBe("");
    expect(canEdit({ role: "viewer" })).toBe(false);
    expect(canManage({ role: "editor" })).toBe(false);
    expect(sharingText({ role: "viewer", ownerName: "Sam" })).toBe("Shared by Sam · View only");
    expect(sharingText({ role: "owner", memberCount: 1 })).toBe("Shared with 1 person");
  });

  it("uses the membership paths", async () => {
    const calls: [string, string, unknown][] = [];
    const api = makePlaylistApi((async (m: string, p: string, b?: unknown) => {
      calls.push([m, p, b]);
      return [];
    }) as unknown as Send);
    await api.members("abc");
    await api.share("abc", "sam", "editor");
    await api.unshare("abc", 7);
    expect(calls).toEqual([
      ["GET", "playlists/abc/members", undefined],
      ["PUT", "playlists/abc/members", { username: "sam", role: "editor" }],
      ["DELETE", "playlists/abc/members/7", undefined],
    ]);
  });

  it("reloads after a failed reorder instead of replaying the old order", async () => {
    const theirs = playlist("1", [3, 2, 1]);
    let gets = 0;
    const send = vi.fn(async (method: string, path: string) => {
      if (method === "PUT") throw new Error("The playlist changed. Reload it.");
      if (method === "GET" && path === "playlists") return [theirs];
      gets++;
      return gets === 1 ? playlist("1", [1, 2, 3]) : theirs;
    }) as unknown as Send;
    const store = new PlaylistStore({
      server: makePlaylistApi(send),
      device: makePlaylistApi(send),
    });
    await store.load("server", "1");
    await expect(store.move("server", "1", 0, 2)).rejects.toThrow("changed");
    expect(store.view("server", "1").data?.entries.map((e) => e.trackId)).toEqual([3, 2, 1]);
  });

  it("forgets a playlist that's no longer shared", async () => {
    const memory = new Memory();
    let shared = true;
    const p = { ...playlist("1", [1]), role: "viewer" as const };
    const send = vi.fn(async (method: string, path: string) => {
      if (path === "playlists") return shared ? [p] : [];
      if (shared) return p;
      throw new Error("Playlist not found.");
    }) as unknown as Send;
    const store = new PlaylistStore(
      { server: makePlaylistApi(send), device: makePlaylistApi(send) },
      memory,
    );
    await store.refresh("server");
    await store.load("server", "1");
    shared = false;
    await store.load("server", "1");
    expect(store.view("server", "1").gone).toBe(true);
    expect(store.scope("server").list).toEqual([]);
    expect(JSON.parse(memory.data.get("tonearm.playlists") ?? "")).toEqual({
      list: [],
      details: {},
    });
  });

  it("keeps the saved copy when the server can't be reached", async () => {
    const memory = new Memory();
    let online = true;
    const p = playlist("1", [1]);
    const send = vi.fn(async (_m: string, path: string) => {
      if (!online) throw new Error("Can't reach the server: offline");
      return path === "playlists" ? [p] : p;
    }) as unknown as Send;
    const store = new PlaylistStore(
      { server: makePlaylistApi(send), device: makePlaylistApi(send) },
      memory,
    );
    await store.load("server", "1");
    online = false;
    await store.load("server", "1");
    expect(store.view("server", "1").stale).toBe(true);
    expect(store.view("server", "1").gone).toBeFalsy();
  });

  it("leaves with your own account ID", async () => {
    const calls: string[] = [];
    const p = { ...playlist("1", [1]), role: "editor" as const };
    const send = vi.fn(async (method: string, path: string) => {
      calls.push(`${method} ${path}`);
      return path === "playlists" ? [] : null;
    }) as unknown as Send;
    const store = new PlaylistStore({
      server: makePlaylistApi(send),
      device: makePlaylistApi(send),
    });
    store["scopes"].server = { list: [p], error: null, stale: false };
    await store.leave("1", 42);
    expect(calls[0]).toBe("DELETE playlists/1/members/42");
    expect(store.scope("server").list).toEqual([]);
  });
});
