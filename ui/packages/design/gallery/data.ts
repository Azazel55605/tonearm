import { generatedCover, parseSignalPath, type NowPlayingTrack } from "../src";
import example from "../../../../fixtures/signal-path.example.json";

// All names below are invented for the gallery.
export const albums = [
  { title: "Quiet Machinery", artist: "Lena Osk", badge: "24/96" },
  { title: "Harbour Lights", artist: "The Northern Sound", badge: "16/44.1" },
  { title: "Field Recordings II", artist: "Marta Vell", badge: "DSD64" },
  { title: "Slow Signal", artist: "Kito & Rhee", badge: "24/192" },
  { title: "Paper Houses", artist: "Juniper Hale", badge: "24/48" },
  { title: "Undertow", artist: "Ost Ensemble", badge: "16/44.1" },
  { title: "Low Orbit", artist: "Sanna Ríos", badge: "24/96" },
  { title: "Velvet Static", artist: "The Long Afternoon", badge: "24/88.2" },
];

export const track: NowPlayingTrack = {
  title: "Copper Wire",
  artist: "Lena Osk",
  album: "Quiet Machinery",
  durationSec: 287,
  artUrl: generatedCover("Lena Osk — Quiet Machinery"),
};

export const tracks = [
  { title: "Before the Needle Drops", durationSec: 194, format: "24/96" },
  { title: "Copper Wire", durationSec: 287, format: "24/96" },
  { title: "A Room With No Echo", durationSec: 341, format: "24/96" },
  { title: "Idle Hands, Idle Motors", durationSec: 228, format: "24/96" },
  { title: "Groove Wear", durationSec: 402, format: "24/96" },
];

export const modifiedPath = parseSignalPath(example);

export const bitPerfectPath = parseSignalPath({
  stages: modifiedPath.stages.map((s) =>
    s.kind === "processing"
      ? {
          ...s,
          status: "bitPerfect",
          summary: "No processing",
          output: s.input,
          properties: [],
          notes: [],
        }
      : s.kind === "output"
        ? {
            ...s,
            status: "bitPerfect",
            summary: "ALSA hw:1,0 · exclusive",
            input: s.input && { ...s.input, sampleRate: 96000 },
            properties: [
              { key: "sampleRate", configured: "96000", reported: "96000" },
              { key: "exclusiveMode", configured: "on", reported: "on" },
            ],
            notes: [],
          }
        : s,
  ),
});
