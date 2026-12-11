import { afterEach, describe, expect, it, vi } from "vitest";
import { NoticeStore, playbackNotice } from "./notices";

afterEach(() => vi.useRealTimers());

describe("notices", () => {
  it("replaces a notice with the same id, keeps three, and dismisses on its own", () => {
    vi.useFakeTimers();
    const store = new NoticeStore();
    store.show({ id: "a", message: "One" });
    store.show({ id: "a", message: "One again" });
    expect(store.getSnapshot().map((n) => n.message)).toEqual(["One again"]);
    for (const id of ["b", "c", "d"]) store.show({ id, message: id });
    expect(store.getSnapshot().map((n) => n.id)).toEqual(["b", "c", "d"]);
    vi.advanceTimersByTime(5000);
    expect(store.getSnapshot()).toEqual([]);
  });

  it("keeps problems longer", () => {
    vi.useFakeTimers();
    const store = new NoticeStore();
    store.show({ id: "p", tone: "problem", message: "Failed" });
    vi.advanceTimersByTime(5000);
    expect(store.getSnapshot()).toHaveLength(1);
    vi.advanceTimersByTime(3000);
    expect(store.getSnapshot()).toHaveLength(0);
  });

  it("words an unreachable server plainly", () => {
    expect(playbackNotice("couldn't read the audio: Can't reach the server: timeout").message).toBe(
      "Couldn't play this track: the server can't be reached.",
    );
    expect(playbackNotice("Unsupported format").message).toBe("Unsupported format");
  });
});
