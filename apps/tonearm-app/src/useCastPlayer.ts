import { hasConnectVolume } from "./sendspinBridge";
import { useCallback, useEffect, useRef, useState } from "react";
import { castVideoLabel, castAudioLabel } from "@tonearm/design";
import { ambient, errorText, history, library, player as native, type Track } from "./bridge";
import { plainForRoom, plainOf, rememberPlain } from "./ambientPlain";
import { cast, type Command, type Snapshot, type Target } from "./castBridge";
import { providerApi } from "./providers";
import { safePath, type Player } from "./usePlayer";
import { connect, type Adjustment, type ConnectTarget, type SavedQueue } from "./connectBridge";

function missingTrack(id: number): Track {
  const unknown = { id: 0, name: "" };
  return {
    id,
    title: "Unavailable track",
    artist: unknown,
    album: unknown,
    albumArtist: unknown,
    trackNumber: null,
    discNumber: null,
    year: null,
    genre: null,
    durationMs: 0,
    startMs: 0,
    endMs: null,
    format: {
      codec: "",
      sampleRate: null,
      bitDepth: null,
      channels: null,
      bitrateKbps: null,
      lossless: false,
    },
    fileSize: 0,
    fileName: "",
    artworkId: null,
  };
}

/**
 * Ambient sound made on this device has a local ID that a shared queue can't
 * play. Shared receivers and other players get the same mix as a server track.
 * Direct receivers are served by this app and keep the local track. Without permission for
 * shared outputs, a mix the weather changed goes there as it was made.
 */
function needsPreparation(track: Track) {
  return !!track.ambient || (!!track.provider?.ambient && !!plainOf(track.id));
}

export async function forTarget(t: Target, tracks: Track[]): Promise<Track[]> {
  if (!tracks.some(needsPreparation)) return tracks;
  return Promise.all(
    tracks.map(async (track) => {
      if (!needsPreparation(track)) return track;
      const plain = await plainForRoom(track.id);
      if (t.kind === "direct") return plain ? ambient.track(plain, true) : track;
      const mix = plain?.mix ?? track.ambient;
      // An existing server snapshot needs no conversion while sharing is allowed.
      if (!mix) return track;
      const item = await providerApi.hostMix({ name: track.title, mix }).catch((e: unknown) => {
        // Never drop sounds quietly: a server from before the new sounds can't make them.
        if (Object.keys(mix.settings?.layers ?? {}).length)
          throw new Error(
            `${errorText(e)} Playing the newer ambient sounds here needs a server update. They still play on this device.`,
          );
        throw e;
      });
      if (!item.track) throw new Error("The server couldn’t make this ambient sound.");
      const made = plainOf(track.id);
      if (made && !plain) rememberPlain(item.track.id, made);
      return item.track;
    }),
  );
}

export function useCastPlayer(local: Player, desktop = false) {
  const [target, setTarget] = useState<Target | null>(null);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [queue, setQueue] = useState<Track[]>([]);
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const selected = useRef<Target | null>(null);
  const snapshotRef = useRef<Snapshot | null>(null);
  const issued = useRef(0);
  const accepted = useRef(0);
  const cache = useRef(new Map<number, Track>());
  const switching = useRef(false);
  const [busy, setBusy] = useState(false);

  const accept = useCallback(async (t: Target, s: Snapshot, sequence: number) => {
    const valid = () =>
      selected.current === t &&
      (snapshotRef.current === null ||
        (s.sessionId !== snapshotRef.current.sessionId
          ? sequence >= accepted.current
          : s.revision > snapshotRef.current.revision ||
            (s.revision === snapshotRef.current.revision && sequence >= accepted.current)));
    if (!valid()) return;
    const previous = snapshotRef.current;
    const changed =
      !previous ||
      previous.queue.length !== s.queue.length ||
      previous.queue.some((id, i) => id !== s.queue[i]);
    if (changed) {
      const ids = [...new Set(s.queue)].filter((id) => !cache.current.has(id));
      for (let i = 0; i < ids.length; i += 160) {
        const tracks = await cast.tracks(ids.slice(i, i + 160));
        if (!valid()) return;
        for (const track of tracks) cache.current.set(track.id, track);
      }
    }
    if (!valid()) return;
    accepted.current = sequence;
    snapshotRef.current = s;
    if (changed) {
      setQueue(s.queue.map((id) => cache.current.get(id) ?? missingTrack(id)));
      if (s.radio && previous) {
        const keep = new Set(s.queue);
        for (const id of previous.queue) if (!keep.has(id)) cache.current.delete(id);
      }
    }
    setSnapshot(s);
  }, []);

  const refresh = useCallback(
    async (t: Target) => {
      const ticket = ++issued.current;
      try {
        const s = await cast.snapshot(t);
        await accept(t, s, ticket);
        if (selected.current === t) setConnectionError(null);
      } catch (e) {
        if (selected.current === t) setConnectionError(errorText(e));
      }
    },
    [accept],
  );

  useEffect(() => {
    if (!target) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let unlisten: (() => void) | undefined;
    const updated = () => {
      if (live && (desktop || !document.hidden)) void refresh(target);
    };
    const poll = async () => {
      if (desktop || !document.hidden) await refresh(target);
      if (live) timer = setTimeout(() => void poll(), 1000);
    };
    // Desktop follows every native update. Android gets immediate volume
    // changes from hardware keys, and polls the clock only while visible.
    if (!desktop) timer = setTimeout(() => void poll(), 1000);
    void cast.onUpdate(updated).then(
      (off) => {
        if (!live) return off();
        unlisten = off;
        if (desktop) updated();
      },
      () => {
        if (live && desktop) void poll();
      },
    );
    const visible = () => {
      if (!document.hidden) void refresh(target);
    };
    document.addEventListener("visibilitychange", visible);
    return () => {
      live = false;
      clearTimeout(timer);
      unlisten?.();
      document.removeEventListener("visibilitychange", visible);
    };
  }, [target, refresh, desktop]);

  // Scenes can switch the native controller while this webview is asleep.
  // Discard the old snapshot so no gesture can address the previous queue.
  useEffect(() => {
    let live = true;
    const off = cast
      .onSceneFocus((t) => {
        if (!live) return;
        ++issued.current;
        selected.current = t;
        snapshotRef.current = null;
        accepted.current = 0;
        setTarget(t);
        setQueue([]);
        setSnapshot(null);
        setError(null);
        setConnectionError(null);
        if (t) void refresh(t);
      })
      .catch(() => undefined);
    void off
      .then(() => cast.current())
      .then(async (t) => {
        if (!live || !t || switching.current || issued.current > 0) return;
        selected.current = t;
        setTarget(t);
        await refresh(t);
      })
      .catch(() => {});
    return () => {
      live = false;
      void off.then((stop) => stop?.());
    };
  }, [refresh]);

  const send = (command: Command, indexed = false) => {
    const t = selected.current;
    if (!t) return;
    const ticket = ++issued.current;
    void cast
      .command(
        t,
        command,
        indexed ? (snapshotRef.current?.revision ?? null) : null,
        snapshotRef.current?.sessionId ?? null,
      )
      .then(async (s) => {
        if (selected.current === t) setError(null);
        await accept(t, s, ticket);
      })
      .catch((e: unknown) => {
        if (selected.current === t) {
          setError(errorText(e));
          void refresh(t);
        }
      });
  };
  const remember = (tracks: Track[]) => {
    for (const t of tracks) cache.current.set(t.id, t);
    void history.remember(tracks);
  };
  const choose = async (t: Target, mode: "select" | "move" | "follow" = "select") => {
    if (switching.current) {
      if (mode === "follow") throw new Error("An output change is in progress.");
      return;
    }
    switching.current = true;
    setBusy(true);
    setError(null);
    setConnectionError(null);
    const previous = selected.current;
    try {
      let s =
        mode === "move" && t.kind === "connect"
          ? await connect.move(previous?.kind === "connect" ? previous.id : null, t.id)
          : await cast.join(t);
      // Play here / Take over: an idle receiver starts this app's queue, even if paused here.
      // Following an already-started card must never transfer our queue, even
      // if another controller has since cleared the receiver.
      if (
        mode === "select" &&
        t.kind !== "connect" &&
        !previous &&
        local.queue.length &&
        !s.queue.length
      ) {
        const tracks = await forTarget(t, local.queue);
        remember(tracks);
        s = await cast.command(
          t,
          { type: "load", ids: tracks.map((track) => track.id), index: local.index },
          s.revision,
          s.sessionId,
        );
        if (local.positionMs > 0) {
          try {
            s = await cast.command(
              t,
              { type: "seek", positionMs: Math.round(local.positionMs) },
              s.revision,
              s.sessionId,
            );
          } catch (e) {
            setError(errorText(e));
          }
        }
      }
      await cast.focus(t, s);
      if (previous?.kind === "direct" && t.kind !== "direct") await cast.leave();
      if (local.playing && mode !== "move") await native.command("pause");
      selected.current = t;
      snapshotRef.current = null;
      accepted.current = 0;
      setTarget(t);
      setQueue([]);
      setSnapshot(null);
      await accept(t, s, ++issued.current);
    } finally {
      switching.current = false;
      setBusy(false);
    }
  };
  const leave = async () => {
    if (switching.current) throw new Error("An output change is in progress.");
    if (selected.current) await cast.focus(null);
    if (selected.current?.kind === "direct") await cast.leave();
    selected.current = null;
    snapshotRef.current = null;
    setSnapshot(null);
    setTarget(null);
    setError(null);
    setConnectionError(null);
  };
  const adjust = async (action: Adjustment) => {
    const t = selected.current;
    const current = snapshotRef.current;
    if (t?.kind !== "connect" || !current) throw new Error("Select the player again.");
    const ticket = ++issued.current;
    await accept(t, await connect.adjust(t.id, action, current), ticket);
  };
  const playHere = async (saved?: SavedQueue) => {
    if (switching.current) return;
    switching.current = true;
    setBusy(true);
    try {
      const t = selected.current;
      if (saved) await connect.resume(saved);
      else if (t?.kind === "connect") await connect.move(t.id, null);
      else throw new Error("Select a player first.");
    } finally {
      switching.current = false;
      setBusy(false);
    }
    await leave();
  };
  // A debounced gesture belongs to the output and session where it began.
  const receiverVolume = (command: Command) => {
    if (
      !target ||
      (target.kind === "connect" && !hasConnectVolume(target.id)) ||
      target !== selected.current ||
      switching.current ||
      !snapshot ||
      snapshot.sessionId !== snapshotRef.current?.sessionId ||
      snapshot.volumeIsGroup !== snapshotRef.current.volumeIsGroup
    )
      return;
    send(command);
  };
  const route = {
    connect: {
      details: snapshot?.connect,
      adjust,
      playHere,
      move: (t: ConnectTarget) => choose(t, "move"),
      tracks: target ? queue : local.queue,
      index: target ? (snapshot?.index ?? 0) : local.index,
      error: connectionError,
    },
    hasDeviceQueue: !target && local.queue.some((track) => track.id < 0),
    target,
    choose,
    leave,
    busy,
    transition: snapshot?.transition,
    muted: snapshot?.muted,
    volumeIsGroup: snapshot?.volumeIsGroup ?? false,
    volume: snapshot?.volume ?? null,
    setVolume: (level: number) => receiverVolume({ type: "volume", level }),
    adjustVolume: (delta: number) => receiverVolume({ type: "adjustVolume", delta }),
    setMuted: (muted: boolean) => receiverVolume({ type: "mute", muted }),
    stop: () => send({ type: "stop" }),
  };
  if (!target) return { p: local, route };

  const s = snapshot;
  const video =
    s?.videoMode === "listeningRoom"
      ? "Listening Room"
      : s?.videoMode === "visualizer"
        ? "Visualizer"
        : null;
  const localFile = target.kind === "direct" && (s?.queue[s.index] ?? 0) < 0;
  const transport =
    target.kind === "shared" ? "Streamed from the server" : "Streamed through this app";
  /** Runs `then` with tracks this output can play; an output change meanwhile drops it. */
  const prepared = (tracks: Track[], then: (ready: Track[]) => void) => {
    if (!tracks.some(needsPreparation)) return then(tracks);
    const t = target;
    void forTarget(t, tracks).then(
      (ready) => {
        if (selected.current === t) then(ready);
      },
      (e: unknown) => {
        if (selected.current === t) setError(errorText(e));
      },
    );
  };
  const playTracks = (tracks: Track[], index: number) =>
    prepared(tracks, (ready) => {
      remember(ready);
      send({ type: "load", ids: ready.map((t) => t.id), index }, true);
    });
  const gain = s?.audioOutput?.normalization;
  const join = s?.transition;
  const overlapping = s && join && s.queue[s.index] === join.id && s.positionMs < join.overlapMs;
  const p: Player = {
    ...local,
    radio: s?.radio ?? null,
    startRadio: (station) => send({ type: "radio", station }, true),
    continueRadio: (discovery) => send({ type: "continueRadio", discovery }, true),
    stopRadio: () => send({ type: "stopRadio" }, true),
    ready: !!s,
    queue,
    index: s?.index ?? 0,
    current: queue[s?.index ?? 0] ?? null,
    playing: s?.state === "playing",
    state: s?.state ?? "stopped",
    positionMs: s?.positionMs ?? 0,
    seekTargetMs: null,
    bufferedMs: null,
    error: error ?? connectionError ?? s?.error ?? null,
    shuffle: s?.shuffle ?? false,
    repeat: s?.repeat ?? "off",
    signalPath:
      target.kind === "connect"
        ? safePath(s?.connect?.signalPath)
        : {
            stages: [
              {
                kind: "transport",
                status: video || s?.audioOutput?.converted ? "modified" : "unknown",
                summary: video
                  ? `${video} · AAC stereo · 48 kHz`
                  : localFile
                    ? "Local file"
                    : transport,
                input: null,
                output: null,
                properties:
                  video && s?.videoOutput
                    ? [
                        {
                          key: "Server video",
                          configured: null,
                          reported: castVideoLabel(s.videoOutput),
                        },
                      ]
                    : s?.audioOutput
                      ? [
                          {
                            key: "Receiver stream",
                            configured: null,
                            reported: castAudioLabel(s.audioOutput),
                          },
                        ]
                      : [],
                notes: video
                  ? ["The server converts the audio to lossy AAC at 256 kbps for video playback."]
                  : localFile
                    ? [transport]
                    : [],
              },
              ...(gain
                ? [
                    {
                      kind: "processing" as const,
                      status: "modified" as const,
                      summary: `Normalization: ${gain.gainMilliDb > 0 ? "+" : ""}${(gain.gainMilliDb / 1000).toFixed(2)} dB (${gain.mode}, ${gain.source === "measured" ? "measured" : "ReplayGain"}${gain.peakLimited ? ", peak protected" : ""})`,
                      input: null,
                      output: null,
                      properties: [
                        {
                          key: "Normalization source",
                          configured: null,
                          reported: gain.source === "measured" ? "Measured" : "ReplayGain",
                        },
                      ],
                      notes: [],
                    },
                  ]
                : []),
              ...(join
                ? [
                    {
                      kind: "processing" as const,
                      status: "modified" as const,
                      summary: `${join.smart ? "Smart fade" : "Crossfade"} · ${join.overlapMs} ms`,
                      input: null,
                      output: null,
                      properties: [],
                      notes: [
                        overlapping
                          ? "The tracks are overlapping at their original speed."
                          : "Planned for the next track. Playback speed stays unchanged.",
                      ],
                    },
                  ]
                : []),
              {
                kind: "output",
                status: "unknown",
                summary: target.device.name,
                input: null,
                output: null,
                properties: [],
                notes: ["The receiver controls decoding and hardware output."],
              },
            ],
          },
    playTracks,
    playPause: () => send({ type: s?.state === "playing" ? "pause" : "play" }),
    stop: () => send({ type: "stop" }),
    next: () => send({ type: "next" }, true),
    previous: () => send({ type: "previous" }, true),
    seek: (sec) => send({ type: "seek", positionMs: Math.max(0, Math.round(sec * 1000)) }, true),
    enqueue: (tracks, where) =>
      prepared(tracks, (ready) => {
        remember(ready);
        send({ type: "insert", ids: ready.map((t) => t.id), next: where === "next" });
      }),
    removeAt: (index) => send({ type: "remove", index }, true),
    move: (from, to) => send({ type: "move", from, to }, true),
    jump: (index) => send({ type: "jump", index }, true),
    clearUpcoming: () => send({ type: "clearUpcoming" }, true),
    toggleShuffle: () => send({ type: "shuffle", enabled: !s?.shuffle }, true),
    cycleRepeat: () =>
      send(
        { type: "repeat", mode: s?.repeat === "off" ? "all" : s?.repeat === "all" ? "one" : "off" },
        true,
      ),
    shuffleLibrary: () => {
      void library
        .random()
        .then((tracks) => {
          if (tracks.length && selected.current === target) playTracks(tracks, 0);
        })
        .catch((e: unknown) => setError(errorText(e)));
    },
  };
  return { p, route };
}

export type CastRoute = ReturnType<typeof useCastPlayer>["route"];
