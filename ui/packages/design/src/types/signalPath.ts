/**
 * Signal Path types. Mirrors `tonearm_core::signal_path`; the shared fixture
 * `fixtures/signal-path.example.json` is checked by tests on both sides.
 */

export type StageKind = "source" | "transport" | "decoder" | "processing" | "output";
export type StageStatus = "bitPerfect" | "unknown" | "modified" | "problem";
export type SampleEncoding = "pcmInt" | "pcmFloat" | "dsd" | "dop";

export interface AudioFormat {
  sampleRate: number;
  bitDepth: number;
  channels: number;
  encoding: SampleEncoding;
}

export interface StageProperty {
  key: string;
  configured: string | null;
  reported: string | null;
}

export interface Stage {
  kind: StageKind;
  status: StageStatus;
  summary: string;
  input: AudioFormat | null;
  output: AudioFormat | null;
  properties: StageProperty[];
  notes: string[];
}

export interface SignalPath {
  stages: Stage[];
}

export const STAGE_KINDS: readonly StageKind[] = [
  "source",
  "transport",
  "decoder",
  "processing",
  "output",
];

/** Ordered best to worst, matching the Rust `Ord` implementation. */
export const STATUS_ORDER: readonly StageStatus[] = [
  "bitPerfect",
  "unknown",
  "modified",
  "problem",
];

export const STATUS_LABEL: Record<StageStatus, string> = {
  bitPerfect: "Bit-perfect",
  unknown: "Unknown",
  modified: "Modified",
  problem: "Problem",
};

export const STAGE_LABEL: Record<StageKind, string> = {
  source: "Source",
  transport: "Transport",
  decoder: "Decoder",
  processing: "Processing",
  output: "Output",
};

/** Worst status across stages; `unknown` when there are none. */
export function overallStatus(path: SignalPath): StageStatus {
  let worst = -1;
  for (const s of path.stages) worst = Math.max(worst, STATUS_ORDER.indexOf(s.status));
  return STATUS_ORDER[worst] ?? "unknown";
}

/** "24-bit / 96 kHz", "DSD64", "32-bit float / 384 kHz". */
export function formatAudio(f: AudioFormat): string {
  if (f.encoding === "dsd" || f.encoding === "dop") {
    const multiple = Math.round(f.sampleRate / 44_100);
    const name = `DSD${multiple}`;
    return f.encoding === "dop" ? `${name} (DoP)` : name;
  }
  const khz = f.sampleRate / 1000;
  const rate = Number.isInteger(khz) ? `${khz}` : khz.toFixed(1);
  const depth = f.encoding === "pcmFloat" ? `${f.bitDepth}-bit float` : `${f.bitDepth}-bit`;
  return `${depth} / ${rate} kHz`;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;
const oneOf = <T extends string>(v: unknown, opts: readonly T[]): v is T =>
  typeof v === "string" && (opts as readonly string[]).includes(v);
const strOrNull = (v: unknown) => v === null || typeof v === "string";

function isFormat(v: unknown): v is AudioFormat {
  return (
    isObj(v) &&
    typeof v.sampleRate === "number" &&
    typeof v.bitDepth === "number" &&
    typeof v.channels === "number" &&
    oneOf(v.encoding, ["pcmInt", "pcmFloat", "dsd", "dop"] as const)
  );
}

/** Validates untrusted JSON (e.g. from the engine or server) as a SignalPath. */
export function parseSignalPath(v: unknown): SignalPath {
  if (!isObj(v) || !Array.isArray(v.stages)) throw new TypeError("signal path: missing stages");
  for (const [i, s] of v.stages.entries()) {
    const ok =
      isObj(s) &&
      oneOf(s.kind, STAGE_KINDS) &&
      oneOf(s.status, STATUS_ORDER) &&
      typeof s.summary === "string" &&
      (s.input === null || isFormat(s.input)) &&
      (s.output === null || isFormat(s.output)) &&
      Array.isArray(s.properties) &&
      s.properties.every(
        (p) =>
          isObj(p) && typeof p.key === "string" && strOrNull(p.configured) && strOrNull(p.reported),
      ) &&
      Array.isArray(s.notes) &&
      s.notes.every((n) => typeof n === "string");
    if (!ok) throw new TypeError(`signal path: stage ${i} is malformed`);
  }
  return v as unknown as SignalPath;
}

const PROPERTY_LABELS: Record<string, string> = {
  sampleRate: "Sample rate",
  bitDepth: "Bit depth",
  exclusiveMode: "Exclusive mode",
  replayGain: "ReplayGain",
  dsd: "DSD",
};

/** Readable label for a stage property key, e.g. `sampleRate` → "Sample rate". */
export function propertyLabel(key: string): string {
  const known = PROPERTY_LABELS[key];
  if (known) return known;
  const words = key.replace(/([a-z0-9])([A-Z])/g, "$1 $2").toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
}
