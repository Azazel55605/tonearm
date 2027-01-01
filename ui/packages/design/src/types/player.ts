/**
 * UI-level models for playback views. The server API types (Phase 1) will be
 * generated from OpenAPI and mapped onto these.
 */
import type { TrackCredit } from "./credits";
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
  /** Playing now. It can't be moved or removed. */
  current?: QueueItem | undefined;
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

/** Times are relative to the track, including a CUE cut. Confidence is 0–1. */
export interface FadeEdge {
  startMs: number;
  endMs: number;
  boundaryMs: number;
  bpm: number | null;
  key: string | null;
  keyConfidence: number;
  beatConfidence: number;
  downbeatConfidence: number;
  beatsMs: number[];
  downbeatsMs: number[];
  /** RMS every 100 ms from startMs, 0–255 represents −60 to 0 dBFS. */
  energy: number[];
}

export interface SmartFadeAnalysis {
  durationMs: number;
  intro: FadeEdge;
  outro: FadeEdge;
}

/** Receiver's incoming track and the overlap with its predecessor. */
export interface CastTransition {
  id: number;
  durationMs: number;
  overlapMs: number;
  smart: boolean;
}

/** One decode of the whole track. The 0–100 values compare tracks with each other. */
export interface TrackProfile {
  bpm: number | null;
  key: string | null;
  energy: number;
  rhythm: number;
  bass: number;
  midrange: number;
  brightness: number;
  tonal: number;
}

/** What the recording sounds like. Hints only: no singer or instrument is recognised. */
export interface TrackTexture {
  vocals: "lyrics" | "instrumentalTag" | "unknown";
  textures: ("percussive" | "sustained" | "bassForward" | "bright")[];
}

/** Measured from the source file before output processing. */
export type TrackAnalysis =
  | { status: "pending" | "unavailable" }
  | {
      status: "ready";
      waveform: number[];
      smartFade?: SmartFadeAnalysis | null;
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
  /** Whole-track measurements, preferred over the tempo and key in `analysis`. */
  profile?: TrackProfile | null | undefined;
  texture?: TrackTexture | undefined;
  title: string;
  artist: string;
  album: string;
  albumArtist?: string | undefined;
  year?: number | undefined;
  trackNumber?: number | undefined;
  trackCount?: number | undefined;
  discNumber?: number | undefined;
  genre?: string | undefined;
  /** Plain names from older libraries, shown when there are no `people`. */
  credits: Credit[];
  /** Credits with an identity, which can open a person. */
  people?: TrackCredit[] | undefined;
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
  /** The app's playback trace. Older apps don't share one. */
  traceId?: string | null | undefined;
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
