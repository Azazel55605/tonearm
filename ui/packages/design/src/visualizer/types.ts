/** Visualizer frames, as sent by the engine (`apps/tonearm-app/src-tauri/src/visualizer.rs`). */
export type VisualizerKind =
  "spectrum" | "spectrogram" | "meters" | "scope" | "stereo" | "glow" | "spatial";

export interface VisualizerMeters {
  /** dBFS per channel; −120 is silence. */
  rms: [number, number];
  peak: [number, number];
  peakHold: [number, number];
  truePeak: number;
  /** RMS with VU ballistics, dBFS. */
  vu: [number, number];
  /** Samples at full scale in this frame. */
  clips: number;
}

export interface VisualizerFrame {
  available: boolean;
  /** Measured post-routing levels in dBFS, absent for stereo and unavailable audio. */
  spatial?: { layout: "5.1" | "7.1"; speakers: string[]; rms: number[]; peak: number[] };
  /** 64 log-spaced bands from 20 Hz to 20 kHz, dB (−90 … 0). */
  spectrum?: number[];
  /** Same bands before the peak decay used for bars. */
  spectrogram?: number[];
  meters?: VisualizerMeters;
  /** 512 points per channel, −1 … 1, starting on a rising zero crossing. */
  scope?: { left: number[]; right: number[] };
  /** Interleaved L, R pairs, −1 … 1. */
  stereo?: number[];
  /** Raw loudness and bass, 0 … 1. */
  glow?: { loudness: number; bass: number };
}

/** Opens one engine subscription; returns a function that closes it. */
export type VisualizerOpen = (
  kinds: VisualizerKind[],
  fps: number,
  onFrame: (frame: VisualizerFrame) => void,
) => () => void;

export interface VisualizerSource {
  subscribe(
    kinds: VisualizerKind[],
    fps: number,
    onFrame: (frame: VisualizerFrame) => void,
  ): () => void;
}

export type VisualizerMode = "spectrum" | "meters" | "scope";
export type VisualizerStyle =
  | "spectrum-bars"
  | "spectrum-curve"
  | "spectrum-segments"
  | "spectrum-spectrogram"
  | "meters-bars"
  | "meters-needles"
  | "scope-waveform"
  | "scope-stereo";

export interface StyleInfo {
  id: VisualizerStyle;
  mode: VisualizerMode;
  label: string;
  kind: VisualizerKind;
}

export const VISUALIZER_MODES: readonly { id: VisualizerMode; label: string }[] = [
  { id: "spectrum", label: "Spectrum" },
  { id: "meters", label: "Meters" },
  { id: "scope", label: "Scope" },
];

export const VISUALIZER_STYLES: readonly StyleInfo[] = [
  { id: "spectrum-bars", mode: "spectrum", label: "Bars", kind: "spectrum" },
  { id: "spectrum-curve", mode: "spectrum", label: "Curve", kind: "spectrum" },
  { id: "spectrum-segments", mode: "spectrum", label: "Segments", kind: "spectrum" },
  { id: "spectrum-spectrogram", mode: "spectrum", label: "Spectrogram", kind: "spectrogram" },
  { id: "meters-bars", mode: "meters", label: "Bars", kind: "meters" },
  { id: "meters-needles", mode: "meters", label: "Needles", kind: "meters" },
  { id: "scope-waveform", mode: "scope", label: "Waveform", kind: "scope" },
  { id: "scope-stereo", mode: "scope", label: "Stereo field", kind: "stereo" },
];

export const METER_FLOOR_DB = -120;
export const SPECTRUM_FLOOR_DB = -90;

const DEFAULT_STYLE: StyleInfo = {
  id: "spectrum-bars",
  mode: "spectrum",
  label: "Bars",
  kind: "spectrum",
};

export const styleInfo = (id: VisualizerStyle): StyleInfo =>
  VISUALIZER_STYLES.find((s) => s.id === id) ?? DEFAULT_STYLE;
