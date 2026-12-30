import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { server, type Track } from "./bridge";

import type {
  Receiver,
  Protocol,
  SavedReceiver,
  CastVideoOutput,
  CastTransition,
  CastAudioOutput,
  UpnpInfo,
  RoomAction,
} from "@tonearm/design";
import type { ConnectDetails, ConnectTarget } from "./connectBridge";
import type { RadioStatus, Station } from "./radio";
export type Target =
  | ConnectTarget
  | { kind: "shared"; id: number; device: Receiver }
  | { kind: "direct"; device: Receiver };
export interface Snapshot {
  transition?: CastTransition;
  loadId?: number;
  radio?: RadioStatus;
  radioHandoff?: boolean;
  continuation?: { station: Station; continuing: boolean };
  connect?: ConnectDetails;
  videoMode?: "listeningRoom" | "visualizer";
  videoOutput?: CastVideoOutput;
  audioOutput?: CastAudioOutput;
  muted?: boolean;
  sessionId: string;
  queue: number[];
  index: number;
  state: "stopped" | "playing" | "paused";
  positionMs: number;
  revision: number;
  shuffle: boolean;
  repeat: "off" | "all" | "one";
  volume: number | null;
  volumeIsGroup?: boolean;
  error: string | null;
}
export type Command =
  | { type: "radio"; station: Station }
  | { type: "continueRadio"; discovery: number }
  | { type: "stopRadio" }
  | { type: "load"; ids: number[]; index: number }
  | { type: "insert"; ids: number[]; next: boolean }
  | { type: "remove" | "jump"; index: number }
  | { type: "move"; from: number; to: number }
  | { type: "seek"; positionMs: number }
  | { type: "volume"; level: number }
  | { type: "adjustVolume"; delta: number }
  | { type: "mute"; muted: boolean }
  | { type: "shuffle"; enabled: boolean }
  | { type: "repeat"; mode: Snapshot["repeat"] }
  | { type: "clearUpcoming" | "play" | "pause" | "stop" | "next" | "previous" };

export const cast = {
  room: (id: number, action: RoomAction) => invoke<SavedReceiver>("cast_room", { id, action }),
  directRoom: (device: Receiver, action: RoomAction) =>
    invoke<UpnpInfo>("cast_direct_room", { device, action }),
  saved: () => server.get<SavedReceiver[]>("cast/devices"),
  save: ({ protocol, address }: Receiver) =>
    invoke<SavedReceiver>("cast_save_receiver", { protocol, address }),
  /** Checks a server receiver now. */
  checkSaved: (id: number) => invoke<SavedReceiver>("cast_check_saved", { id }),
  /** Checks a receiver this app found itself. */
  check: (device: Receiver) =>
    invoke<["available" | "busy" | "offline", UpnpInfo | null]>("cast_check", { device }),
  discover: () => invoke<Receiver[]>("cast_discover"),
  probe: (protocol: Protocol, address: string) =>
    invoke<Receiver>("cast_probe", { protocol, address }),
  join: (t: Target) =>
    t.kind === "connect"
      ? server.get<Snapshot>(`connect/players/${t.id}`)
      : t.kind === "shared"
        ? server.get<Snapshot>(`cast/devices/${t.id}/session`)
        : invoke<Snapshot>("cast_attach", { device: t.device }),
  focus: (focus: Target | null, snapshot?: Snapshot) =>
    invoke<undefined>("cast_focus", { focus, snapshot }),
  current: () => invoke<Target | null>("cast_current"),
  onSceneFocus: (apply: (target: Target | null) => void) =>
    listen<Target | null>("scene-focus", (e) => apply(e.payload)),
  onUpdate: (refresh: () => void) => listen("cast-updated", refresh),
  onVolumeError: (cb: (message: string) => void) =>
    listen<string>("volume-error", (e) => cb(e.payload)),
  snapshot: (focus: Target) => invoke<Snapshot>("cast_observe", { focus }),
  command: (
    t: Target,
    command: Command,
    revision: number | null,
    sessionId: string | null = null,
  ) =>
    t.kind === "connect"
      ? invoke<Snapshot>("connect_action", {
          id: t.id,
          request: {
            revision,
            sessionId,
            action: { type: "transport", control: { revision, command, sessionId } },
          },
        })
      : invoke<Snapshot>(t.kind === "shared" ? "cast_shared" : "cast_direct", {
          id: t.kind === "shared" ? t.id : t.device.id,
          control: { revision, command, sessionId },
        }),
  leave: () => invoke<undefined>("cast_leave"),
  tracks: async (ids: number[]) => {
    const remote = ids.filter((id) => id > 0);
    const [serverTracks, deviceTracks] = await Promise.all([
      remote.length ? server.get<Track[]>(`cast/queue/tracks?ids=${remote.join(",")}`) : [],
      Promise.all(
        ids
          .filter((id) => id < 0)
          .map((id) => invoke<Track>("local_get", { path: `tracks/${id}` })),
      ),
    ]);
    const tracks = new Map([...serverTracks, ...deviceTracks].map((t) => [t.id, t]));
    return ids.flatMap((id) => tracks.get(id) ?? []);
  },
};
