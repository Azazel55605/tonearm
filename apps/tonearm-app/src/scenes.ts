/** Listening scenes. Only Scene[] is portable. The native runner resolves the
 * local binding and checks each change before applying it. */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { SoundStore, OutputSound } from "@tonearm/design";
import type { AmbientMix } from "./bridge";

export type SceneEndpoint =
  | { kind: "output"; key: string }
  | { kind: "receiver"; id: number; uid: string }
  | { kind: "player" | "room"; id: string };
export type SceneSchedule =
  { kind: "once"; atMs: number } | { kind: "weekly"; days: number[]; minute: number };

export interface SceneSetup {
  endpoint?: SceneEndpoint | null;
  schedule?: SceneSchedule | null;
  onConnect?: string | null;
  shortcut?: boolean;
}

export interface Scene {
  id: string;
  name: string;
  target: "current" | "local" | SceneEndpoint["kind"];
  volume?: number | null;
  ceiling?: number | null;
  eq?: string | null;
  crossfeed?: OutputSound["crossfeed"] | null;
  normalization?: SoundStore["normalization"] | null;
  crossfade?: SoundStore["crossfade"] | null;
  lighting?: { mode: "off" | "ambient" | "reactive"; brightness?: number | null } | null;
  ambient?:
    | { mode: "off" }
    | { mode: "source"; mix: AmbientMix }
    | { mode: "overlay"; mix: AmbientMix; level: number }
    | null;
  timer?:
    { mode: "off" | "track" | "album" } | { mode: "minutes"; minutes: 15 | 30 | 45 | 60 } | null;
  transport?: "play" | "pause" | null;
}

export interface SceneOutput {
  id: string;
  name: string;
  key: string | null;
  trigger: boolean;
  direct: boolean;
}
export interface ScenePreview {
  ready: boolean;
  destination: string | null;
  issues: { component: string; message: string }[];
  warnings: string[];
  playing: boolean;
  remote: boolean;
}
export interface SceneRun {
  id: string;
  reason: "manual" | "schedule" | "connection" | "shortcut" | "connect";
  atMs: number;
  error: string | null;
  warnings: string[];
}
interface Catalog {
  revision: number;
  scenes: Scene[];
}
export interface SceneLibrary extends Catalog {
  scope: string;
  version: number;
  bindings: Partial<Record<string, SceneSetup>>;
  pending: boolean;
  conflict: Catalog | null;
  syncError: string | null;
  lastRun: SceneRun | null;
  active: { id: string; ceiling: number | null } | null;
  gain: { level: number; muted: boolean };
  shortcuts: boolean;
}

type View = Pick<SceneLibrary, "scope" | "version">;
// Extract just the optimistic guard, even when called with the complete view.
const guard = ({ scope, version }: View) => ({ scope, version });
export const scenes = {
  get: () => invoke<SceneLibrary>("scenes_get"),
  outputs: () => invoke<SceneOutput[]>("scenes_outputs"),
  preview: (scene: Scene, setup?: SceneSetup) =>
    invoke<ScenePreview>("scenes_preview", { scene, setup }),
  save: (view: View, rows: Scene[]) =>
    invoke<SceneLibrary>("scenes_save", { ...guard(view), scenes: rows }),
  configure: (view: View, id: string, setup: SceneSetup) =>
    invoke<SceneLibrary>("scenes_configure", { ...guard(view), id, setup }),
  sync: (view: View, useServer?: boolean) =>
    invoke<SceneLibrary>("scenes_sync", { ...guard(view), useServer }),
  run: (view: View, id: string) => invoke<SceneRun>("scenes_run", { ...guard(view), id }),
  restore: (view: View, id: string) =>
    invoke<{ warnings: string[] }>("scenes_restore", { scope: view.scope, id }),
  onChange: (refresh: () => void) => listen("scenes-changed", refresh),
  onError: (notify: (message: string) => void) =>
    listen<string>("scene-error", (e) => notify(e.payload)),
};
