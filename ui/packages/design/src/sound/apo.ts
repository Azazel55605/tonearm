import { isGraphicShape } from "./graphic";
import {
  MAX_BANDS,
  clampBand,
  clampPreamp,
  newPresetId,
  type BandKind,
  type EqBand,
  type EqPreset,
} from "./types";

/** A file Tonearm can't turn into a preset; the message says why. */
export class ApoError extends Error {}

const KINDS: Record<string, BandKind> = {
  PK: "peak",
  PEQ: "peak",
  LSC: "lowShelf",
  HSC: "highShelf",
};
const CODES: Record<BandKind, string> = { peak: "PK", lowShelf: "LSC", highShelf: "HSC" };
const FILTER = /^filter\s*(\d*)\s*:\s*(on|off)\s+([a-z]+)(.*)$/i;
const PREAMP = /^preamp\s*:\s*(-?[\d.]+)\s*db/i;
const AUTO = /^#\s*auto headroom:\s*(on|off)/i;

function param(rest: string, key: string): number | undefined {
  const m = new RegExp(`\\b${key}\\s+(-?[\\d.]+)`, "i").exec(rest);
  return m ? Number(m[1]) : undefined;
}

/** Reads an Equalizer APO / AutoEQ `ParametricEQ.txt`. Unsupported or disabled filters are
 * skipped and listed. */
export function parseApo(text: string, name: string): { preset: EqPreset; skipped: string[] } {
  const bands: EqBand[] = [];
  const skipped: string[] = [];
  let preampDb = 0;
  let hasPreamp = false;
  let auto: boolean | undefined;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    const autoMatch = AUTO.exec(line);
    if (autoMatch) {
      auto = autoMatch[1]?.toLowerCase() === "on";
      continue;
    }
    if (line.startsWith("#") || line === "") continue;
    const pre = PREAMP.exec(line);
    if (pre) {
      preampDb = Number(pre[1]);
      hasPreamp = true;
      continue;
    }
    const m = FILTER.exec(line);
    if (!m) continue;
    const label = `Filter ${m[1] || bands.length + skipped.length + 1}`;
    const type = (m[3] ?? "").toUpperCase();
    const kind = KINDS[type];
    if (m[2]?.toLowerCase() === "off") {
      skipped.push(`${label} (off)`);
      continue;
    }
    if (!kind) {
      skipped.push(`${label} (${type})`);
      continue;
    }
    const rest = m[4] ?? "";
    const freqHz = param(rest, "Fc");
    const gainDb = param(rest, "Gain");
    if (freqHz === undefined || gainDb === undefined) {
      skipped.push(`${label} (incomplete)`);
      continue;
    }
    bands.push(clampBand({ kind, freqHz, gainDb, q: param(rest, "Q") ?? 0.71 }));
  }
  if (bands.length > MAX_BANDS) {
    throw new ApoError(`This file has ${bands.length} filters. Tonearm presets hold up to 10.`);
  }
  if (bands.length === 0) throw new ApoError("No filters Tonearm can use were found in this file.");
  return {
    preset: {
      id: newPresetId(),
      name,
      preampDb: clampPreamp(preampDb),
      autoHeadroom: auto ?? !hasPreamp,
      graphic: isGraphicShape(bands),
      bands,
    },
    skipped,
  };
}

/** Writes a preset in the same format. Auto headroom goes in a comment that APO ignores. */
export function exportApo(preset: EqPreset): string {
  const lines = [
    `# ${preset.name}`,
    "# Exported from Tonearm",
    `# Auto headroom: ${preset.autoHeadroom ? "on" : "off"}`,
    `Preamp: ${preset.preampDb} dB`,
    ...preset.bands.map(
      (b, i) =>
        `Filter ${i + 1}: ON ${CODES[b.kind]} Fc ${b.freqHz} Hz Gain ${b.gainDb} dB Q ${b.q}`,
    ),
  ];
  return `${lines.join("\n")}\n`;
}

/** "2 filters were skipped: Filter 3 (off), Filter 4 (LP).", or null. */
export function skippedNotice(skipped: string[]): string | null {
  if (skipped.length === 0) return null;
  const n = skipped.length;
  return `${n} ${n === 1 ? "filter was" : "filters were"} skipped: ${skipped.join(", ")}.`;
}
