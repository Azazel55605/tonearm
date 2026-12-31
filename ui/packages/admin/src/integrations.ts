import { musicIntegrations, type DiscogsCandidate, type DiscogsRelease } from "@tonearm/design";
import type { Track } from "./api";

/** Home Assistant pairings, and what they can be allowed to do. */

export type OutputTarget = { type: "connect"; player: string } | { type: "cast"; device: number };

export interface PairableOutput {
  name: string;
  output: OutputTarget;
  kind: "group" | "cast" | "connect";
  available: boolean;
  status?: "available" | "offline" | "unknown" | "busy" | "playing";
  /** Whether its volume can be changed at all. */
  volume: boolean;
  /** Your synced scenes this output can run. */
  scenes: { id: string; name: string }[];
}
export interface PairableCard {
  id: string;
  /** Approves this version: changing the card withdraws it from Home Assistant. */
  revision: number;
  label: string;
  selection?: { type: "album" | "playlist" | "station" | "scene" };
}
export interface OutputGrant {
  output: OutputTarget;
  transport?: boolean;
  metadata?: boolean;
  volume?: boolean;
  scenes?: string[];
  cards?: { id: string; revision: number }[];
}
export interface HomePolicy {
  type: "homeAssistant";
  name: string;
  outputs: OutputGrant[];
}
export interface HomePairing {
  id: string;
  /** Unix milliseconds. */
  createdAt: number;
  policy: HomePolicy;
}
type AnyPairing = HomePairing | { policy: { type: "reader" } };

export const outputKey = (o: OutputTarget) => JSON.stringify(o);

type Request = <T>(method: string, path: string, body?: unknown) => Promise<T>;

export function integrationsApi(request: Request) {
  const send = <T>(body: Record<string, unknown>) => request<T>("POST", "/integrations", body);
  return {
    integrations: {
      ...musicIntegrations<Track>(send),
      discogsLink: (token: string) => send<{ linked: true }>({ type: "discogsLink", token }),
      discogsUnlink: () => send<{ linked: false }>({ type: "discogsUnlink" }),
      discogsSearch: (albumId: number) =>
        send<{ items: DiscogsCandidate[] }>({ type: "discogsSearch", albumId }),
      discogsPreview: (releaseId: number) =>
        send<{ release: DiscogsRelease }>({ type: "discogsPreview", releaseId }),
      discogsMatch: (albumId: number, releaseId: number | null) =>
        send<{ release: DiscogsRelease | null }>({ type: "discogsMatch", albumId, releaseId }),
      outputs: () => request<PairableOutput[]>("GET", "/jukebox/outputs"),
      cards: () => request<PairableCard[]>("GET", "/jukebox/cards"),
      /** Your Home Assistant pairings; card readers are managed in the app. */
      pairings: async () =>
        (await request<AnyPairing[]>("GET", "/jukebox/pairings")).filter(
          (p): p is HomePairing => p.policy.type === "homeAssistant",
        ),
      /** The key is returned once and never again. */
      pair: (policy: HomePolicy) =>
        request<HomePairing & { token: string }>("POST", "/jukebox/pairings", policy),
      unpair: (id: string) =>
        request<null>("DELETE", `/jukebox/pairings/${encodeURIComponent(id)}`),
    },
  };
}
