import { responseDb } from "./response";
import {
  GRAPHIC_FREQS,
  GRAPHIC_Q,
  GRAPHIC_RANGE_DB,
  newPresetId,
  type EqBand,
  type EqPreset,
} from "./types";

/** True when the bands are the graphic EQ's ten Peak bands. */
export function isGraphicShape(bands: readonly EqBand[]): boolean {
  return (
    bands.length === GRAPHIC_FREQS.length &&
    bands.every(
      (b, i) =>
        b.kind === "peak" && b.freqHz === GRAPHIC_FREQS[i] && Math.abs(b.q - GRAPHIC_Q) < 1e-9,
    )
  );
}

export function flatGraphic(name: string): EqPreset {
  return {
    id: newPresetId(),
    name,
    preampDb: 0,
    autoHeadroom: true,
    graphic: true,
    bands: GRAPHIC_FREQS.map((freqHz) => ({ kind: "peak", freqHz, gainDb: 0, q: GRAPHIC_Q })),
  };
}

/** A new graphic preset approximating `preset`: each band takes the curve's gain at its
 * frequency, rounded to 0.5 dB. The original is left as it is. */
export function toGraphic(preset: EqPreset, rate = 48000): EqPreset {
  return {
    ...flatGraphic(`${preset.name} (10 bands)`),
    preampDb: preset.preampDb,
    autoHeadroom: preset.autoHeadroom,
    bands: GRAPHIC_FREQS.map((freqHz) => {
      const g = Math.round(responseDb(preset, Math.min(freqHz, rate * 0.49), rate) * 2) / 2;
      const gainDb = Math.min(GRAPHIC_RANGE_DB, Math.max(-GRAPHIC_RANGE_DB, g)) || 0;
      return { kind: "peak", freqHz, gainDb, q: GRAPHIC_Q };
    }),
  };
}
