import type { AudioFormat, SignalPath, Stage, StageStatus } from "@tonearm/design";
import type { Format, Session, Track } from "./client";

export const mediaTypes = {
  MP3: "audio/mpeg",
  FLAC: "audio/flac",
  WAV: "audio/wav",
  ALAC: 'audio/mp4; codecs="alac"',
  AAC: 'audio/mp4; codecs="mp4a.40.2"',
  rawAAC: "audio/aac",
  Opus: 'audio/ogg; codecs="opus"',
  Vorbis: 'audio/ogg; codecs="vorbis"',
  Speex: 'audio/ogg; codecs="speex"',
  AIFF: "audio/aiff",
};
export type Codec = keyof typeof mediaTypes;
export type Support = Record<Codec, CanPlayTypeResult>;
export interface Capabilities {
  codecs: Support;
  server: Session["audio"];
  volume: boolean;
  mediaSession: boolean;
}

export function capabilities(element: HTMLAudioElement, server: Session["audio"]): Capabilities {
  const codecs = {} as Support;
  for (const name of Object.keys(mediaTypes) as Codec[])
    codecs[name] = element.canPlayType(mediaTypes[name]);
  const volume = element.volume;
  let adjustable = false;
  try {
    element.volume = 0.5;
    adjustable = element.volume === 0.5;
    element.volume = volume;
  } catch {
    /* Some mobile browsers leave volume to the hardware. */
  }
  return { codecs, server, volume: adjustable, mediaSession: "mediaSession" in navigator };
}

export const codecFor = (track: Track) =>
  track.format.codec === "AAC" && /\.aac$/i.test(track.fileName) ? "rawAAC" : track.format.codec;
export type Quality = "auto" | "original" | "mp3";

/** Browser probes are hints. Keep the next format in reserve for decoder failures. */
export function candidates(track: Track, c: Capabilities, quality: Quality): Format[] {
  const codec = codecFor(track);
  const supported = c.codecs[codec as Codec];
  const options: Format[] = [];
  if (quality === "original") return ["original"];
  if (quality === "mp3") return c.server.mp3 && c.codecs.MP3 ? ["mp3"] : [];
  if (supported) options.push("original");
  if (c.server.flac && c.codecs.FLAC && codec !== "FLAC") options.push("flac");
  if (c.server.mp3 && c.codecs.MP3) options.push("mp3");
  // For unrecognised containers and a slim server, let the decoder have the last word.
  if (!options.length) options.push("original");
  return options;
}

function stage(kind: Stage["kind"], status: StageStatus, summary: string): Stage {
  return { kind, status, summary, input: null, output: null, properties: [], notes: [] };
}

export function signalPath(
  track: Track,
  format: Format,
  c: Capabilities,
  volume: number,
  muted: boolean,
  problem: string | null,
): SignalPath {
  const { codec, sampleRate, bitDepth, channels, lossless } = track.format;
  const source = stage("source", "unknown", codec + (lossless ? " · Lossless" : ""));
  const pcm: AudioFormat | null =
    sampleRate &&
    bitDepth &&
    channels &&
    (["FLAC", "ALAC"].includes(codec) || (["WAV", "AIFF"].includes(codec) && bitDepth <= 24))
      ? { sampleRate, bitDepth, channels, encoding: "pcmInt" }
      : null;
  source.output = pcm;
  const transport = stage(
    "transport",
    format === "original" ? "bitPerfect" : "modified",
    format === "original"
      ? "Original file"
      : format === "flac"
        ? `${codec} → FLAC on server`
        : `${codec} → MP3 on server · 320 kbps`,
  );
  transport.input = pcm;
  if (format === "original") transport.output = pcm;
  if (format === "mp3") {
    transport.properties.push(
      { key: "sampleRate", configured: "48 kHz", reported: null },
      { key: "channels", configured: "Stereo", reported: null },
    );
    transport.notes.push("Lossy conversion with FFmpeg.");
  }
  if (format === "flac")
    transport.notes.push(
      "Server conversion using FLAC. The original source limits the available detail.",
    );
  const decoder = stage("decoder", problem ? "problem" : "unknown", "Browser decoder");
  const support = c.codecs[codecFor(track) as Codec];
  decoder.properties.push({
    key: "Original format",
    configured: codec,
    reported: support || "Not advertised",
  });
  if (format !== "original") {
    const delivered = format === "flac" ? "FLAC" : "MP3";
    decoder.properties.push({
      key: "Delivered format",
      configured: delivered,
      reported: c.codecs[delivered] || "Not advertised",
    });
  }
  if (problem) decoder.notes.push(problem);
  const level = stage(
    "processing",
    muted || volume !== 100 ? "modified" : "unknown",
    muted ? "Muted" : c.volume ? `Browser volume · ${volume}%` : "System volume",
  );
  const output = stage("output", "unknown", "Browser and system audio");
  output.notes.push(
    "The browser does not verify the DAC format, system mixing or exclusive output.",
  );
  return { stages: [source, transport, decoder, level, output] };
}
