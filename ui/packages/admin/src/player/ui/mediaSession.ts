import { useEffect } from "react";
import type { BrowserPlayer } from "../index";
import type { Track } from "../client";
import type { Playback } from "./playback";

/** The system's media controls, for what this tab plays itself. */
export function useMediaSession(player: BrowserPlayer, p: Playback) {
  const supported = player.local.capabilities.mediaSession;
  const here = !p.remote.target;
  const track: Track | null = here ? (p.local.queue[p.local.index] ?? null) : null;
  const active = supported && !!track;
  useEffect(() => {
    if (!active) return;
    const session = navigator.mediaSession;
    const command = (c: Parameters<BrowserPlayer["command"]>[0]) => () =>
      void player.command(c).catch(() => {});
    const handlers: [MediaSessionAction, MediaSessionActionHandler][] = [
      ["play", command({ type: "play" })],
      ["pause", command({ type: "pause" })],
      ["stop", command({ type: "stop" })],
      ["previoustrack", command({ type: "previous" })],
      ["nexttrack", command({ type: "next" })],
      ["seekto", (d) => command({ type: "seek", positionMs: (d.seekTime ?? 0) * 1000 })()],
    ];
    const set = (action: MediaSessionAction, handler: MediaSessionActionHandler | null) => {
      try {
        session.setActionHandler(action, handler);
      } catch {
        /* Not every browser has every action. */
      }
    };
    for (const [action, handler] of handlers) set(action, handler);
    return () => {
      for (const [action] of handlers) set(action, null);
      session.metadata = null;
      session.playbackState = "none";
    };
  }, [active, player]);

  useEffect(() => {
    if (!supported || !track || typeof MediaMetadata === "undefined") return;
    const art = player.api.art(track.artworkId, 512);
    navigator.mediaSession.metadata = new MediaMetadata({
      title: track.title,
      artist: track.artist.name,
      album: track.album.name,
      artwork: art ? [{ src: new URL(art, location.href).href, sizes: "512x512" }] : [],
    });
  }, [supported, track, player]);

  const { state, positionMs, revision } = p.local;
  const position = Math.round(positionMs / 5000);
  const durationMs = track?.durationMs ?? 0;
  useEffect(() => {
    if (!active) return;
    const session = navigator.mediaSession;
    session.playbackState = state === "stopped" ? "none" : state;
    if (!durationMs) return;
    const now = player.local.getSnapshot().positionMs;
    try {
      session.setPositionState?.({
        duration: durationMs / 1000,
        position: Math.min(now, durationMs) / 1000,
      });
    } catch {
      /* The track changed in between. */
    }
  }, [active, state, position, revision, durationMs, player]);
}
