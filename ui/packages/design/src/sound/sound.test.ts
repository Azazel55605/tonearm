import { describe, expect, it } from "vitest";
import responseFixture from "../../../../../fixtures/sound/response.json";
import storeFixture from "../../../../../fixtures/sound/store.json";
import { ApoError, exportApo, parseApo, skippedNotice } from "./apo";
import { flatGraphic, isGraphicShape, toGraphic } from "./graphic";
import { effectivePreampDb, isFlat, responseDb } from "./response";
import {
  GRAPHIC_FREQS,
  formatDb,
  formatHz,
  outputSound,
  type EqPreset,
  type SoundStore,
} from "./types";

describe("sound model", () => {
  it("matches the Rust response fixture", () => {
    const preset = responseFixture.preset as EqPreset;
    for (const [f, db] of responseFixture.points as [number, number][]) {
      expect(responseDb(preset, f, responseFixture.rate)).toBeCloseTo(db, 6);
    }
    expect(effectivePreampDb(preset, responseFixture.rate)).toBeCloseTo(
      responseFixture.effectivePreampDb,
      6,
    );
  });

  it("reads the shared store and defaults unknown outputs", () => {
    const store = storeFixture as SoundStore;
    expect(outputSound(store, "hw:CARD=DAC").crossfeed).toBe("medium");
    expect(outputSound(store, "nowhere")).toEqual({
      preset: null,
      bypass: false,
      crossfeed: "off",
    });
  });

  it("knows a flat preset", () => {
    expect(isFlat(flatGraphic("Flat"))).toBe(true);
    const boosted = flatGraphic("B");
    boosted.bands = boosted.bands.map((b, i) => (i === 0 ? { ...b, gainDb: 3 } : b));
    expect(isFlat(boosted)).toBe(false);
  });

  it("formats values for labels", () => {
    expect(formatDb(2)).toBe("+2.0 dB");
    expect(formatDb(-6.06)).toBe("−6.1 dB");
    expect(formatDb(-0.01)).toBe("0.0 dB");
    expect(formatHz(125)).toBe("125 Hz");
    expect(formatHz(1500)).toBe("1.5 kHz");
    expect(formatHz(16000)).toBe("16 kHz");
  });
});

describe("Equalizer APO files", () => {
  const autoEq = [
    "Preamp: -6.1 dB",
    "Filter 1: ON LSC Fc 105 Hz Gain 6.5 dB Q 0.70",
    "Filter 2: ON PK Fc 3200 Hz Gain -2.6 dB Q 3.00",
    "Filter 3: OFF PK Fc 5000 Hz Gain 2.0 dB Q 1.00",
    "Filter 4: ON LP Fc 18000 Hz",
  ].join("\n");

  it("imports AutoEQ presets and reports what it skipped", () => {
    const { preset, skipped } = parseApo(autoEq, "HD 650");
    expect(preset.name).toBe("HD 650");
    expect(preset.preampDb).toBe(-6.1);
    expect(preset.autoHeadroom).toBe(false);
    expect(preset.bands).toEqual([
      { kind: "lowShelf", freqHz: 105, gainDb: 6.5, q: 0.7 },
      { kind: "peak", freqHz: 3200, gainDb: -2.6, q: 3 },
    ]);
    expect(preset.id).toMatch(/^user:/);
    expect(skippedNotice(skipped)).toBe("2 filters were skipped: Filter 3 (off), Filter 4 (LP).");
    expect(skippedNotice([])).toBeNull();
  });

  it("refuses files it can't hold", () => {
    const many = Array.from(
      { length: 11 },
      (_, i) => `Filter ${i + 1}: ON PK Fc 1000 Hz Gain 1 dB Q 1`,
    );
    expect(() => parseApo(many.join("\n"), "x")).toThrow(ApoError);
    expect(() => parseApo(many.join("\n"), "x")).toThrow("up to 10");
    expect(() => parseApo("Preamp: -3 dB", "x")).toThrow("No filters");
  });

  it("exports what it imports", () => {
    const parametric = parseApo(autoEq, "HD 650").preset;
    const auto = { ...parametric, autoHeadroom: true, preampDb: -2 };
    for (const p of [parametric, auto, flatGraphic("Mine")]) {
      const back = parseApo(exportApo(p), p.name).preset;
      expect({ ...back, id: p.id }).toEqual(p);
    }
  });
});

describe("graphic presets", () => {
  it("converts a parametric preset to ten bands", () => {
    const peak: EqPreset = {
      id: "user:p",
      name: "Peak",
      preampDb: 0,
      autoHeadroom: true,
      graphic: false,
      bands: [{ kind: "peak", freqHz: 1000, gainDb: 6, q: 1 }],
    };
    const g = toGraphic(peak);
    expect(isGraphicShape(g.bands)).toBe(true);
    expect(g.graphic).toBe(true);
    expect(g.name).toBe("Peak (10 bands)");
    expect(g.id).not.toBe(peak.id);
    expect(g.bands[5]?.gainDb).toBe(6);
    expect(g.bands[0]?.gainDb).toBe(0);
    expect(g.bands.map((b) => b.freqHz)).toEqual([...GRAPHIC_FREQS]);
  });
});
