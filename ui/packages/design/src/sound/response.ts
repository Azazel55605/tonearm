import type { EqBand, EqPreset } from "./types";

export interface Coefficients {
  b0: number;
  b1: number;
  b2: number;
  a1: number;
  a2: number;
}

/** RBJ Audio EQ Cookbook coefficients, normalised to a0 = 1. Shelves use Q for their slope. */
export function coefficients(band: EqBand, rate = 48000): Coefficients {
  const f0 = Math.min(band.freqHz, rate * 0.49);
  const a = Math.pow(10, band.gainDb / 40);
  const w0 = (2 * Math.PI * f0) / rate;
  const sin = Math.sin(w0);
  const cos = Math.cos(w0);
  const alpha = sin / (2 * band.q);
  const s = 2 * Math.sqrt(a) * alpha;
  let r: [number, number, number, number, number, number];
  switch (band.kind) {
    case "peak":
      r = [1 + alpha * a, -2 * cos, 1 - alpha * a, 1 + alpha / a, -2 * cos, 1 - alpha / a];
      break;
    case "lowShelf":
      r = [
        a * (a + 1 - (a - 1) * cos + s),
        2 * a * (a - 1 - (a + 1) * cos),
        a * (a + 1 - (a - 1) * cos - s),
        a + 1 + (a - 1) * cos + s,
        -2 * (a - 1 + (a + 1) * cos),
        a + 1 + (a - 1) * cos - s,
      ];
      break;
    case "highShelf":
      r = [
        a * (a + 1 + (a - 1) * cos + s),
        -2 * a * (a - 1 + (a + 1) * cos),
        a * (a + 1 + (a - 1) * cos - s),
        a + 1 - (a - 1) * cos + s,
        2 * (a - 1 - (a + 1) * cos),
        a + 1 - (a - 1) * cos - s,
      ];
      break;
  }
  const [b0, b1, b2, a0, a1, a2] = r;
  return { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 };
}

export function magnitudeDb(c: Coefficients, freq: number, rate = 48000): number {
  const w = (2 * Math.PI * freq) / rate;
  const nr = c.b0 + c.b1 * Math.cos(w) + c.b2 * Math.cos(2 * w);
  const ni = -(c.b1 * Math.sin(w) + c.b2 * Math.sin(2 * w));
  const dr = 1 + c.a1 * Math.cos(w) + c.a2 * Math.cos(2 * w);
  const di = -(c.a1 * Math.sin(w) + c.a2 * Math.sin(2 * w));
  return 10 * Math.log10((nr * nr + ni * ni) / (dr * dr + di * di));
}

/** The bands' combined gain at `freq`, without the preamp. */
export function responseDb(preset: Pick<EqPreset, "bands">, freq: number, rate = 48000): number {
  return preset.bands.reduce((sum, b) => sum + magnitudeDb(coefficients(b, rate), freq, rate), 0);
}

/** The preamp actually applied: with auto headroom, minus the largest boost (1/12-octave grid). */
export function effectivePreampDb(
  preset: Pick<EqPreset, "bands" | "preampDb" | "autoHeadroom">,
  rate = 48000,
): number {
  if (!preset.autoHeadroom) return preset.preampDb;
  let peak = 0;
  for (let k = 0; k <= 120; k++) {
    const f = Math.min(20 * Math.pow(2, k / 12), 20000);
    if (f >= rate / 2) break;
    peak = Math.max(peak, responseDb(preset, f, rate));
  }
  return preset.preampDb - peak;
}

export function isFlat(preset: EqPreset, rate = 48000): boolean {
  return (
    preset.bands.every((b) => Math.abs(b.gainDb) < 1e-9) &&
    Math.abs(effectivePreampDb(preset, rate)) < 1e-9
  );
}

/** Points from 20 Hz to 20 kHz, evenly spaced on a log scale, for drawing the curve. */
export function curvePoints(
  preset: EqPreset,
  count = 200,
  rate = 48000,
): { freq: number; db: number }[] {
  return Array.from({ length: count + 1 }, (_, i) => {
    const freq = 20 * Math.pow(Math.min(20000, rate / 2) / 20, i / count);
    return { freq, db: responseDb(preset, freq, rate) };
  });
}
