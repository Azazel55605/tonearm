/**
 * Port of `tonearm_core::palette::extract`. Both implementations are tested
 * against `fixtures/palette.example.json` and must stay identical.
 *
 * Apps and the admin UI normally receive palettes from Rust (server scan or
 * local library). This port exists for the gallery, previews, and images
 * that have no precomputed palette.
 */
import { useEffect, useState, type CSSProperties } from "react";

export interface ArtPalette {
  /** Most common colour, `#rrggbb`. Tints glass. */
  dominant: string;
  /** Most colourful common colour, `#rrggbb`. Lights rims and backgrounds. */
  vibrant: string;
}

type Rgb = readonly [number, number, number];

const hex = ([r, g, b]: Rgb) =>
  "#" + [r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("");

export function extractPalette(pixels: readonly Rgb[]): ArtPalette | null {
  if (pixels.length === 0) return null;
  const count = new Uint32Array(512);
  const sr = new Uint32Array(512);
  const sg = new Uint32Array(512);
  const sb = new Uint32Array(512);
  for (const [r, g, b] of pixels) {
    const key = ((r >> 5) << 6) | ((g >> 5) << 3) | (b >> 5);
    count[key] = (count[key] ?? 0) + 1;
    sr[key] = (sr[key] ?? 0) + r;
    sg[key] = (sg[key] ?? 0) + g;
    sb[key] = (sb[key] ?? 0) + b;
  }
  const mean = (k: number): Rgb => {
    const n = count[k] ?? 1;
    return [
      Math.floor((sr[k] ?? 0) / n),
      Math.floor((sg[k] ?? 0) / n),
      Math.floor((sb[k] ?? 0) / n),
    ];
  };
  let dominant = -1;
  let vibrant = -1;
  let best = -1;
  for (let k = 0; k < 512; k++) {
    const n = count[k] ?? 0;
    if (n === 0) continue;
    if (dominant < 0 || n > (count[dominant] ?? 0)) dominant = k;
    const [r, g, b] = mean(k);
    const max = Math.max(r, g, b);
    const min = Math.min(r, g, b);
    const chroma = max - min;
    const lightness = Math.floor((max + min) / 2);
    if (lightness >= 40 && lightness <= 215 && chroma >= 48) {
      const score = n * chroma * chroma;
      if (score > best) {
        best = score;
        vibrant = k;
      }
    }
  }
  const d = hex(mean(dominant));
  return { dominant: d, vibrant: vibrant < 0 ? d : hex(mean(vibrant)) };
}

/** Downsamples an image to 32×32 and extracts its palette. Null if the image is cross-origin. */
export async function paletteFromImage(src: string): Promise<ArtPalette | null> {
  const img = new Image();
  img.crossOrigin = "anonymous";
  img.src = src;
  await img.decode();
  const canvas = document.createElement("canvas");
  canvas.width = 32;
  canvas.height = 32;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) return null;
  ctx.drawImage(img, 0, 0, 32, 32);
  try {
    const data = ctx.getImageData(0, 0, 32, 32).data;
    const px: Rgb[] = [];
    for (let i = 0; i < data.length; i += 4) {
      px.push([data[i] ?? 0, data[i + 1] ?? 0, data[i + 2] ?? 0]);
    }
    return extractPalette(px);
  } catch {
    return null; // tainted canvas
  }
}

/**
 * Palette for an artwork URL: uses `known` when given (precomputed by Rust),
 * otherwise extracts it in the browser. `fallback` is the image shown when the
 * artwork is missing or fails to load (the generated cover), so the colours
 * match what is on screen.
 */
export function useArtPalette(
  src: string | undefined,
  known?: ArtPalette,
  fallback?: string,
): ArtPalette | null {
  return useCoverPalette(src, known, fallback).palette;
}

/** Keep generated colours for tinting, but distinguish them from real
 * artwork when selecting the listener's preferred light or dark theme. */
export function useCoverPalette(src?: string, known?: ArtPalette, fallback?: string) {
  const [extracted, setExtracted] = useState<{
    key: string;
    palette: ArtPalette | null;
    real: boolean;
  } | null>(null);
  const key = `${src ?? ""}\n${fallback ?? ""}`;
  useEffect(() => {
    if (known || (!src && !fallback)) return;
    let live = true;
    const from = (url: string | undefined) =>
      url ? paletteFromImage(url).catch(() => null) : Promise.resolve(null);
    void from(src).then(async (cover) => {
      if (!live) return;
      const palette = cover ?? (await from(fallback));
      if (live) setExtracted({ key, palette, real: !!cover });
    });
    return () => {
      live = false;
    };
  }, [src, fallback, known, key]);
  if (known) return { palette: known, cover: known };
  if (extracted && extracted.key === key)
    return { palette: extracted.palette, cover: extracted.real ? extracted.palette : null };
  // undefined while an actual image is loading, null for a missing cover.
  return { palette: null, cover: src ? undefined : null };
}

/** CSS custom properties that tint glass and light backgrounds within an element. */
export function artStyle(palette: ArtPalette | null): CSSProperties {
  if (!palette) return {};
  return {
    "--ta-art-dominant": palette.dominant,
    "--ta-art-vibrant": palette.vibrant,
  } as CSSProperties;
}

const toLinear = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const toSrgb = (v: number) => (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055);

/** The luminance a cover's light stays below in the dark theme and above in the light one. With
 * the shares `ta-art-light` is used at, text on it keeps a contrast of 4.5 for any cover. */
const DARK_MOST = 0.14;
const LIGHT_LEAST = 0.19;

/** The same hue, no brighter (`dark`) or darker (`light`) than text on top of it can take. */
export function calmColour(colour: string, theme: "dark" | "light"): string {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) =>
    toLinear(parseInt(colour.slice(i, i + 2), 16) / 255),
  );
  const luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  const dim = theme === "dark" ? Math.min(1, DARK_MOST / Math.max(luminance, 1e-6)) : 1;
  const lift =
    theme === "light" && luminance < LIGHT_LEAST ? (LIGHT_LEAST - luminance) / (1 - luminance) : 0;
  return hex(
    [r, g, b].map((v) => Math.round(255 * toSrgb(v * dim + (1 - v) * lift))) as unknown as Rgb,
  );
}

/** For elements with the `ta-art-light` class: a cover's colours as light behind text. */
export function artLightStyle(palette: ArtPalette | null): CSSProperties {
  if (!palette) return {};
  return {
    "--art-dark-dominant": calmColour(palette.dominant, "dark"),
    "--art-dark-vibrant": calmColour(palette.vibrant, "dark"),
    "--art-light-dominant": calmColour(palette.dominant, "light"),
    "--art-light-vibrant": calmColour(palette.vibrant, "light"),
  } as CSSProperties;
}

/** Applies a palette to the whole document (apps have one current track). */
export function useDocumentArtPalette(palette: ArtPalette | null) {
  useEffect(() => {
    const root = document.documentElement.style;
    if (palette) {
      root.setProperty("--ta-art-dominant", palette.dominant);
      root.setProperty("--ta-art-vibrant", palette.vibrant);
    } else {
      root.removeProperty("--ta-art-dominant");
      root.removeProperty("--ta-art-vibrant");
    }
  }, [palette]);
}
