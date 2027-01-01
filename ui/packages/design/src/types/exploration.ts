import type { ArtistReference } from "./credits";

export interface PlaceHit {
  name: string;
  admin1: string | null;
  country: string | null;
  latitude: number;
  longitude: number;
}
export interface OriginPin {
  label: string;
  source: string;
  latitude: number;
  longitude: number;
}
export interface ArtistPoint {
  artistId: number;
  artist: string;
  trackCount: number;
  trackId: number;
  artworkId: number | null;
  personId: string | null;
  beginArea: string | null;
  areaHint: string | null;
  countryHint: string | null;
  origin: OriginPin | null;
}
export type OriginEdit = Pick<ArtistPoint, "artistId" | "artist" | "origin">;
export interface MapQuery {
  q?: string;
  offset?: number;
  limit?: number;
  artistId?: number;
  unknownOnly?: boolean;
}
export interface MusicMap {
  total: number;
  unknown: number;
  items: ArtistPoint[];
  /** Present for an artistId query, up to 500 eligible tracks in album order. */
  trackIds?: number[];
}
export interface OriginLookup {
  artistId: number;
  online: true;
  musicBrainzId?: string;
  place?: string;
}
export interface OriginPreview {
  candidates: ArtistReference[];
  selected: ArtistReference | null;
  places: PlaceHit[];
  certain?: boolean;
  warning?: string | null;
}

export interface MusicProfile {
  bpm: number | null;
  key: string | null;
  /** Relative measurements on a scale from 0 to 100. */
  energy: number;
  rhythm: number;
  tonal: number;
  bass: number;
  midrange: number;
  brightness: number;
}

export interface UniverseQuery {
  trackId?: number;
  limit?: number;
  seed?: number;
}
export interface MusicUniverse {
  coverage: { total: number; analysed: number };
  focus: number | null;
  nodes: {
    trackId: number;
    title: string;
    artistId: number;
    artist: string;
    albumId: number;
    artworkId: number | null;
    profile: MusicProfile;
    x: number;
    y: number;
    z: number;
  }[];
  edges: { from: number; to: number; distance: number }[];
}
