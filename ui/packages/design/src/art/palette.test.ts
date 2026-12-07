import { describe, expect, it } from "vitest";
import fixture from "../../../../../fixtures/palette.example.json";
import { extractPalette } from "./palette";

describe("extractPalette", () => {
  it("matches the Rust implementation on the shared fixture", () => {
    const pixels = fixture.pixels as [number, number, number][];
    expect(extractPalette(pixels)).toEqual(fixture.expected);
  });

  it("falls back to the dominant colour for grey artwork", () => {
    const p = extractPalette(Array.from({ length: 16 }, () => [120, 120, 120] as const));
    expect(p).toEqual({ dominant: "#787878", vibrant: "#787878" });
  });

  it("returns null for no pixels", () => {
    expect(extractPalette([])).toBeNull();
  });
});
