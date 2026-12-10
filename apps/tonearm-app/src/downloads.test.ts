import { describe, expect, it } from "vitest";
import type { Track } from "./bridge";
import { DownloadStore, entryDone, type EntryInfo } from "./downloads";

const MB = 1_000_000;

function track(id: number, bytes = 3 * MB): Track {
  return {
    id,
    title: `Track ${id}`,
    artist: { id: 1, name: "Kito & Rhee" },
    album: { id: 7, name: "Slow Signal" },
    albumArtist: { id: 1, name: "Kito & Rhee" },
    trackNumber: id,
    discNumber: null,
    year: null,
    genre: null,
    durationMs: 1000,
    startMs: 0,
    endMs: null,
    format: {
      codec: "flac",
      sampleRate: null,
      bitDepth: null,
      channels: null,
      bitrateKbps: null,
      lossless: true,
    },
    fileSize: bytes,
    fileName: `${id}.flac`,
    artworkId: null,
  };
}

const info = (key: string): EntryInfo => ({
  key,
  kind: "album",
  title: key,
  subtitle: "",
  artworkId: null,
  seed: key,
});

class MemoryStorage {
  data = new Map<string, string>();
  getItem = (k: string) => this.data.get(k) ?? null;
  setItem = (k: string, v: string) => void this.data.set(k, v);
}

/** A store that only moves when the test ticks it (6 MB a second). */
const store = (storage: MemoryStorage | null = null) => new DownloadStore(storage, false);

describe("downloads", () => {
  it("downloads an entry track by track until it's done", () => {
    const s = store();
    s.add(info("album:7"), [track(1), track(2)]);
    expect(s.entry("album:7")?.state).toBe("waiting");
    s.tick(250); // 1.5 MB of the first track
    expect(s.entry("album:7")?.state).toBe("downloading");
    const entry = s.entry("album:7");
    expect(entry && entryDone(entry, s.getSnapshot())).toBe(1.5 * MB);
    s.tick(1000);
    expect(s.entry("album:7")?.state).toBe("done");
    expect(s.getMarks().tracks).toEqual(new Set([1, 2]));
    expect(s.getMarks().done.has("album:7")).toBe(true);
  });

  it("downloads one entry at a time, oldest first", () => {
    const s = store();
    s.add(info("a"), [track(1)]);
    s.add(info("b"), [track(2)]);
    s.tick(250);
    expect(s.entry("a")?.state).toBe("downloading");
    expect(s.entry("b")?.state).toBe("waiting");
  });

  it("stores shared tracks once and keeps them while another entry needs them", () => {
    const s = store();
    s.add(info("album"), [track(1), track(2)]);
    s.tick(2000);
    s.add(info("track"), [track(2)]);
    s.tick(250);
    // Already stored, so it's done without downloading again.
    expect(s.entry("track")?.state).toBe("done");
    s.remove("album");
    expect(s.getMarks().tracks).toEqual(new Set([2]));
  });

  it("pauses, resumes and pauses everything", () => {
    const s = store();
    s.add(info("a"), [track(1)]);
    s.tick(250);
    s.pause("a");
    s.tick(5000);
    expect(s.entry("a")?.state).toBe("paused");
    s.resume("a");
    s.setPaused(true);
    s.tick(5000);
    expect(s.entry("a")?.state).toBe("waiting");
    s.setPaused(false);
    s.tick(1000);
    expect(s.entry("a")?.state).toBe("done");
  });

  it("retries a failed entry", () => {
    const s = store();
    s.add(info("a"), [track(1)]);
    s.fail("a", 1, "The server stopped responding.");
    expect(s.entry("a")?.failure).toEqual({ tracks: 1, reason: "The server stopped responding." });
    s.retry("a");
    s.tick(1000);
    expect(s.entry("a")?.state).toBe("done");
  });

  it("refuses a download that goes over the storage limit", () => {
    const s = store();
    s.setSettings({ limitBytes: 5 * MB });
    expect(s.add(info("a"), [track(1)])).toBeNull();
    expect(s.add(info("b"), [track(2)])).toBe(
      "Not enough room under your 5 MB limit: this needs 3 MB and 2 MB is left.",
    );
    expect(s.entry("b")).toBeUndefined();
  });

  it("remembers downloads between starts", () => {
    const storage = new MemoryStorage();
    const first = store(storage);
    first.add(info("a"), [track(1), track(2)]);
    first.tick(700); // the first track and part of the second
    const again = store(storage);
    expect(again.entry("a")?.state).toBe("waiting");
    expect(again.getMarks().tracks).toEqual(new Set([1]));
  });

  it("keeps the same marks while only progress changes", () => {
    const s = store();
    s.add(info("a"), [track(1, 10 * MB)]);
    s.tick(100);
    const marks = s.getMarks();
    s.tick(100);
    expect(s.getMarks()).toBe(marks);
  });
});
