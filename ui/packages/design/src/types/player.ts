/**
 * UI-level models for playback views. The server API types (Phase 1) will be
 * generated from OpenAPI and mapped onto these.
 */
import type { ArtPalette } from "../art/palette";
import type { StageStatus } from "./signalPath";

export interface QueueItem {
  /** Unique per queue entry (the same track can be queued twice). */
  id: string;
  title: string;
  artist: string;
  album?: string | undefined;
  artUrl?: string | undefined;
  durationSec: number;
  /** A short note after the artist, e.g. "Not downloaded". */
  note?: string | undefined;
  /** Shown dimmed and can't be played (missing or not on this device). */
  unplayable?: boolean | undefined;
}

export interface Queue {
  /** Already played, oldest first. */
  history: QueueItem[];
  /** Added by the listener; plays before the context continues. */
  upNext: QueueItem[];
  /** Where playback continues from, e.g. the album or playlist that was started. */
  context: { label: string; items: QueueItem[] };
}

export interface LyricLine {
  /** Start time in milliseconds; null for unsynced lyrics. */
  timeMs: number | null;
  text: string;
}

export interface Lyrics {
  lines: LyricLine[];
  /** Where the lyrics came from, e.g. "Embedded in file" or "Copper Wire.lrc". */
  source: string;
}

export interface Credit {
  role: string;
  names: string[];
}

/** Measured from the source file on the server, before output processing. */
export type TrackAnalysis =
  | { status: "pending" | "unavailable" }
  | {
      status: "ready";
      waveform: number[];
      bpm: number | null;
      key: string | null;
      loudnessLufs: number | null;
      albumLufs?: number | null;
      albumPeakDb?: number | null;
      truePeakDb: number | null;
      dynamicRangeDb: number | null;
      loudnessRangeLu: number | null;
    };

export interface RecordingTags {
  label?: string;
  catalogNumber?: string;
  barcode?: string;
  country?: string;
  isrc?: string;
  artistId?: string;
  releaseGroupId?: string;
  releaseTrackId?: string;
  producer?: string;
  conductor?: string;
  lyricist?: string;
  remixer?: string;
  engineer?: string;
  arranger?: string;
}

export interface TrackDetailsData {
  analysis?: TrackAnalysis | undefined;
  title: string;
  artist: string;
  album: string;
  albumArtist?: string | undefined;
  year?: number | undefined;
  trackNumber?: number | undefined;
  trackCount?: number | undefined;
  discNumber?: number | undefined;
  genre?: string | undefined;
  credits: Credit[];
  file: {
    path: string;
    codec: string;
    container: string;
    sizeBytes: number;
    bitrateKbps: number;
    sampleRate: number;
    bitDepth: number;
    channels: number;
  };
  replayGain?:
    | {
        trackGainDb?: number | null;
        albumGainDb?: number | null;
        trackPeak?: number | null;
        albumPeak?: number | null;
      }
    | undefined;
  /** Levels Tonearm measured for loudness normalization; null where not measured yet. */
  levels?:
    | {
        trackLufs: number | null;
        trackPeakDb: number | null;
        albumLufs: number | null;
        albumPeakDb: number | null;
      }
    | undefined;
  musicBrainz?: { recordingId?: string; releaseId?: string } | undefined;
  recordingTags?: RecordingTags | undefined;
  acoustidId?: string | undefined;
  hasAcoustidFingerprint?: boolean | undefined;
  identifiedAs?: string | undefined;
  identificationSource?: "taggedId" | "taggedFingerprint" | "generated" | undefined;
  palette?: ArtPalette | undefined;
}

export type Delivery =
  | { kind: "original"; format: string; bitrateKbps: number }
  | { kind: "transcoded"; from: string; to: string; bitrateKbps: number; reason: string };

export interface StreamSession {
  id: string;
  user: string;
  client: { app: string; device: string };
  network: "local" | "remote";
  /** Shown to admins only. */
  address?: string | undefined;
  track: {
    title: string;
    artist: string;
    album: string;
    artUrl?: string | undefined;
    durationSec: number;
  };
  positionSec: number;
  state: "playing" | "paused";
  delivery: Delivery;
  /** Status of the Transport stage as seen by the server. */
  transport: StageStatus;
  /** Output reported by the client, e.g. "USB DAC (exclusive)". */
  output?: string | undefined;
  /** Set when the server itself hosts the playback (cast session). */
  castTo?: string | undefined;
}
