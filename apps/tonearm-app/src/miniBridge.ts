/**
 * The mini player is a second window with its own page (mini.html). The main
 * window owns the queue and the cast player, so it sends the mini player what
 * to show ("mini-state") and carries out what the mini player asks for
 * ("mini-action"). The tray menu sends the same actions. See
 * docs/superpowers/specs/2026-12-11-widgets-and-background-design.md.
 */
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import type { NowPlayingTrack, RepeatMode, SignalPath } from "@tonearm/design";
import { inTauri } from "./bridge";

export interface MiniState {
  theme?: "light" | "dark";
  casting?: boolean;
  track: Omit<NowPlayingTrack, "id"> | null;
  playing: boolean;
  positionMs: number;
  signalPath: SignalPath;
  outputName: string;
  next: { title: string; artist: string } | null;
  shuffle: boolean;
  repeat: RepeatMode;
  /** The scheduled station the player follows, or can rejoin. */
  follow?: { name: string; live: boolean } | null;
}

export const idleMiniState: MiniState = {
  track: null,
  playing: false,
  positionMs: 0,
  signalPath: { stages: [] },
  outputName: "…",
  next: null,
  shuffle: false,
  repeat: "off",
};

export type MiniAction =
  | { type: "playPause" | "next" | "previous" | "shuffle" | "repeat" | "leave" | "rejoin" }
  | { type: "seek"; sec: number }
  | { type: "openOutput" | "openSignalPath" };

export const MINI_STATE = "mini-state";
export const MINI_ACTION = "mini-action";
export const MINI_READY = "mini-ready";
export const MINI_VISIBLE = "mini-visible";

/** Window commands handled by the Rust side. Outside Tauri they do nothing. */
const call = (cmd: string, args?: Record<string, unknown>) =>
  inTauri() ? invoke<undefined>(cmd, args).catch(() => undefined) : Promise.resolve(undefined);

export const windows = {
  showMain: () => call("main_show"),
  showMini: () => call("mini_show"),
  hideMini: () => call("mini_hide"),
  pinMini: (pinned: boolean) => call("mini_pin", { pinned }),
  /** Content height in CSS pixels; the window follows it. */
  sizeMini: (height: number) => call("mini_resize", { height: Math.ceil(height) }),
};

/** Whether the mini player window is on screen. False outside Tauri. */
export function useMiniVisible(): boolean {
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    if (!inTauri()) return;
    let live = true;
    invoke<boolean>("mini_visible").then(
      (v) => {
        if (live) setVisible(v);
      },
      () => undefined,
    );
    const stop = listen<boolean>(MINI_VISIBLE, (e) => setVisible(e.payload));
    return () => {
      live = false;
      void stop.then((unlisten) => unlisten());
    };
  }, []);
  return visible;
}

/**
 * What a state update must carry. Position is rounded to whole seconds, so
 * the 4-a-second position events become one update a second.
 */
export function miniKey(s: MiniState): string {
  return JSON.stringify({ ...s, positionMs: Math.floor(s.positionMs / 1000) * 1000 });
}

/**
 * Main window: sends the mini player its state when it changes or when the
 * mini player asks (it opens empty), and carries out its actions.
 */
export function useMiniHost(state: MiniState, act: (action: MiniAction) => void, enabled = true) {
  const live = enabled && inTauri();
  const key = miniKey(state);
  const latest = useRef({ key, act });
  useEffect(() => {
    latest.current = { key, act };
  });
  useEffect(() => {
    if (live) void emit(MINI_STATE, JSON.parse(key) as MiniState).catch(() => {});
  }, [key, live]);
  useEffect(() => {
    if (!live) return;
    const offs = [
      listen(MINI_READY, () => {
        void emit(MINI_STATE, JSON.parse(latest.current.key) as MiniState).catch(() => {});
      }),
      listen<MiniAction>(MINI_ACTION, (e) => latest.current.act(e.payload)),
    ];
    return () => {
      for (const off of offs) void off.then((f) => f());
      // Signing out unmounts the queue owner while the tray and mini window stay alive.
      void emit(MINI_STATE, idleMiniState).catch(() => {});
    };
  }, [live]);
}

/** Mini window: the latest state from the main window. */
export function listenMiniState(cb: (s: MiniState) => void): () => void {
  if (!inTauri()) return () => {};
  const off = listen<MiniState>(MINI_STATE, (e) => cb(e.payload));
  // Ask only once listening, or the answer could arrive first.
  void off.then(() => emit(MINI_READY)).catch(() => {});
  return () => void off.then((f) => f());
}

export function sendMiniAction(action: MiniAction) {
  if (inTauri()) void emit(MINI_ACTION, action).catch(() => {});
}
