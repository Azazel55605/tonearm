import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cast, type Target, type Snapshot } from "./castBridge";
import { player as native, type Track } from "./bridge";
import { initialPlayer, type Player } from "./usePlayer";
import { normalizationSource } from "./sound";
import { useCastPlayer } from "./useCastPlayer";
import { connect, type ConnectTarget } from "./connectBridge";
import { sendspin } from "./sendspinBridge";

vi.mock("./castBridge", () => ({
  cast: {
    join: vi.fn(),
    focus: vi.fn(),
    current: vi.fn(),
    onUpdate: vi.fn(),
    onSceneFocus: vi.fn(),
    snapshot: vi.fn(),
    tracks: vi.fn(),
    command: vi.fn(),
    leave: vi.fn(),
  },
}));
const speaker = {
  id: "upnp:test",
  protocol: "upnp" as const,
  name: "Kitchen",
  address: "http://speaker.local/device.xml",
};
const target: Target = { kind: "shared", id: 12, device: speaker };
const snap: Snapshot = {
  sessionId: "session",
  revision: 7,
  queue: [3],
  index: 0,
  state: "playing",
  positionMs: 2000,
  volume: null,
  repeat: "off",
  shuffle: false,
  error: null,
};
const track = { id: 3, title: "Track three" } as Track;

function local(playing = false): Player {
  return {
    ...initialPlayer,
    queue: [track],
    playing,
    positionMs: 4000,
    ready: true,
    nativeResume: false,
    current: track,
    startRadio: vi.fn(),
    continueRadio: vi.fn(),
    stopRadio: vi.fn(),
    playTracks: vi.fn(),
    playPause: vi.fn(),
    stop: vi.fn(),
    next: vi.fn(),
    previous: vi.fn(),
    seek: vi.fn(),
    enqueue: vi.fn(),
    removeAt: vi.fn(),
    move: vi.fn(),
    jump: vi.fn(),
    clearUpcoming: vi.fn(),
    toggleShuffle: vi.fn(),
    cycleRepeat: vi.fn(),
    shuffleLibrary: vi.fn(),
    restore: vi.fn(),
  };
}

describe("casting from the regular player", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.useFakeTimers();
    vi.mocked(cast.current).mockResolvedValue(null);
    vi.mocked(cast.onUpdate).mockResolvedValue(vi.fn());
    vi.mocked(cast.onSceneFocus).mockResolvedValue(vi.fn());
    vi.mocked(cast.join).mockResolvedValue(snap);
    vi.mocked(cast.tracks).mockResolvedValue([track]);
  });
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("follows native scene changes without rejoining or loading a receiver queue", async () => {
    vi.mocked(cast.snapshot).mockResolvedValue(snap);
    const { result } = renderHook(() => useCastPlayer(local()));
    const follow = vi.mocked(cast.onSceneFocus).mock.lastCall?.[0];
    if (!follow) throw new Error("Missing scene focus listener");
    await act(async () => follow(target));
    expect(result.current.route.target).toEqual(target);
    expect(result.current.p.playing).toBe(true);
    await act(async () => follow(null));
    expect(result.current.route.target).toBeNull();
    expect(result.current.p.playing).toBe(false);
    expect(cast.command).not.toHaveBeenCalled();
    expect(cast.join).not.toHaveBeenCalled();
  });

  it("never copies the local queue when following a card on a receiver that went idle", async () => {
    vi.mocked(cast.join).mockResolvedValue({ ...snap, state: "stopped", queue: [] });
    const { result } = renderHook(() => useCastPlayer(local()));
    await act(() => result.current.route.choose(target, "follow"));
    expect(result.current.route.target).toEqual(target);
    expect(cast.command).not.toHaveBeenCalled();
  });

  it("routes radio through the selected player with its queue revision", async () => {
    const source = local();
    const station = { library: "server", seed: { kind: "album", id: 2 }, discovery: 77 } as const;
    const radio = {
      discovery: 77,
      continuing: false,
      pending: false,
      exhausted: false,
      error: null,
    };
    const { result } = renderHook(() => useCastPlayer(source));
    await act(() => result.current.route.choose(target));
    vi.mocked(cast.command).mockResolvedValue({ ...snap, revision: 8, radio });
    await act(async () => result.current.p.startRadio(station));
    expect(cast.command).toHaveBeenLastCalledWith(target, { type: "radio", station }, 7, "session");
    expect(source.startRadio).not.toHaveBeenCalled();
    expect(result.current.p.radio).toEqual(radio);
    vi.mocked(cast.command).mockResolvedValue({
      ...snap,
      revision: 9,
      radio: { ...radio, discovery: 25 },
    });
    await act(async () => result.current.p.continueRadio(25));
    expect(cast.command).toHaveBeenLastCalledWith(
      target,
      { type: "continueRadio", discovery: 25 },
      8,
      "session",
    );
    vi.mocked(cast.command).mockResolvedValue({ ...snap, revision: 10 });
    await act(async () => result.current.p.stopRadio());
    expect(cast.command).toHaveBeenLastCalledWith(target, { type: "stopRadio" }, 9, "session");
    expect(result.current.p.radio).toBeNull();
    expect(result.current.p.playing).toBe(true);
  });

  const peer: ConnectTarget = {
    kind: "connect",
    id: "studio",
    device: { id: "studio", name: "Studio" },
  };
  it("controls an idle app without sending the local queue, then shows the real output path", async () => {
    vi.mocked(cast.join).mockResolvedValue({ ...snap, queue: [], state: "stopped" });
    const { result } = renderHook(() => useCastPlayer(local()));
    await act(() => result.current.route.choose(peer));
    expect(cast.command).not.toHaveBeenCalled();
    const signalPath = {
      stages: [
        {
          kind: "output",
          status: "bitPerfect",
          summary: "Studio DAC",
          input: null,
          output: null,
          properties: [],
          notes: [],
        },
      ],
    };
    vi.mocked(cast.snapshot).mockResolvedValue({
      ...snap,
      revision: 9,
      connect: {
        output: "usb",
        outputs: [],
        presets: [],
        sound: { preset: null, crossfeed: "off", bypass: false },
        signalPath,
      },
    });
    await act(() => vi.advanceTimersByTimeAsync(1001));
    expect(result.current.p.signalPath.stages[0]?.summary).toBe("Studio DAC");
    await act(() => result.current.route.leave());
    expect(cast.command).not.toHaveBeenCalled();
  });
  it("keeps local audio and focus when a handoff fails, then supports moving back", async () => {
    const pause = vi.spyOn(native, "command").mockResolvedValue(undefined);
    const move = vi
      .spyOn(connect, "move")
      .mockRejectedValueOnce(new Error("No DAC"))
      .mockResolvedValue(snap);
    const { result } = renderHook(() => useCastPlayer(local(true)));
    await act(async () => {
      await expect(result.current.route.connect.move(peer)).rejects.toThrow("No DAC");
    });
    expect(result.current.route.target).toBeNull();
    expect(pause).not.toHaveBeenCalled();
    expect(cast.focus).not.toHaveBeenCalled();
    await act(() => result.current.route.connect.move(peer));
    expect(move).toHaveBeenLastCalledWith(null, "studio");
    expect(result.current.route.target).toEqual(peer);
    await act(() => result.current.route.connect.playHere());
    expect(move).toHaveBeenLastCalledWith("studio", null);
    expect(result.current.route.target).toBeNull();
  });

  it("uses the receiver's actual normalization source until the next unmodified track", async () => {
    vi.mocked(cast.join).mockResolvedValue({
      ...snap,
      audioOutput: {
        codec: "PCM",
        sampleRate: 48000,
        bitDepth: 16,
        channels: 2,
        converted: true,
        normalization: {
          mode: "album",
          source: "replayGain",
          gainMilliDb: 1250,
          peakLimited: true,
        },
      },
    });
    const { result } = renderHook(() => useCastPlayer(local()));
    await act(() => result.current.route.choose(target));
    expect(normalizationSource(result.current.p.signalPath)).toBe("replayGain");
    expect(result.current.p.signalPath.stages[1]).toMatchObject({
      kind: "processing",
      status: "modified",
      summary: "Normalization: +1.25 dB (album, ReplayGain, peak protected)",
    });
    vi.mocked(cast.snapshot).mockResolvedValue({ ...snap, revision: 8 });
    await act(() => vi.advanceTimersByTimeAsync(1001));
    expect(normalizationSource(result.current.p.signalPath)).toBeNull();
  });

  it("reports a planned smart fade, its active overlap and the end of the run", async () => {
    const transition = { id: 3, durationMs: 48000, overlapMs: 2750, smart: true };
    vi.mocked(cast.join).mockResolvedValue({ ...snap, transition });
    const { result } = renderHook(() => useCastPlayer(local()));
    await act(() => result.current.route.choose(target));
    expect(result.current.route.transition).toEqual(transition);
    expect(result.current.p.signalPath.stages[1]).toMatchObject({
      summary: "Smart fade · 2750 ms",
      notes: ["The tracks are overlapping at their original speed."],
    });
    vi.mocked(cast.snapshot).mockResolvedValue({
      ...snap,
      revision: 8,
      transition: { ...transition, id: 4, smart: false },
    });
    await act(() => vi.advanceTimersByTimeAsync(1001));
    expect(result.current.p.signalPath.stages[1]).toMatchObject({
      summary: "Crossfade · 2750 ms",
      notes: ["Planned for the next track. Playback speed stays unchanged."],
    });
    vi.mocked(cast.snapshot).mockResolvedValue({ ...snap, revision: 9 });
    await act(() => vi.advanceTimersByTimeAsync(1001));
    expect(result.current.route.transition).toBeUndefined();
    expect(result.current.p.signalPath.stages[1]?.kind).toBe("output");
  });

  it("reports lossy video audio only while the receiver is playing video", async () => {
    vi.mocked(cast.join).mockResolvedValue({
      ...snap,
      videoMode: "listeningRoom",
      videoOutput: { width: 3840, height: 2160, fps: 60, encoder: "nvenc", dash: true },
    });
    const { result } = renderHook(() => useCastPlayer(local()));
    await act(() => result.current.route.choose(target));
    expect(result.current.p.signalPath?.stages[0]).toMatchObject({
      status: "modified",
      summary: "Listening Room · AAC stereo · 48 kHz",
      properties: [
        { key: "Server video", reported: "3840 × 2160 · 60 fps · HEVC / DASH · NVIDIA NVENC" },
      ],
    });
    vi.mocked(cast.snapshot).mockResolvedValue({ ...snap, revision: 8 });
    await act(() => vi.advanceTimersByTimeAsync(1001));
    expect(result.current.p.signalPath?.stages[0]).toMatchObject({
      status: "unknown",
      summary: "Streamed from the server",
    });
  });

  it("joins a running server session, follows a second remote, and leaves playback running", async () => {
    const pause = vi.spyOn(native, "command").mockResolvedValue(undefined);
    const { result } = renderHook(() => useCastPlayer(local(true)));
    await act(() => result.current.route.choose(target));
    expect(result.current.p.current?.id).toBe(3);
    expect(pause).toHaveBeenCalledWith("pause");
    expect(cast.command).not.toHaveBeenCalled();
    vi.mocked(cast.snapshot).mockResolvedValue({
      ...snap,
      revision: 8,
      state: "paused",
      positionMs: 8000,
    });
    await act(() => vi.advanceTimersByTimeAsync(1001));
    expect(result.current.p.playing).toBe(false);
    expect(result.current.p.positionMs).toBe(8000);
    vi.mocked(cast.command).mockResolvedValue({ ...snap, revision: 9 });
    await act(async () => result.current.p.seek(5));
    expect(cast.command).toHaveBeenCalledWith(
      target,
      { type: "seek", positionMs: 5000 },
      8,
      "session",
    );
    await act(() => result.current.route.leave());
    expect(cast.leave).not.toHaveBeenCalled();
    expect(cast.command).toHaveBeenCalledTimes(1);
  });

  it("routes Sendspin volume through the selected Connect session", async () => {
    const group = sendspin.target("spin-" + "a".repeat(43), "Kitchen");
    const state = { ...snap, volume: 90, volumeIsGroup: true, muted: false };
    vi.mocked(cast.join).mockResolvedValue(state);
    vi.mocked(cast.command).mockResolvedValue({ ...state, volume: 47 });
    const { result } = renderHook(() => useCastPlayer(local()));
    await act(() => result.current.route.choose(group));
    await act(async () => result.current.route.setVolume(47));
    expect(cast.command).toHaveBeenCalledWith(
      group,
      { type: "volume", level: 47 },
      null,
      "session",
    );
    expect(result.current.route.volume).toBe(47);
  });

  it("controls the selected group without changing the queue or local player", async () => {
    const group = { ...snap, volume: 37, muted: false, volumeIsGroup: true };
    vi.mocked(cast.join).mockResolvedValue(group);
    const { result } = renderHook(() => useCastPlayer(local()));
    await act(() => result.current.route.choose(target));
    expect(result.current.route.volumeIsGroup).toBe(true);
    vi.mocked(cast.snapshot).mockResolvedValue({ ...group, volume: 39 });
    await act(async () => vi.mocked(cast.onUpdate).mock.lastCall?.[0]());
    expect(result.current.route.volume).toBe(39);
    vi.mocked(cast.command).mockResolvedValue({ ...group, volume: 35 });
    await act(async () => result.current.route.adjustVolume(-2));
    expect(cast.command).toHaveBeenLastCalledWith(
      target,
      { type: "adjustVolume", delta: -2 },
      null,
      "session",
    );
    expect(result.current.route.volume).toBe(35);
    vi.mocked(cast.command).mockResolvedValue({ ...group, volume: 35, muted: true });
    await act(async () => result.current.route.setMuted(true));
    expect(cast.command).toHaveBeenLastCalledWith(
      target,
      { type: "mute", muted: true },
      null,
      "session",
    );
    expect(result.current.route.muted).toBe(true);
    expect(result.current.p.playing).toBe(true);
    const oldSlider = result.current.route.setVolume;
    await act(() => result.current.route.choose({ ...target, id: 8 }));
    oldSlider(99);
    expect(cast.command).toHaveBeenCalledTimes(2);
  });

  it("hands local playback to an idle direct receiver at its current position", async () => {
    const direct: Target = { kind: "direct", device: speaker };
    const pause = vi.spyOn(native, "command").mockResolvedValue(undefined);
    vi.mocked(cast.join).mockResolvedValue({ ...snap, revision: 0, queue: [], state: "stopped" });
    vi.mocked(cast.command)
      .mockResolvedValueOnce({ ...snap, revision: 1 })
      .mockResolvedValueOnce({ ...snap, revision: 2, positionMs: 4000 });
    const { result } = renderHook(() => useCastPlayer(local(true)));
    await act(() => result.current.route.choose(direct));
    expect(cast.command).toHaveBeenNthCalledWith(
      1,
      direct,
      { type: "load", index: 0, ids: [3] },
      0,
      "session",
    );
    expect(cast.command).toHaveBeenNthCalledWith(
      2,
      direct,
      { type: "seek", positionMs: 4000 },
      1,
      "session",
    );
    expect(pause).toHaveBeenCalledTimes(1);
    expect(result.current.p.positionMs).toBe(4000);
    await act(() => result.current.route.leave());
    expect(cast.leave).toHaveBeenCalledTimes(1);
  });

  it("uses the current shared receiver state for transport while the desktop window is hidden", async () => {
    vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    const off = vi.fn();
    vi.mocked(cast.onUpdate).mockResolvedValue(off);
    vi.mocked(cast.snapshot).mockResolvedValue(snap);
    const engine = local();
    const { result, unmount } = renderHook(() => useCastPlayer(engine, true));
    await act(() => result.current.route.choose(target));
    expect(result.current.p.playing).toBe(true);
    vi.mocked(cast.snapshot).mockResolvedValue({ ...snap, revision: 8, state: "paused" });
    await act(async () => vi.mocked(cast.onUpdate).mock.lastCall?.[0]());
    expect(result.current.p.playing).toBe(false);
    vi.mocked(cast.command).mockResolvedValue({ ...snap, revision: 9 });
    await act(async () => result.current.p.playPause());
    expect(cast.command).toHaveBeenCalledWith(target, { type: "play" }, null, "session");
    expect(engine.playPause).not.toHaveBeenCalled();
    unmount();
    expect(off).toHaveBeenCalledOnce();
  });

  it("keeps local audio when a handoff fails and accepts a fresh server session after restart", async () => {
    const pause = vi.spyOn(native, "command").mockResolvedValue(undefined);
    const { result } = renderHook(() => useCastPlayer(local(true)));
    vi.mocked(cast.join).mockRejectedValueOnce(new Error("Receiver offline"));
    await act(async () => {
      await expect(result.current.route.choose(target)).rejects.toThrow("Receiver offline");
    });
    expect(result.current.route.target).toBeNull();
    expect(pause).not.toHaveBeenCalled();
    await act(() => result.current.route.choose(target));
    vi.mocked(cast.snapshot).mockResolvedValue({
      ...snap,
      sessionId: "restarted",
      revision: 0,
      queue: [],
      state: "stopped",
    });
    await act(() => vi.advanceTimersByTimeAsync(1001));
    expect(result.current.p.queue).toEqual([]);
    expect(result.current.p.playing).toBe(false);
  });
});
