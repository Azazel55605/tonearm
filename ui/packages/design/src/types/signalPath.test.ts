import { describe, expect, it } from "vitest";
import example from "../../../../../fixtures/signal-path.example.json";
import { formatAudio, overallStatus, parseSignalPath, propertyLabel } from "./signalPath";

describe("signal path contract", () => {
  it("parses the fixture shared with the Rust crate", () => {
    const path = parseSignalPath(example);
    expect(path.stages.map((s) => s.kind)).toEqual([
      "source",
      "transport",
      "decoder",
      "processing",
      "output",
    ]);
    // Same verdict as tonearm_core::signal_path::SignalPath::overall for this fixture.
    expect(overallStatus(path)).toBe("modified");
  });

  it("rejects malformed input", () => {
    expect(() => parseSignalPath({})).toThrow(/missing stages/);
    expect(() => parseSignalPath({ stages: [{ kind: "amp" }] })).toThrow(/stage 0/);
  });

  it("treats an empty path as unknown", () => {
    expect(overallStatus({ stages: [] })).toBe("unknown");
  });
});

describe("formatAudio", () => {
  it.each([
    [{ sampleRate: 44_100, bitDepth: 16, channels: 2, encoding: "pcmInt" }, "16-bit / 44.1 kHz"],
    [
      { sampleRate: 384_000, bitDepth: 32, channels: 2, encoding: "pcmFloat" },
      "32-bit float / 384 kHz",
    ],
    [{ sampleRate: 2_822_400, bitDepth: 1, channels: 2, encoding: "dsd" }, "DSD64"],
    [{ sampleRate: 5_644_800, bitDepth: 1, channels: 2, encoding: "dop" }, "DSD128 (DoP)"],
  ] as const)("%o → %s", (format, expected) => {
    expect(formatAudio(format)).toBe(expected);
  });
});

describe("propertyLabel", () => {
  it("names known keys and sentence-cases the rest", () => {
    expect(propertyLabel("sampleRate")).toBe("Sample rate");
    expect(propertyLabel("exclusiveMode")).toBe("Exclusive mode");
    expect(propertyLabel("transcoding")).toBe("Transcoding");
    expect(propertyLabel("outputBufferMs")).toBe("Output buffer ms");
  });
});
