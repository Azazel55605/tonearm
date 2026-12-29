/** Sound settings, in the JSON shape of `tonearm_core::sound`. */

export type BandKind = "peak" | "lowShelf" | "highShelf";

export interface EqBand {
  kind: BandKind;
  freqHz: number;
  gainDb: number;
  q: number;
}

export interface EqPreset {
  /** `builtin:<name>` for starters, `user:<uuid>` for the user's own. */
  id: string;
  name: string;
  preampDb: number;
  /** Lowers the preamp by the curve's largest boost, so boosts can't clip. */
  autoHeadroom: boolean;
  /** Ten Peak bands at GRAPHIC_FREQS, edited with sliders. */
  graphic: boolean;
  bands: EqBand[];
}

export type Crossfeed = "off" | "light" | "medium" | "strong";

export interface OutputSound {
  channels?: "auto" | "stereo" | "surround51" | "surround71";
  preset: string | null;
  bypass: boolean;
  crossfeed: Crossfeed;
}

export interface Crossfade {
  /** Adapt the length to the two tracks. Omitted means fixed length. */
  smart?: boolean;
  enabled: boolean;
  seconds: number;
}

export interface Normalization {
  mode: "off" | "track" | "album" | "auto";
  source: "measured" | "replayGain";
  targetLufs: number;
  peakProtection: boolean;
}

export const DEFAULT_NORMALIZATION: Normalization = {
  mode: "off",
  source: "measured",
  targetLufs: -18,
  peakProtection: true,
};

export interface SoundStore {
  normalization?: Normalization;
  presets: EqPreset[];
  outputs: Record<string, OutputSound>;
  crossfade: Crossfade;
}

export const MAX_BANDS = 10;
export const GRAPHIC_FREQS = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000] as const;
export const GRAPHIC_Q = 1.41;
/** Graphic sliders run from −12 to +12 dB. */
export const GRAPHIC_RANGE_DB = 12;

export const DEFAULT_OUTPUT_SOUND: OutputSound = { preset: null, bypass: false, crossfeed: "off" };
export const DEFAULT_CROSSFADE: Crossfade = { enabled: false, seconds: 6 };

export const CROSSFEED_LEVELS: readonly { value: Crossfeed; label: string }[] = [
  { value: "off", label: "Off" },
  { value: "light", label: "Light" },
  { value: "medium", label: "Medium" },
  { value: "strong", label: "Strong" },
];

export const BAND_KINDS: readonly { value: BandKind; label: string }[] = [
  { value: "peak", label: "Peak" },
  { value: "lowShelf", label: "Low shelf" },
  { value: "highShelf", label: "High shelf" },
];

const clamp = (v: number, lo: number, hi: number, fallback: number) =>
  Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : fallback;

/** The band within the supported ranges (same limits as the engine). */
export function clampBand(b: EqBand): EqBand {
  return {
    kind: b.kind,
    freqHz: clamp(b.freqHz, 20, 20000, 1000),
    gainDb: clamp(b.gainDb, -24, 24, 0),
    q: clamp(b.q, 0.1, 10, 0.71),
  };
}

export const clampPreamp = (v: number) => clamp(v, -24, 24, 0);

export function newPresetId(): string {
  return `user:${crypto.randomUUID()}`;
}

export function emptyStore(): SoundStore {
  return { presets: [], outputs: {}, crossfade: { ...DEFAULT_CROSSFADE } };
}

export function outputSound(store: SoundStore, outputId: string): OutputSound {
  return store.outputs[outputId] ?? { ...DEFAULT_OUTPUT_SOUND };
}

/** "+2.0 dB", "−6.1 dB" (true minus sign), "0.0 dB". */
export function formatDb(v: number, unit = true): string {
  const r = Math.round(v * 10) / 10;
  const text = `${r < 0 ? "−" : r > 0 ? "+" : ""}${Math.abs(r).toFixed(1)}`;
  return unit ? `${text} dB` : text;
}

/** "125 Hz", "1 kHz", "1.5 kHz". */
export function formatHz(f: number): string {
  return f >= 1000 ? `${Number((f / 1000).toFixed(1))} kHz` : `${Math.round(f)} Hz`;
}
