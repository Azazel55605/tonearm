import { afterEach, describe, expect, it, vi } from "vitest";
import { overallStatus } from "@tonearm/design";
import {
  PlayerError,
  candidates,
  createPlayer,
  playerApi,
  restoreSession,
  signIn,
  type RemoteState,
  type Session,
  type Track,
} from "./index";
import type { Poll } from "./connect";
import { createSessionStore } from "./session";

const session: Session = {
  context: "public-tab",
  user: { id: 4, username: "lee", displayName: null },
  audio: { flac: true, mp3: true },
};
const track: Track = {
  id: 9,
  title: "Track",
  fileName: "track.wav",
  composer: null,
  fileSize: 123,
  folder: { rootId: 1, rootName: "Music", path: "" },
  trackNumber: 1,
  discNumber: 1,
  format: {
    codec: "WAV",
    channels: 2,
    sampleRate: 48000,
    bitDepth: 24,
    bitrateKbps: null,
    lossless: true,
  },
  startMs: 0,
  endMs: null,
  durationMs: 60000,
  year: null,
  genre: null,
  hasLyrics: false,
  artist: { id: 2, name: "Artist" },
  albumArtist: { id: 2, name: "Artist" },
  album: { id: 3, name: "Album" },
};
const remote: RemoteState = {
  sessionId: "stream",
  revision: 7,
  queue: [9],
  index: 0,
  positionMs: 200,
  shuffle: false,
  repeat: "off",
  state: "paused",
  volume: 54,
  error: null,
};
const response = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });
const cleanup: (() => void)[] = [];
afterEach(() => {
  for (const f of cleanup.splice(0)) f();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function deferred<T>() {
  let resolve: (value: T) => void = () => {};
  let reject: (reason: Error) => void = () => {};
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}
function player() {
  vi.useFakeTimers();
  const audio = new Audio();
  let paused = true;
  const event = (type: string) => audio.dispatchEvent(new Event(type));
  vi.spyOn(audio, "paused", "get").mockImplementation(() => paused);
  vi.spyOn(audio, "canPlayType").mockImplementation((mime) =>
    mime.includes("alac") ? "" : "probably",
  );
  vi.spyOn(audio, "load").mockImplementation(() => {
    audio.currentTime = 0;
  });
  vi.spyOn(audio, "pause").mockImplementation(() => {
    paused = true;
  });
  const play = vi.spyOn(audio, "play").mockImplementation(async () => {
    paused = false;
  });
  const send = vi.fn<typeof fetch>(async (url) =>
    response(String(url).endsWith("/playback") ? { command: null } : remote),
  );
  const expired = vi.fn();
  const p = createPlayer(session, expired, send, audio);
  cleanup.push(p.dispose);
  const local = p.local.getSnapshot;
  return { audio, event, play, send, expired, p, local };
}

describe("browser sessions", () => {
  it("uses a separate cookie and context, with no passwords in URLs or storage", async () => {
    const send = vi.fn<typeof fetch>(async () => response(session));
    const s = await signIn("lee", "example", send);
    expect(send.mock.calls[0]).toMatchObject([
      "/api/v1/player/login",
      { method: "POST", credentials: "same-origin", headers: { "X-Tonearm-Player": "1" } },
    ]);
    const api = playerApi(s, vi.fn(), send);
    await api.library.search("A&B + C");
    expect(send.mock.calls[1]).toMatchObject([
      "/api/v1/player/search?q=A%26B+%2B+C&limit=20",
      { headers: { "X-Tonearm-Player": "public-tab" } },
    ]);
    await api.library.musicMap({ unknownOnly: true });
    await api.library.universe({ trackId: 7 });
    expect(send.mock.calls[2]).toMatchObject([
      "/api/v1/player/discovery/map",
      {
        method: "POST",
        headers: { "X-Tonearm-Player": "public-tab" },
        body: '{"unknownOnly":true}',
      },
    ]);
    expect(send.mock.calls[3]).toMatchObject([
      "/api/v1/player/discovery/universe",
      { method: "POST", headers: { "X-Tonearm-Player": "public-tab" }, body: '{"trackId":7}' },
    ]);
    expect(api.art(2)).toBe("/api/v1/player/artwork/2?size=256&context=public-tab");
    expect(api.audio(7, "original")).toBe(
      "/api/v1/player/tracks/7/audio?format=original&context=public-tab",
    );
    send.mockResolvedValueOnce(response({}, 401));
    expect(await restoreSession(send)).toBeNull();
    send.mockResolvedValueOnce(response({}, 503));
    await expect(restoreSession(send)).rejects.toMatchObject({ status: 503 });
  });
  it("drops the player and its private queue on session expiry", async () => {
    const { p, send, expired, audio, local } = player();
    await p.load([track]);
    send.mockResolvedValueOnce(response({}, 401));
    await expect(p.api.library.tracks()).rejects.toMatchObject({ status: 401 });
    expect(expired).toHaveBeenCalledOnce();
    expect(audio.getAttribute("src")).toBeNull();
    expect(local().queue).toEqual([]);
  });
  it("distinguishes a server outage from a signed-out tab", async () => {
    const send = vi
      .fn<typeof fetch>()
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce(response({}, 401));
    const store = createSessionStore(send);
    cleanup.push(store.dispose);
    await store.restore();
    expect(store.getSnapshot()).toMatchObject({ status: "unavailable", error: "offline" });
    await store.restore();
    expect(store.getSnapshot().status).toBe("signedOut");
  });
  it("sends the displayed playlist version and never silently replays a conflicting edit", async () => {
    const send = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(response({ id: "a", updatedAt: 7 }))
      .mockResolvedValueOnce(response({ error: { code: "conflict", message: "Changed." } }, 409));
    const { playlists } = playerApi(session, vi.fn(), send);
    const list = await playlists.get("a");
    await expect(playlists.reorder(list, ["b", "a"])).rejects.toMatchObject({
      status: 409,
      message: "Changed.",
    });
    expect(send).toHaveBeenCalledTimes(2);
    expect(JSON.parse(String(send.mock.calls[1]?.[1]?.body))).toEqual({
      entryIds: ["b", "a"],
      expectedUpdatedAt: 7,
    });
  });
});

describe("browser audio", () => {
  it("negotiates only available formats and reports an unknown hardware path", async () => {
    const { p, local } = player();
    const caps = p.local.capabilities;
    const alac = { ...track, format: { ...track.format, codec: "ALAC" } };
    expect(candidates(track, caps, "auto")).toEqual(["original", "flac", "mp3"]);
    expect(candidates(alac, caps, "auto")).toEqual(["flac", "mp3"]);
    expect(candidates(alac, { ...caps, server: { flac: false, mp3: true } }, "auto")).toEqual([
      "mp3",
    ]);
    expect(candidates(alac, { ...caps, server: { flac: false, mp3: false } }, "auto")).toEqual([
      "original",
    ]);
    await p.load([track]);
    expect(overallStatus(local().signalPath ?? { stages: [] })).toBe("unknown");
    p.local.setQuality("mp3");
    expect(local().signalPath?.stages[1]?.summary).toContain("320 kbps");
    expect(overallStatus(local().signalPath ?? { stages: [] })).toBe("modified");
  });
  it("preserves CUE offsets and relative seeks through decoder fallback, then advances once", async () => {
    const { p, local, event, audio } = player();
    const cue = { ...track, startMs: 18000, endMs: 28000, durationMs: 10000 };
    await p.load([cue, { ...track, id: 10 }]);
    event("loadedmetadata");
    expect(audio.currentTime).toBe(18);
    await p.command({ type: "seek", positionMs: 5200 });
    expect(audio.currentTime).toBe(23.2);
    Object.defineProperty(audio, "error", { value: { code: 3 } });
    event("error");
    expect(local().format).toBe("flac");
    event("loadedmetadata");
    expect(audio.currentTime).toBe(23.2);
    audio.currentTime = 28;
    event("timeupdate");
    event("ended");
    expect(local()).toMatchObject({
      index: 1,
      positionMs: 0,
      format: "original",
      state: "playing",
    });
    event("loadedmetadata");
    event("ended");
    expect(local().state).toBe("stopped");
  });
  it("waits for a user gesture without trying another representation", async () => {
    const { p, local, play } = player();
    play.mockRejectedValueOnce(new DOMException("Tap Play", "NotAllowedError"));
    await p.load([track]);
    await vi.advanceTimersByTimeAsync(0);
    expect(local()).toMatchObject({ state: "paused", needsGesture: true, format: "original" });
    await p.command({ type: "play" });
    expect(local().needsGesture).toBe(false);
    expect(play).toHaveBeenCalledTimes(2);
  });
  it("ignores a previous play promise after a skip and preserves the current item through queue edits", async () => {
    const { p, local, play, audio } = player();
    const attempt = deferred<undefined>();
    play.mockReturnValueOnce(attempt.promise);
    await p.load([track, { ...track, id: 10 }]);
    await p.command({ type: "next" });
    attempt.reject(new DOMException("old", "NotSupportedError"));
    await p.insert([{ ...track, id: 11 }], true);
    await p.command({ type: "move", from: 0, to: 2 });
    await p.command({ type: "remove", index: 2 });
    expect(local().queue[local().index]?.id).toBe(10);
    expect(audio.src).toContain("/tracks/10/audio?format=original");
    expect(play).toHaveBeenCalledTimes(2);
  });
  it("reports local playback, applies a requested pause and releases resources on dispose", async () => {
    const { p, local, event, send, audio } = player();
    send.mockResolvedValueOnce(response({ command: "pause" }));
    await p.load([track]);
    event("loadedmetadata");
    event("playing");
    await vi.advanceTimersByTimeAsync(0);
    expect(local().state).toBe("paused");
    expect(JSON.parse(String(send.mock.calls[0]?.[1]?.body))).toMatchObject({
      trackId: 9,
      format: "original",
      state: "playing",
      signalPath: "unknown",
    });
    p.dispose();
    expect(audio.hasAttribute("src")).toBe(false);
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe("remote output", () => {
  it("selects without loading, sends the last revision, then refreshes a conflict once", async () => {
    const { p, local, send } = player();
    await p.load([track]);
    await p.selectOutput({ kind: "connect", id: "one" });
    expect(local().state).toBe("paused");
    send.mockClear();
    send
      .mockResolvedValueOnce(response({}, 409))
      .mockResolvedValueOnce(response({ ...remote, revision: 8 }));
    await expect(p.command({ type: "next" })).rejects.toBeInstanceOf(PlayerError);
    expect(send).toHaveBeenCalledTimes(2);
    expect(send.mock.calls[0]?.[0]).toBe("/api/v1/player/connect/players/one");
    expect(JSON.parse(String(send.mock.calls[0]?.[1]?.body))).toMatchObject({
      sessionId: "stream",
      revision: 7,
      command: { type: "next" },
    });
    expect(p.remote.getSnapshot().snapshot?.revision).toBe(8);
    await p.selectOutput(null);
    expect(local().state).toBe("paused");
  });
  it("discards a late reply from a different target and never starts local audio on failure", async () => {
    const { p, send, play } = player();
    const late = deferred<Response>();
    send.mockReturnValueOnce(late.promise);
    const a = p.selectOutput({ kind: "connect", id: "a" });
    await p.selectOutput({ kind: "receiver", id: 2 });
    late.resolve(response({ ...remote, sessionId: "other" }));
    await a;
    expect(p.remote.getSnapshot().snapshot?.sessionId).toBe("stream");
    send.mockResolvedValueOnce(response({}, 404));
    await expect(p.load([track])).rejects.toMatchObject({ status: 404 });
    expect(send.mock.calls[2]?.[0]).toBe("/api/v1/player/cast/devices/2/session");
    expect(p.remote.getSnapshot().snapshot).toBeNull();
    await expect(p.command({ type: "play" })).rejects.toThrow("Wait");
    expect(play).not.toHaveBeenCalled();
  });
});
describe("signed-in Connect tab", () => {
  function tab() {
    const fixture = player();
    const { p } = fixture;
    const job = deferred<Poll>();
    const next = deferred<Poll>();
    const report = vi
      .spyOn(p.api.tab, "report")
      .mockReturnValueOnce(job.promise)
      .mockReturnValue(next.promise);
    const withdraw = vi.spyOn(p.api.tab, "withdraw").mockResolvedValue(null);
    const tracks = vi.spyOn(p.api.outputs, "tracks").mockResolvedValue([track]);
    p.connect.setName("Study");
    p.connect.setEnabled(true);
    function transfer() {
      job.resolve({
        refresh: false,
        job: {
          guest: false,
          id: 21,
          request: {
            sessionId: p.api.tab.id,
            revision: 0,
            action: {
              type: "transfer",
              output: null,
              play: true,
              queue: { ids: [9, 9], index: 1, shuffle: true, repeat: "all", positionMs: 2300 },
            },
          },
        },
      });
    }
    return { ...fixture, report, withdraw, transfer, tracks };
  }

  it("acknowledges a handoff only after the element is playing, retaining duplicates and position", async () => {
    const { event, p, report, transfer, tracks, withdraw, audio } = tab();
    transfer();
    await vi.advanceTimersByTimeAsync(0);
    expect(report).toHaveBeenCalledOnce();
    expect(tracks).toHaveBeenCalledWith([9]);
    event("loadedmetadata");
    expect(audio.currentTime).toBe(2.3);
    event("playing");
    await vi.advanceTimersByTimeAsync(0);
    expect(report.mock.calls[1]?.[0]).toMatchObject({
      name: "Study",
      ack: { id: 21, error: null },
      snapshot: { state: "playing", queue: [9, 9], index: 1, shuffle: true, repeat: "all" },
    });
    await p.selectOutput({ kind: "connect", id: "other" });
    expect(withdraw).toHaveBeenCalledOnce();
    expect(p.connect.getSnapshot().status).toBe("suspended");
    await p.selectOutput(null);
    expect(report).toHaveBeenCalledTimes(3);
  });
  it("keeps the original source playing when the browser requires a gesture", async () => {
    const { play, report, transfer, local } = tab();
    play.mockRejectedValueOnce(new DOMException("Blocked", "NotAllowedError"));
    transfer();
    await vi.advanceTimersByTimeAsync(0);
    expect(local().needsGesture).toBe(true);
    expect(report.mock.calls[1]?.[0]).toMatchObject({
      ack: { id: 21, error: expect.stringContaining("Press Play") },
      snapshot: { state: "paused" },
    });
  });
  it("cancels a buffering remote start if control is turned off", async () => {
    const { p, local, transfer } = tab();
    transfer();
    await vi.advanceTimersByTimeAsync(0);
    expect(local()).toMatchObject({ state: "playing", loading: true });
    p.connect.setEnabled(false);
    expect(local()).toMatchObject({ state: "paused", loading: false });
  });
  it("refuses to confirm a handoff if a different local track starts during buffering", async () => {
    const { p, transfer, report, event } = tab();
    transfer();
    await vi.advanceTimersByTimeAsync(0);
    await p.load([{ ...track, id: 10 }]);
    event("loadedmetadata");
    event("playing");
    await vi.advanceTimersByTimeAsync(0);
    expect(report.mock.calls[1]?.[0].ack?.error).toMatch(/changed/);
  });
  it("discards a pending transfer after a local queue change or disconnect", async () => {
    const { p, local, transfer, tracks, report } = tab();
    const lookup = deferred<Track[]>();
    tracks.mockReturnValueOnce(lookup.promise);
    transfer();
    await vi.advanceTimersByTimeAsync(0);
    await p.load([{ ...track, id: 10 }]);
    lookup.resolve([track]);
    await vi.advanceTimersByTimeAsync(0);
    expect(local().queue[0]?.id).toBe(10);
    expect(report.mock.calls[1]?.[0].ack?.error).toMatch(/changed/);
    p.connect.setEnabled(false);
    expect(report.mock.calls[1]?.[1].aborted).toBe(true);
  });
});

describe("bounded browser queues", () => {
  it("accepts 9,999 and 10,000, rejecting 10,001 without touching the old queue or playback", async () => {
    const { p, local, play } = player();
    const tracks = Array.from({ length: 10_001 }, () => track);
    await p.load(tracks.slice(0, 9999));
    expect(local().queue.length).toBe(9999);
    await p.insert([track], true);
    expect(local().queue.length).toBe(10000);
    await p.load(tracks.slice(0, 10000));
    const previous = local().queue;
    const calls = play.mock.calls.length;
    await expect(p.load(tracks)).rejects.toThrow("10,000");
    await expect(p.insert([track])).rejects.toThrow("10,000");
    expect(local().queue).toBe(previous);
    expect(play).toHaveBeenCalledTimes(calls);
    await p.selectOutput({ kind: "connect", id: "one" });
    await expect(p.insert(tracks.slice(0, 10000))).rejects.toThrow("10,000");
  });

  it("stops reporting permanent invalid snapshots instead of retrying every three seconds", async () => {
    const { p } = player();
    const report = vi
      .spyOn(p.api.tab, "report")
      .mockRejectedValue(new PlayerError(400, "bad_request", "Invalid player state."));
    p.connect.setEnabled(true);
    await vi.advanceTimersByTimeAsync(10000);
    expect(report).toHaveBeenCalledOnce();
    expect(p.connect.getSnapshot()).toMatchObject({
      enabled: false,
      error: expect.stringContaining("Invalid player state"),
    });
  });

  it("applies folder shuffle to the entire queue, and lets play in order override it", async () => {
    const { p, local } = player();
    const rows = [1, 2, 3, 4, 5, 6].map((id) => ({ ...track, id }));
    vi.spyOn(Math, "random").mockReturnValue(0.7);
    await p.load(rows, 0, false, true);
    expect(local().shuffle).toBe(true);
    expect(local().queue[0]?.id).toBe(5);
    expect(
      local()
        .queue.map((t) => t.id)
        .sort(),
    ).toEqual([1, 2, 3, 4, 5, 6]);
    await p.load(rows, 0, false, false);
    expect(local().shuffle).toBe(false);
    expect(local().queue).toEqual(rows);
    await p.selectOutput({ kind: "connect", id: "one" });
    const command = vi.spyOn(p.remote, "command");
    await p.load(rows, 0, false, true);
    const load = command.mock.calls[0]?.[0];
    if (load?.type !== "load") throw new Error("Missing load command");
    expect(load.ids).not.toEqual([1, 2, 3, 4, 5, 6]);
    expect([...load.ids].sort()).toEqual([1, 2, 3, 4, 5, 6]);
  });

  it("only requests folder playback defaults for queue actions", async () => {
    const { p, send } = player();
    await p.api.library.folderTracks(1, "Tree", 0, true);
    await p.api.library.folderTracks(1, "Tree", 5000, false);
    expect(send.mock.calls.map(([url]) => String(url))).toEqual([
      "/api/v1/player/library/folders/tracks?root=1&path=Tree&offset=0&playback=true",
      "/api/v1/player/library/folders/tracks?root=1&path=Tree&offset=5000",
    ]);
  });
});
