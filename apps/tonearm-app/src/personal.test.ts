import { describe, expect, it, vi } from "vitest";
import { personal, reviewedIds, type Review } from "./personal";
import type { Send } from "./playlists";

describe("personal library requests", () => {
  const review: Review = {
    entries: [
      { path: "one.wav", status: "matched", candidates: [-1], startMs: null, more: false },
      { path: "other.wav", status: "missing", candidates: [], startMs: null, more: false },
      { path: "one.wav", status: "duplicate", candidates: [-1], startMs: null, more: false },
    ],
  };
  it("requires a review before creating a playlist and preserves order", async () => {
    const send = vi.fn(async () => null);
    const api = personal("device", send as Send);
    expect(() => api.importPlaylist("Album", review, new Map())).toThrow("skip each");
    expect(send).not.toHaveBeenCalled();
    expect(reviewedIds(review, new Map([[1, null]]))).toEqual([-1]);
    await api.importPlaylist("Album", review, new Map([[1, -3]]));
    expect(send).toHaveBeenCalledWith("POST", "playlists", {
      name: "Album",
      description: "",
      trackIds: [-1, -3],
    });
  });
  it("pins a restore to the preview and keeps notes private by default", async () => {
    const send = vi.fn(async () => null);
    const api = personal("server", send as Send);
    await api.restore("abc", {
      version: 10,
      updatedAt: 30,
      name: "old",
      description: "",
      entries: [],
    });
    expect(send).toHaveBeenCalledWith("POST", "personal", {
      type: "restorePlaylist",
      playlist: "abc",
      version: 10,
      expectedUpdatedAt: 30,
    });
    const item = { kind: "track" as const, id: 5 };
    await api.saveNote(item, "Test");
    expect(send).toHaveBeenCalledWith("POST", "personal", {
      type: "saveNote",
      item,
      text: "Test",
      published: false,
    });
  });
});
