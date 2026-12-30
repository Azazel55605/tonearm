/** Scheduled stations are server-only. Ordinary saved radio stations remain
 * private, on-demand sources. The native follower owns the playback clock.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { server, type Track } from "./bridge";
import type { Send } from "./playlists";

export type ProgrammeSource =
  | { kind: "tracks"; trackIds: number[] }
  | { kind: "playlist" | "recipe" | "mix" | "station"; id: string };

export interface Programme {
  name: string;
  /** Monday is 1, Sunday is 7. */
  days: number[];
  /** Local minutes since midnight in the station's IANA time zone. */
  minute: number;
  source: ProgrammeSource;
}

export interface BroadcastDraft {
  name: string;
  timeZone: string;
  artworkId?: number | null;
  requests?: boolean;
  programmes: Programme[];
}
export interface Broadcast {
  id: string;
  owner: boolean;
  name: string;
  timeZone: string;
  artworkId: number | null;
  requests: boolean;
  programmeCount: number;
  publishedMs: number;
  revision: number;
}
export interface OwnedBroadcast extends Broadcast {
  owner: true;
  programmes: Programme[];
  members: { userId: number; username: string }[];
  unavailable: number;
}
export type BroadcastDetail =
  | OwnedBroadcast
  | (Broadcast & {
      owner: false;
      programmes: Omit<Programme, "source">[];
    });
export interface BroadcastTrack {
  startMs: number;
  endMs: number;
  track: Track;
  programme: string;
  requested: boolean;
}

export interface BroadcastLive {
  station: Broadcast;
  serverTimeMs: number;
  positionMs: number | null;
  nextProgrammeMs: number | null;
  queue: BroadcastTrack[];
  recent: BroadcastTrack[];
}

export function makeBroadcastApi(send: Send) {
  const at = (id: string) => "broadcasts/" + encodeURIComponent(id);
  // Pick only writable fields. Passing a whole owner detail is safe.
  const input = ({
    name,
    timeZone,
    requests = false,
    artworkId = null,
    programmes,
  }: BroadcastDraft) => ({ name, timeZone, requests, artworkId, programmes });
  return {
    list: () => send<Broadcast[]>("GET", "broadcasts"),
    get: (id: string) => send<BroadcastDetail>("GET", at(id)),
    create: (draft: BroadcastDraft) => send<OwnedBroadcast>("POST", "broadcasts", input(draft)),
    update: (id: string, revision: number, draft: BroadcastDraft, refresh = false) =>
      send<OwnedBroadcast>("PUT", at(id), { ...input(draft), revision, refresh }),
    remove: (id: string) => send<null>("DELETE", at(id)),
    invite: (id: string, username: string) => send<null>("PUT", at(id) + "/members", { username }),
    revoke: (id: string, userId: number) => send<null>("DELETE", at(id) + "/members/" + userId),
    request: (id: string, trackId: number) =>
      send<{ startMs: number; endMs: number }>("POST", at(id) + "/requests", { trackId }),
    live: (id: string) => send<BroadcastLive>("GET", at(id) + "/live"),
  };
}

export const broadcasts = makeBroadcastApi(server.send);

export const tuner = {
  get: () => invoke<string | null>("broadcast_get"),
  join: (id: string) => invoke<undefined>("broadcast_join", { id }),
  leave: () => invoke<undefined>("broadcast_leave"),
  onChange: (refresh: () => void) => listen("broadcast-changed", refresh),
  onError: (notice: (message: string) => void) =>
    listen<string>("broadcast-error", (e) => notice(e.payload)),
};
