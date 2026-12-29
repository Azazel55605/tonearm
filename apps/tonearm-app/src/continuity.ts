/** Native queue snapshots, redacted playback traces and Android route preferences. */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { PlaybackSample } from "@tonearm/design";
import type { Snapshot } from "./castBridge";

export type SessionGuard = Pick<Snapshot, "sessionId" | "revision">;

export interface SavedSession extends Pick<
  Snapshot,
  "index" | "positionMs" | "repeat" | "shuffle" | "state"
> {
  id: string;
  name: string;
  updatedAt: number;
  trackCount: number;
  trackId: number;
  radio: boolean;
}

export interface SessionDirectory {
  guard: SessionGuard;
  canSave: boolean;
  canUndo: boolean;
  canRedo: boolean;
  sessions: SavedSession[];
}

/** Pass the guard from the view the listener actually edited. Never retry a stale edit. */
export const sessions = {
  get: () => invoke<SessionDirectory>("sessions_get"),
  save: (guard: SessionGuard, name: string) => invoke<string>("sessions_save", { guard, name }),
  open: (guard: SessionGuard, id: string) => invoke<undefined>("sessions_open", { guard, id }),
  remove: (id: string) => invoke<undefined>("sessions_delete", { id }),
  edit: (guard: SessionGuard, action: "undo" | "redo") =>
    invoke<undefined>("sessions_edit", { guard, action }),
  onChange: (refresh: () => void) => listen("sessions-changed", refresh),
};

export const timeline = {
  get: (after?: number) => invoke<PlaybackSample[]>("diagnostics_get", { after }),
  mark: () => invoke<PlaybackSample[]>("diagnostics_mark"),
  preview: (around?: number) =>
    invoke<{ id: number; text: string }>("diagnostics_preview", { around }),
  export: (id: number) => invoke<string | null>("diagnostics_export", { id }),
};

export const headphoneResume = {
  get: (id: string) =>
    invoke<{ available: boolean; enabled: boolean }>("headphone_resume_get", { id }),
  set: (id: string, enabled: boolean) => invoke<undefined>("headphone_resume_set", { id, enabled }),
};
