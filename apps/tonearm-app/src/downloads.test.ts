import { describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { DownloadStore, entryDone, type DownloadEntry } from "./downloads";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), convertFileSrc: () => "" }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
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
  it("previews, saves and disables dynamic downloads for this account", async () => {
    const store = new DownloadStore("account");
    const policy = {
      budgetBytes: 2_000_000_000,
      sources: { favourites: "original", recent: "192" },
      network: "unmetered",
      chargingOnly: true,
    } as const;
    vi.mocked(invoke).mockResolvedValueOnce({ kept: 5 });
    expect(await store.previewDynamic(policy)).toEqual({ kept: 5 });
    expect(invoke).toHaveBeenLastCalledWith("downloads_preview_dynamic", {
      account: "account",
      policy,
    });
    vi.mocked(invoke).mockResolvedValue(store.getSnapshot());
    await store.setDynamic(policy);
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account: "account",
      action: { kind: "setDynamic", policy },
    });
    await store.pinDynamic(5);
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account: "account",
      action: { kind: "pinDynamic", id: 5 },
    });
    await store.setDynamic(null);
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account: "account",
      action: { kind: "clearDynamic" },
    });
    vi.mocked(invoke).mockReset();
  });
  it("only refreshes once after background transfers and merges rapid changes", async () => {
    vi.useFakeTimers();
    const visibility = vi.spyOn(document, "visibilityState", "get");
    const store = new DownloadStore("library");
    vi.mocked(invoke).mockResolvedValue(store.getSnapshot());
    const stop = store.start();
    try {
      await vi.advanceTimersByTimeAsync(0);
      const onChange = vi
        .mocked(listen)
        .mock.calls.find(([event]) => event === "downloads-changed")?.[1];
      if (!onChange) throw new Error("Missing download subscription");
      const changed = () => onChange({ event: "downloads-changed", id: 1, payload: "library" });
      vi.mocked(invoke).mockClear();
      visibility.mockReturnValue("hidden");
      changed();
      await vi.advanceTimersByTimeAsync(10000);
      expect(invoke).not.toHaveBeenCalled();
      visibility.mockReturnValue("visible");
      document.dispatchEvent(new Event("visibilitychange"));
      await vi.advanceTimersByTimeAsync(300);
      expect(invoke).toHaveBeenCalledTimes(1);
      changed();
      changed();
      await vi.advanceTimersByTimeAsync(300);
      expect(invoke).toHaveBeenCalledTimes(2);
    } finally {
      stop();
      vi.mocked(invoke).mockReset();
      visibility.mockRestore();
      vi.useRealTimers();
    }
  });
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

it("marks all children of a completed folder, excluding similar siblings and other roots", async () => {
  const { folderSaved } = await import("./downloads");
  const marks = { done: new Set(["folder:4:R&B/Live"]), tracks: new Set<number>() };
  expect(folderSaved(marks, { rootId: 4, path: "R&B/Live/2001/Extras" })).toBe(true);
  expect(folderSaved(marks, { rootId: 4, path: "R&B/Live albums" })).toBe(false);
  expect(folderSaved(marks, { rootId: 5, path: "R&B/Live/2001" })).toBe(false);
});

it("resyncs when the saved server returns and never polls in offline mode", async () => {
  vi.useFakeTimers();
  const { ConnectionMonitor } = await import("./connection");
  const store = new DownloadStore("library");
  const monitor = new ConnectionMonitor(async () => "online");
  const stop = store.watch(monitor);
  try {
    await monitor.tryNow();
    expect(invoke).toHaveBeenCalledWith("downloads_sync", { account: "library", force: false });
    vi.mocked(invoke).mockClear();
    const settings = store.getSnapshot().settings;
    store.receive({ ...store.getSnapshot(), settings: { ...settings, offlineMode: true } });
    await vi.advanceTimersByTimeAsync(180000);
    expect(invoke).not.toHaveBeenCalled();
    store.receive({ ...store.getSnapshot(), settings: { ...settings, offlineMode: false } });
    await monitor.tryNow();
    expect(invoke).toHaveBeenCalledTimes(1);
  } finally {
    stop();
    vi.useRealTimers();
  }
});
