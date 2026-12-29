import { invoke } from "@tauri-apps/api/core";
import { server } from "./bridge";
import type { Snapshot } from "./castBridge";
import type { OutputSound } from "@tonearm/design";

export interface Choice {
  id: string;
  name: string;
}
export type ConnectTarget = { kind: "connect"; id: string; device: Choice };
export interface ConnectDetails {
  output: string;
  outputs: Choice[];
  presets: Choice[];
  sound: OutputSound;
  signalPath: unknown;
}
export interface Peer extends Choice {
  mine: boolean;
  here: boolean;
  state: Snapshot["state"];
  current: number | null;
  output: string;
  outputs: Choice[];
}
export type SavedQueue = Pick<Snapshot, "index" | "positionMs" | "shuffle" | "repeat"> & {
  ids: number[];
  continuation?: Snapshot["continuation"];
};
export interface Schedule {
  name: string;
  player: string;
  output: string;
  atMs: number;
  daily: boolean;
  ids: number[];
}
export interface Directory {
  players: Peer[];
  resume: { savedAt: number; queue: SavedQueue } | null;
  schedules: (Omit<Schedule, "atMs" | "ids"> & {
    id: number;
    atMs: number | null;
    result: string | null;
  })[];
}
export interface ConnectSettings {
  name: string;
  enabled: boolean;
  shared: boolean;
  endAction: "stop" | "restart" | "shuffleLibrary" | "radio";
  discovery?: number;
}
export type Adjustment =
  { type: "output"; id: string } | { type: "sound"; output: string; sound: OutputSound };
export const connect = {
  settings: () => invoke<ConnectSettings>("connect_settings"),
  configure: (settings: ConnectSettings) =>
    invoke<ConnectSettings>("connect_configure", { settings }),
  list: () => server.get<Directory>("connect"),
  adjust: (id: string, action: Adjustment, snapshot: Snapshot) =>
    invoke<Snapshot>("connect_action", {
      id,
      request: { action, sessionId: snapshot.sessionId, revision: snapshot.revision },
    }),
  move: (source: string | null, destination: string | null) =>
    invoke<Snapshot>("connect_move", { source, destination }),
  resume: (queue: SavedQueue) => invoke<undefined>("connect_resume", { queue }),
  schedule: (schedule: Schedule) => invoke("connect_schedule", { schedule }),
  remove: (schedule: number | null) => invoke<undefined>("connect_remove", { schedule }),
};
