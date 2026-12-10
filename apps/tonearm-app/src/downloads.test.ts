import { describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { DownloadStore, entryDone, type DownloadEntry } from "./downloads";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), convertFileSrc: () => "" }));
const entry: DownloadEntry = {
  key: "album:1",
  kind: "album",
  title: "Lossless",
  subtitle: "",
  seed: "",
  artworkId: null,
  addedAt: 0,
  state: "downloading",
  failure: null,
  tracks: [{ id: 1, artist: "", title: "Track", bytes: 1000 }],
};
describe("native download state", () => {
  it("only marks files published by the engine and keeps the marks through progress updates", () => {
    const store = new DownloadStore("library");
    const s = { ...store.getSnapshot(), entries: [entry], partial: { id: 1, bytes: 400 } };
    store.receive(s);
    const marks = store.getMarks();
    expect(entryDone(entry, s)).toBe(400);
    store.receive({ ...s, partial: { id: 1, bytes: 850 } });
    expect(store.getMarks()).toBe(marks);
    store.receive({
      ...s,
      entries: [{ ...entry, state: "done" }],
      partial: null,
      stored: { 1: 1000 },
    });
    expect(store.getMarks().tracks.has(1)).toBe(true);
    expect(store.getMarks().done.has("album:1")).toBe(true);
  });
  it("ignores an older response after a newer catalog arrives", async () => {
    const store = new DownloadStore("one");
    let finish!: (v: unknown) => void;
    vi.mocked(invoke).mockImplementationOnce(
      () =>
        new Promise((r) => {
          finish = r;
        }),
    );
    const first = store.refresh();
    vi.mocked(invoke).mockResolvedValueOnce({ ...store.getSnapshot(), paused: true });
    await store.refresh();
    finish({ ...store.getSnapshot(), paused: false });
    await first;
    expect(store.getSnapshot().paused).toBe(true);
    expect(invoke).toHaveBeenCalledWith("downloads_state", { account: "one" });
  });
});
