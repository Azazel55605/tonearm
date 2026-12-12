import { describe, expect, it } from "vitest";
import { flatGraphic, type SignalPath, type SoundStore } from "@tonearm/design";
import { isDsd, processingFormat, soundModified } from "./sound";

const bass = flatGraphic("Bass");
const builtins = [
  flatGraphic("Flat"),
  {
    ...bass,
    id: "builtin:bass",
    bands: bass.bands.map((b, i) => (i === 0 ? { ...b, gainDb: 6 } : b)),
  },
];

describe("sound helpers", () => {
  it("says when an output's settings change the sound", () => {
    const store: SoundStore = {
      presets: [],
      outputs: {
        flat: { preset: builtins[0]?.id ?? null, bypass: false, crossfeed: "off" },
        bass: { preset: "builtin:bass", bypass: false, crossfeed: "off" },
        bypassed: { preset: "builtin:bass", bypass: true, crossfeed: "off" },
        xf: { preset: null, bypass: false, crossfeed: "light" },
      },
      crossfade: { enabled: false, seconds: 6 },
    };
    expect(soundModified(store, builtins, "flat")).toBe(false);
    expect(soundModified(store, builtins, "bass")).toBe(true);
    expect(soundModified(store, builtins, "bypassed")).toBe(false);
    expect(soundModified(store, builtins, "xf")).toBe(true);
    expect(
      soundModified(store, builtins, "xf", {
        sampleRate: 44100,
        channels: 1,
        bitDepth: 16,
        encoding: "pcmInt",
      }),
    ).toBe(false);
    expect(soundModified(store, builtins, "unknown")).toBe(false);
  });

  it("uses the negotiated rate for the editor after conversion", () => {
    const source = { sampleRate: 192000, channels: 2, bitDepth: 24, encoding: "pcmInt" } as const;
    const output = { ...source, sampleRate: 44100 };
    const stage = { status: "modified", summary: "", properties: [], notes: [] } as const;
    const path = {
      stages: [
        { ...stage, kind: "source", output: source },
        { ...stage, kind: "processing", output },
      ],
    } as unknown as SignalPath;
    expect(processingFormat(path)).toEqual(output);
  });

  it("recognises DSD playback from the Signal Path", () => {
    const path = (encoding: string) =>
      ({
        stages: [
          {
            kind: "source",
            status: "bitPerfect",
            summary: "",
            output: { sampleRate: 2822400, bitDepth: 1, channels: 2, encoding },
            properties: [],
            notes: [],
          },
        ],
      }) as unknown as SignalPath;
    expect(isDsd(path("dsd"))).toBe(true);
    expect(isDsd(path("dop"))).toBe(true);
    expect(isDsd(path("pcmInt"))).toBe(false);
  });
});
