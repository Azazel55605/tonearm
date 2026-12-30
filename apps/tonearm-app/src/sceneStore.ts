/**
 * What every scene control shares: the library as last read, the requests that change it, and
 * the words for a scene. The app's native side owns the scenes; nothing here applies settings.
 */
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { CROSSFEED_LEVELS, lufs, type EqPreset } from "@tonearm/design";
import { canonical } from "./ambientMix";
import { errorText, sound } from "./bridge";
import {
  scenes,
  type Scene,
  type SceneEndpoint,
  type SceneLibrary,
  type ScenePreview,
  type SceneRun,
  type SceneSchedule,
  type SceneSetup,
} from "./scenes";

export const SCENES_MAX = 64;
export const SCENE_NAME_LENGTH = 64;
export const SHORTCUTS_MAX = 3;

interface State {
  view: SceneLibrary | null;
  /** Why the library couldn't be read. */
  error: string | null;
}
const nothing: State = { view: null, error: null };

/** How long the notice of a failed run may trail the answer to the button that started it. */
const ECHO_MS = 3000;

class SceneStore {
  private state = nothing;
  private listeners = new Set<() => void>();
  private stop: (() => void) | null = null;
  private reads = 0;
  private running = 0;
  private rejected: { message: string; at: number } | null = null;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    if (!this.stop) {
      const off = scenes.onChange(() => void this.refresh()).catch(() => undefined);
      this.stop = () => void off.then((f) => f?.());
      void this.refresh();
    }
    return () => {
      this.listeners.delete(listener);
      if (this.listeners.size) return;
      this.stop?.();
      this.stop = null;
      this.reads++;
      this.state = nothing;
    };
  };
  get = () => this.state;

  private publish(state: State) {
    this.state = state;
    for (const listener of this.listeners) listener();
  }

  refresh = async () => {
    const read = ++this.reads;
    try {
      const view = await scenes.get();
      if (read === this.reads) this.publish({ view, error: null });
    } catch (e) {
      if (read === this.reads) this.publish({ ...this.state, error: errorText(e) });
    }
  };

  /** Sends an edit for the version on screen. A stale one fails, and what's new is read. */
  private async edit(send: Promise<SceneLibrary>) {
    try {
      const view = await send;
      this.reads++;
      this.publish({ view, error: null });
      return view;
    } catch (e) {
      void this.refresh();
      throw e;
    }
  }
  save = (view: SceneLibrary, rows: Scene[]) => this.edit(scenes.save(view, rows));
  configure = (view: SceneLibrary, id: string, setup: SceneSetup) =>
    this.edit(scenes.configure(view, id, setup));
  sync = (view: SceneLibrary, useServer?: boolean) => this.edit(scenes.sync(view, useServer));

  run = async (view: SceneLibrary, id: string): Promise<SceneRun> => {
    this.running++;
    try {
      return await scenes.run(view, id);
    } catch (e) {
      this.rejected = { message: errorText(e), at: Date.now() };
      throw e;
    } finally {
      this.running--;
      void this.refresh();
    }
  };
  restore = async (view: SceneLibrary, id: string) => {
    try {
      return await scenes.restore(view, id);
    } finally {
      void this.refresh();
    }
  };

  /** Whether a `scene-error` repeats what the run button already shows. */
  isEcho = (message: string) =>
    this.running > 0 ||
    (this.rejected?.message === message && Date.now() - this.rejected.at < ECHO_MS);
}

export const sceneStore = new SceneStore();
export const useScenes = () => useSyncExternalStore(sceneStore.subscribe, sceneStore.get);

/** This device's EQ presets, to choose from and to name. */
export function useEqPresets() {
  const [presets, setPresets] = useState<EqPreset[]>();
  useEffect(() => {
    let live = true;
    const read = () =>
      void sound.get().then(
        (v) => live && setPresets([...v.builtins, ...v.store.presets]),
        () => undefined,
      );
    read();
    const off = sound.onChange(read).catch(() => undefined);
    return () => {
      live = false;
      void off.then((f) => f?.());
    };
  }, []);
  return presets;
}

/** Checks a scene without changing playback, again whenever it changes. */
export function useScenePreview(scene: Scene | null, setup?: SceneSetup, round: unknown = 0) {
  const key = scene ? canonical({ scene, setup: setup ?? null, round }) : "";
  const latest = useRef({ scene, setup });
  const [result, setResult] = useState<{
    key: string;
    value: ScenePreview | null;
    error: string | null;
  } | null>(null);
  useEffect(() => {
    latest.current = { scene, setup };
  });
  useEffect(() => {
    if (!key) return;
    let live = true;
    const timer = setTimeout(() => {
      const draft = latest.current;
      if (!draft.scene) return;
      scenes.preview(draft.scene, draft.setup).then(
        (value) => live && setResult({ key, value, error: null }),
        (e: unknown) => live && setResult({ key, value: null, error: errorText(e) }),
      );
    }, 250);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [key]);
  return {
    preview: result?.value ?? null,
    error: result?.error ?? null,
    checking: result?.key !== key,
  };
}

// Rules -----------------------------------------------------------------------------------

/** Destinations another player owns: its sound and lights aren't ours to set. */
export const isShared = (target: Scene["target"]) =>
  target === "receiver" || target === "player" || target === "room";
/** Destinations that need choosing on each device. */
export const isMapped = (target: Scene["target"]): target is SceneEndpoint["kind"] =>
  target === "output" || isShared(target);

/** The scene as it is saved: nothing its destination can't use, and no empty settings. */
export function cleanScene(scene: Scene): Scene {
  const out: Scene = { ...scene, name: scene.name.trim() };
  if (isShared(out.target)) {
    out.eq = out.crossfeed = out.normalization = out.crossfade = out.lighting = null;
    // Only this device can mix a sound under its music, and rooms carry no soundscapes.
    if (out.target === "room" || out.ambient?.mode !== "source") out.ambient = null;
  }
  if (out.lighting?.mode === "off") out.lighting = { mode: "off" };
  if (out.ambient?.mode === "source" && out.transport === "pause") out.transport = null;
  return Object.fromEntries(
    Object.entries(out).filter(([, v]) => v !== null && v !== undefined),
  ) as unknown as Scene;
}
export const sameScene = (a: Scene, b: Scene) =>
  canonical(cleanScene(a)) === canonical(cleanScene(b));

const sameEndpoint = (a?: SceneEndpoint | null, b?: SceneEndpoint | null) =>
  canonical(a ?? null) === canonical(b ?? null);
export const isArmed = (setup?: SceneSetup) =>
  !!setup && !!(setup.schedule ?? setup.onConnect ?? (setup.shortcut || null));

/** A setup that can be saved again: a one-time schedule that has passed is over. */
export function liveSetup(setup: SceneSetup | undefined, now = Date.now()): SceneSetup {
  const { schedule, ...rest } = setup ?? {};
  return schedule && !(schedule.kind === "once" && schedule.atMs <= now)
    ? { ...rest, schedule }
    : rest;
}

/** Maps a scene to a destination and keeps what still fits it. */
export function withEndpoint(
  setup: SceneSetup | undefined,
  endpoint: SceneEndpoint | null,
): SceneSetup {
  const next: SceneSetup = { ...liveSetup(setup), endpoint };
  if (!sameEndpoint(setup?.endpoint, endpoint)) next.onConnect = null;
  return next;
}
export { sameEndpoint };

/** Connecting a device may set things up, but never starts sound. */
export const startsSound = (scene: Scene) =>
  scene.transport === "play" || scene.ambient?.mode === "source";

// Words -----------------------------------------------------------------------------------

export const targetLabels: Record<Scene["target"], string> = {
  current: "Wherever music plays now",
  local: "This device",
  output: "One of this device's outputs",
  receiver: "A receiver",
  player: "Another Tonearm player",
  room: "A listening room",
};

export const timerLabel = (timer: NonNullable<Scene["timer"]>) =>
  timer.mode === "off"
    ? "Off"
    : timer.mode === "minutes"
      ? `${timer.minutes} minutes`
      : timer.mode === "track"
        ? "End of track"
        : "End of album";

export const presetName = (id: string, presets?: readonly EqPreset[]) =>
  presets?.find((p) => p.id === id)?.name ??
  (id.startsWith("builtin:") ? id.slice("builtin:".length) : "a saved preset");

/** Everything a scene changes, one short phrase each. */
export function describeScene(scene: Scene, presets?: readonly EqPreset[]): string[] {
  const s = cleanScene(scene);
  const out: string[] = [];
  const percent = (v: number) => `${v}%`;
  if (s.volume != null) out.push(`Volume ${percent(s.volume)}`);
  if (s.ceiling != null) out.push(`At most ${percent(s.ceiling)}`);
  if (s.eq) out.push(s.eq === "off" ? "EQ off" : `EQ ${presetName(s.eq, presets)}`);
  if (s.crossfeed)
    out.push(
      `Crossfeed ${CROSSFEED_LEVELS.find((l) => l.value === s.crossfeed)?.label.toLowerCase() ?? s.crossfeed}`,
    );
  if (s.normalization)
    out.push(
      s.normalization.mode === "off"
        ? "Loudness normalization off"
        : `Loudness by ${s.normalization.mode === "auto" ? "track or album" : s.normalization.mode}, ${lufs(s.normalization.targetLufs)}`,
    );
  if (s.crossfade)
    out.push(
      s.crossfade.enabled
        ? `${s.crossfade.smart ? "Smart fades up to" : "Crossfade"} ${s.crossfade.seconds} s`
        : "Crossfade off",
    );
  if (s.lighting)
    out.push(
      `Lights ${s.lighting.mode}${s.lighting.brightness != null ? ` at ${percent(s.lighting.brightness)}` : ""}`,
    );
  if (s.ambient)
    out.push(
      s.ambient.mode === "off"
        ? "Background sound off"
        : s.ambient.mode === "source"
          ? "Plays a soundscape"
          : `Background sound at ${percent(s.ambient.level)}`,
    );
  if (s.timer) out.push(`Sleep timer ${timerLabel(s.timer).toLowerCase()}`);
  if (s.transport) out.push(s.transport === "play" ? "Plays the queue" : "Pauses");
  return out;
}

export const timeLabel = (minute: number) =>
  new Date(2000, 0, 1, Math.floor(minute / 60), minute % 60).toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
/** Monday is 1. */
export const dayName = (day: number, weekday: "short" | "long" = "short") =>
  new Date(2024, 0, day).toLocaleDateString(undefined, { weekday });

export function scheduleLabel(s: SceneSchedule): string {
  if (s.kind === "once")
    return `Once, ${new Date(s.atMs).toLocaleString(undefined, {
      weekday: "short",
      day: "numeric",
      month: "short",
      hour: "numeric",
      minute: "2-digit",
    })}`;
  const days = [...s.days].sort((a, b) => a - b);
  const text =
    days.length === 7
      ? "Every day"
      : days.join() === "1,2,3,4,5"
        ? "Weekdays"
        : days.join() === "6,7"
          ? "Weekends"
          : days.map((d) => dayName(d)).join(", ");
  return `${text}, ${timeLabel(s.minute)}`;
}

/** How this device starts a scene on its own, if it does. */
export function describeSetup(setup: SceneSetup | undefined): string[] {
  const out: string[] = [];
  if (setup?.schedule) out.push(scheduleLabel(setup.schedule));
  if (setup?.onConnect) out.push("When its output connects");
  if (setup?.shortcut) out.push("Shortcut and widget");
  return out;
}

export const reasonLabels: Record<SceneRun["reason"], string> = {
  manual: "Started by hand",
  schedule: "Schedule",
  connection: "Output connected",
  shortcut: "Shortcut",
  connect: "Tonearm Connect",
};

/** The scene's name, even after it was deleted. */
export const nameOfScene = (view: SceneLibrary, id: string) =>
  view.scenes.find((s) => s.id === id)?.name ?? "A deleted scene";

/** What to say once a scene ran or was restored. */
export const outcome = (text: string, warnings: string[]) => [text, ...warnings].join(" ");

// Notices ---------------------------------------------------------------------------------

/** A shortcut can run before the app's window exists; older results are history. */
const RECENT_MS = 120_000;

/**
 * Reports scenes that ran on their own or failed. Mount once. The buttons show their own
 * errors, so those aren't repeated.
 */
export function useSceneNotices(show: (message: string, problem: boolean) => void) {
  const { view } = useScenes();
  const latest = useRef(show);
  useEffect(() => {
    latest.current = show;
  });
  useEffect(() => {
    const off = scenes
      .onError((message) => {
        if (!sceneStore.isEcho(message)) latest.current(message, true);
      })
      .catch(() => undefined);
    return () => void off.then((f) => f?.());
  }, []);
  const seen = useRef<number | null>(null);
  useEffect(() => {
    if (!view) return;
    const run = view.lastRun;
    const first = seen.current === null;
    const last = seen.current ?? 0;
    seen.current = run?.atMs ?? 0;
    if (!run || run.atMs <= last || run.reason === "manual") return;
    if (Date.now() - run.atMs > RECENT_MS) return;
    // Later failures arrive as `scene-error`.
    if (run.error) {
      if (first) latest.current(run.error, true);
    } else latest.current(outcome(`${nameOfScene(view, run.id)} is on.`, run.warnings), false);
  }, [view]);
}
