/** The same recipe works on a server account or in the device index.
 * All source IDs, pins and exclusions must belong to that one library.
 */
import type {
  MusicProfile,
  MusicUniverse,
  UniverseQuery,
  OriginEdit,
  MapQuery,
  MusicMap,
} from "@tonearm/design";
import type { Track } from "./bridge";
import { makePlaylistApi, type Send } from "./playlists";
import type { RadioSeed } from "./radio";

export type { MusicProfile, UniverseQuery, MusicUniverse } from "@tonearm/design";

export interface TextureHints {
  vocals: "lyrics" | "instrumentalTag" | "unknown";
  textures: ("percussive" | "sustained" | "bassForward" | "bright")[];
}

export interface MixRecipe {
  sources?: RadioSeed[];
  onlySources?: boolean;
  mode?: "forYou" | "rediscover" | "unheard";
  minutes?: number;
  discovery?: number;
  minBpm?: number | null;
  maxBpm?: number | null;
  curve?: "balanced" | "rising" | "falling" | "peak" | "steady";
  fadeSeconds?: number;
}

export interface SavedRecipe {
  id: string;
  name: string;
  available: boolean;
  updatedAt: number;
  recipe: Required<MixRecipe>;
}

export interface MixTransition {
  from: number;
  to: number;
  reason: "album" | "format" | "short" | "off" | "fixed" | "smart";
  overlapMs: number;
  plan: { lengthMs: number; startMs: number; confidence: number; downbeat: boolean } | null;
}

export interface MixPreview {
  seed: number;
  entries: { track: Track; reasons: string[]; profile: MusicProfile | null }[];
  durationMs: number;
  transitions: MixTransition[];
  coverage: { total: number; analysed: number };
}

export interface MixDraw {
  recipe?: MixRecipe;
  seed?: number;
  /** Supply a complete edited order to check timings or replace a single entry. */
  trackIds?: number[];
  replaceId?: number;
  exclude?: number[];
}

export function makeDiscoveryApi(send: Send) {
  const path = "discovery/recipes";
  const at = (id: string) => path + "/" + encodeURIComponent(id);
  return {
    map: (query: MapQuery = {}) => send<MusicMap>("POST", "discovery/map", query),
    universe: (query: UniverseQuery = {}) =>
      send<MusicUniverse>("POST", "discovery/universe", query),
    setOrigin: (edit: OriginEdit) => send<null>("PUT", "discovery/origin", edit),
    picks: (recipe: MixRecipe = {}) => send<MixPreview>("POST", "discovery/picks", recipe),
    preview: (draw: MixDraw = {}) => send<MixPreview>("POST", "discovery/preview", draw),
    list: () => send<SavedRecipe[]>("GET", path),
    get: (id: string) => send<SavedRecipe>("GET", at(id)),
    create: (name: string, recipe: MixRecipe) => send<SavedRecipe>("POST", path, { name, recipe }),
    update: (id: string, name: string, recipe: MixRecipe) =>
      send<SavedRecipe>("PUT", at(id), { name, recipe }),
    remove: (id: string) => send<null>("DELETE", at(id)),
    savePlaylist: (name: string, preview: Pick<MixPreview, "entries">, description = "") =>
      makePlaylistApi(send).create(
        name,
        description,
        preview.entries.map((e) => e.track.id),
      ),
  };
}
