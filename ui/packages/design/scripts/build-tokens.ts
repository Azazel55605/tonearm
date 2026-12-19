/**
 * Generates CSS variables, a TypeScript module and Rust constants from
 * tokens.json, and checks WCAG contrast for the pairs listed under "contrast".
 *
 *   node scripts/build-tokens.ts           write outputs, fail on contrast errors
 *   node scripts/build-tokens.ts --check   fail if outputs are stale or contrast fails
 */
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { deflateSync } from "node:zlib";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const pkg = resolve(here, "..");
const repo = resolve(pkg, "../../..");
const OUT_CSS = resolve(pkg, "src/generated/tokens.css");
const OUT_TS = resolve(pkg, "src/generated/tokens.ts");
const OUT_RS = resolve(repo, "crates/tonearm-core/src/tokens.rs");
const ANDROID_RES = resolve(repo, "apps/tonearm-app/src-tauri/gen/android/app/src/main/res");

type Json = string | number | { [k: string]: Json };
type Tree = { [k: string]: Json };

const raw = JSON.parse(readFileSync(resolve(pkg, "tokens.json"), "utf8")) as Tree;

// ---------- helpers ----------

/** Removes "$description" style keys and the contrast spec. */
function strip(node: Json): Json {
  if (typeof node !== "object") return node;
  const out: Tree = {};
  for (const [k, v] of Object.entries(node)) {
    if (k.startsWith("$") || k === "contrast" || k === "themes") continue;
    out[k] = strip(v);
  }
  return out;
}

function flatten(node: Json, prefix: string[] = [], acc: [string[], string][] = []) {
  if (typeof node === "object") {
    for (const [k, v] of Object.entries(node)) flatten(v, [...prefix, k], acc);
  } else {
    acc.push([prefix, String(node)]);
  }
  return acc;
}

const kebab = (s: string) => s.replace(/([a-z0-9])([A-Z])/g, "$1-$2").toLowerCase();
const snake = (parts: string[]) =>
  parts
    .map((p) => kebab(p).replace(/-/g, "_"))
    .join("_")
    .toUpperCase();
const cssName = (parts: string[]) => `--ta-${parts.map(kebab).join("-")}`;

interface Rgba {
  r: number;
  g: number;
  b: number;
  a: number;
}

function parseColor(value: string): Rgba | null {
  const hex = /^#([0-9a-f]{6})$/i.exec(value);
  if (hex) {
    const n = parseInt(hex[1] ?? "", 16);
    return { r: (n >> 16) & 255, g: (n >> 8) & 255, b: n & 255, a: 1 };
  }
  const rgba = /^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*(?:,\s*([\d.]+)\s*)?\)$/i.exec(
    value,
  );
  if (rgba) {
    const [, r, g, b, a] = rgba;
    return { r: Number(r), g: Number(g), b: Number(b), a: a === undefined ? 1 : Number(a) };
  }
  return null;
}

/** CSS `color-mix(in srgb, a, b p)`: premultiplied interpolation, `p` in 0..1 is b's share. */
function mix(a: Rgba, b: Rgba, p: number): Rgba {
  const alpha = a.a * (1 - p) + b.a * p;
  const ch = (x: number, y: number) => (x * a.a * (1 - p) + y * b.a * p) / alpha;
  return { r: ch(a.r, b.r), g: ch(a.g, b.g), b: ch(a.b, b.b), a: alpha };
}

const percent = (v: string) => Number(v.replace("%", "")) / 100;

/** Source-over compositing of `fg` onto an opaque `bg`. */
function over(fg: Rgba, bg: Rgba): Rgba {
  const mix = (f: number, b: number) => Math.round(f * fg.a + b * (1 - fg.a));
  return { r: mix(fg.r, bg.r), g: mix(fg.g, bg.g), b: mix(fg.b, bg.b), a: 1 };
}

const toHex = (c: Rgba) =>
  "#" + [c.r, c.g, c.b].map((v) => v.toString(16).padStart(2, "0")).join("");

function luminance(c: Rgba): number {
  const lin = (v: number) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b);
}

function contrast(a: Rgba, b: Rgba): number {
  const la = luminance(a);
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

// ---------- resolve ----------

const tokens = strip(raw) as Tree;
const flat = flatten(tokens);
/** Partial token trees under "themes", applied over the base (dark) tokens. */
const themeTrees = Object.fromEntries(
  Object.entries((raw.themes ?? {}) as Tree).filter(([k]) => !k.startsWith("$")),
) as Record<string, Json>;
const themes = ["dark", ...Object.keys(themeTrees)];

function lookup(tree: Json, path: string): Json | undefined {
  let node: Json | undefined = tree;
  for (const p of path.split(".")) node = typeof node === "object" ? node[p] : undefined;
  return node;
}

/** Token lookups for one theme: its overrides first, then the base tokens. */
function resolver(theme: string) {
  const overlay = theme === "dark" ? undefined : strip(themeTrees[theme] ?? {});
  const get = (path: string): string => {
    const v = (overlay === undefined ? undefined : lookup(overlay, path)) ?? lookup(tokens, path);
    if (v === undefined || typeof v === "object") throw new Error(`unknown token ${path}`);
    return String(v);
  };
  const color = (path: string): Rgba => {
    const c = parseColor(get(path));
    if (!c) throw new Error(`${path} is not a color`);
    return c;
  };
  return { get, color };
}

const { get } = resolver("dark");

const glassLevels = ["thin", "regular", "thick"] as const;
type Level = (typeof glassLevels)[number];
const whiteOpaque: Rgba = { r: 255, g: 255, b: 255, a: 1 };
const blackOpaque: Rgba = { r: 0, g: 0, b: 0, a: 1 };
/** Album art is checked at both extremes: white covers are the worst case for
    light text, black covers for dark text. */
const extremes: [string, Rgba][] = [
  ["white", whiteOpaque],
  ["black", blackOpaque],
];

/** Values derived from one theme's tokens. */
function derive(theme: string) {
  const { get, color } = resolver(theme);
  const plinth = color("color.base.plinth");
  const grain = color("glass.grainHighlight");
  /** The window background, tinted by the album colour (see .ta-ambient). */
  const ground = (art: Rgba) =>
    mix(plinth, mix(art, plinth, percent(get("glass.artDarken"))), percent(get("ambient.artMix")));
  /** Brightest (or darkest) backdrop the ambient album-art layer can produce. */
  const ambient = (art: Rgba) =>
    over(grain, over({ ...art, a: Number(get("ambient.opacity")) }, ground(art)));
  /** The immersive Now Playing background for an extreme cover, scrim included. */
  const immersive = (art: Rgba) => {
    const base = over({ ...art, a: Number(get("immersive.opacity")) }, plinth);
    const field = over({ ...art, a: Number(get("immersive.fieldOpacity")) }, base);
    const secondField = over({ ...art, a: Number(get("immersive.fieldOpacity")) }, field);
    return over(grain, over(color("immersive.scrim"), secondField));
  };
  /** Opaque fallbacks used when transparency is reduced. */
  const glassSolid = Object.fromEntries(
    glassLevels.map((l) => [l, over(color(`glass.tint.${l}`), plinth)]),
  ) as Record<Level, Rgba>;
  // Panes darken what passes through them in dark themes and wash it toward
  // white in light ones (see glass.css).
  const lighten = get("glass.attenuation") === "lighten";
  const attenuate = (bg: Rgba, gain: number): Rgba =>
    lighten
      ? {
          r: 255 - (255 - bg.r) * gain,
          g: 255 - (255 - bg.g) * gain,
          b: 255 - (255 - bg.b) * gain,
          a: 1,
        }
      : { r: bg.r * gain, g: bg.g * gain, b: bg.b * gain, a: 1 };
  return { get, color, plinth, grain, ground, ambient, immersive, glassSolid, attenuate };
}

/** Expands a contrast surface name into the opaque backdrops it can appear on. */
function surfaces(name: string, d: ReturnType<typeof derive>): [string, Rgba][] {
  if (name === "ambient") return extremes.map(([n, art]) => [`ambient (${n} art)`, d.ambient(art)]);
  if (name === "immersive")
    return extremes.map(([n, art]) => [`immersive (${n} art)`, d.immersive(art)]);
  const g = /^glass\.(\w+)$/.exec(name);
  if (g) {
    const level = g[1] as Level;
    const artMix = percent(d.get("glass.artMix"));
    const transmission = Number(d.get("glass.transmission"));
    const overlayTransmission = Number(d.get("glass.overlayTransmission"));
    const lit = (bg: Rgba) => over(d.grain, over(d.color("glass.sheen"), bg));
    const checked: [string, Rgba][] = [];
    for (const [artName, art] of extremes) {
      const artColour = mix(art, d.plinth, percent(d.get("glass.artDarken")));
      const tint = mix(d.glassSolid[level], artColour, artMix);
      const label = `${name} (${artName} art tint)`;
      checked.push([label + " opaque", lit(tint)]);
      const backdrops: [string, Rgba, number][] = [
        ["plinth", d.plinth, transmission],
        ...extremes.map(([n, a]): [string, Rgba, number] => [
          `tinted ground (${n} art)`,
          d.ground(a),
          transmission,
        ]),
        ...extremes.map(([n, a]): [string, Rgba, number] => [
          `ambient (${n} art)`,
          d.ambient(a),
          transmission,
        ]),
        ...extremes.map(([n, a]): [string, Rgba, number] => [
          `immersive (${n} art)`,
          d.immersive(a),
          transmission,
        ]),
        ...extremes.map(([n, a]): [string, Rgba, number] => [
          `overlay on a ${n} cover`,
          a,
          overlayTransmission,
        ]),
      ];
      const pane = (bg: Rgba, gain: number, transparency: number) =>
        lit(over({ ...tint, a: 1 - transparency / 100 }, d.attenuate(bg, gain)));
      for (const [where, bg, gain] of backdrops) {
        for (const transparency of [0, Number(d.get("glass.defaultTransparency")), 100]) {
          const single = pane(bg, gain, transparency);
          const description = `${label} at ${transparency}% over ${where}`;
          checked.push(
            [description, single],
            [description + ", two panes", pane(single, transmission, transparency)],
          );
        }
      }
    }
    return checked;
  }
  return [[name, d.color(`color.${name}`)]];
}

// ---------- contrast check ----------

interface Spec {
  minimum: number;
  foregrounds: string[];
  surfaces: string[];
}
const failures: string[] = [];
let checked = 0;
for (const theme of themes) {
  const d = derive(theme);
  for (const [group, spec] of Object.entries(raw.contrast as unknown as Record<string, Spec>)) {
    if (group.startsWith("$")) continue;
    for (const fgName of spec.foregrounds) {
      const fg = d.color(`color.${fgName}`);
      for (const sName of spec.surfaces) {
        for (const [label, bg] of surfaces(sName, d)) {
          checked++;
          const ratio = contrast(over(fg, bg), bg);
          if (ratio < spec.minimum) {
            failures.push(
              `  ${theme} ${group}: ${fgName} on ${label} = ${ratio.toFixed(2)} (needs ${spec.minimum})`,
            );
          }
        }
      }
    }
  }
}

const dark = derive("dark");

// ---------- outputs ----------

const header =
  "Generated from ui/packages/design/tokens.json by scripts/build-tokens.ts. Do not edit.";

function buildCss(): string {
  const lines = flat.map(([p, v]) => `  ${cssName(p)}: ${v};`);
  /** Values the CSS can't derive itself, per theme. */
  const derived = (d: ReturnType<typeof derive>) => [
    ...glassLevels.map((l) => `  --ta-glass-solid-${l}: ${toHex(d.glassSolid[l])};`),
    `  --ta-ambient-worst: ${toHex(d.ambient(whiteOpaque))};`,
  ];
  const themeBlocks = Object.keys(themeTrees).flatMap((theme) => [
    `:root[data-theme="${theme}"] {`,
    `  color-scheme: ${theme === "light" ? "light" : "dark"};`,
    ...flatten(strip(themeTrees[theme] ?? {})).map(([p, v]) => `  ${cssName(p)}: ${v};`),
    ...derived(derive(theme)),
    "}",
    "",
  ]);
  const reduced = [
    ...glassLevels.map((l) => `  --ta-glass-tint-${l}: var(--ta-glass-solid-${l});`),
    ...glassLevels.map((l) => `  --ta-glass-blur-${l}: 0px;`),
    "  --ta-glass-saturate: 100%;",
    "  --ta-glass-transparency: 0%;",
    "  --ta-glass-filter-mode: none;",
    "  --ta-ambient-opacity: 0;",
  ];
  const property = (name: string, initial: string) =>
    `@property ${name} {\n  syntax: "<color>";\n  inherits: true;\n  initial-value: ${initial};\n}\n`;
  return [
    `/* ${header} */`,
    "",
    "/* Registered so album colours can transition smoothly. */",
    property("--ta-art-dominant", get("art.dominant")),
    property("--ta-art-vibrant", get("art.vibrant")),
    ":root {",
    ...lines,
    ...derived(dark),
    "  --ta-glass-transparency: var(--ta-preferred-transparency, calc(var(--ta-glass-default-transparency) * 1%));",
    "}",
    "",
    "/* Themes override the base (dark) tokens. */",
    ...themeBlocks,
    "/* Reduced transparency: glass becomes solid smoked surfaces, ambient light is off. */",
    "@media (prefers-reduced-transparency: reduce) {",
    "  :root,",
    "  :root[data-theme] {",
    ...reduced.map((l) => "  " + l),
    "  }",
    "}",
    "",
    ':root[data-transparency="reduced"] {',
    ...reduced,
    "}",
    "",
  ].join("\n");
}

function buildTs(): string {
  return [
    `// ${header}`,
    "",
    `export const tokens = ${JSON.stringify(tokens, null, 2)} as const;`,
    "",
    "export type Tokens = typeof tokens;",
    "",
    "/** Opaque glass fallbacks (tint composited over the plinth). */",
    `export const glassSolid = ${JSON.stringify(
      Object.fromEntries(glassLevels.map((l) => [l, toHex(dark.glassSolid[l])])),
      null,
      2,
    )} as const;`,
    "",
  ].join("\n");
}

function buildRs(): string {
  const out: string[] = [
    `//! Design tokens for native (Rust-drawn) surfaces such as tray icons,`,
    `//! notifications or a future native UI.`,
    `//!`,
    `//! ${header}`,
    "",
    "/// An sRGB colour with straight (non-premultiplied) alpha.",
    "#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]",
    "pub struct Rgba {",
    "    /// Red channel.",
    "    pub r: u8,",
    "    /// Green channel.",
    "    pub g: u8,",
    "    /// Blue channel.",
    "    pub b: u8,",
    "    /// Alpha channel (255 = opaque).",
    "    pub a: u8,",
    "}",
    "",
    "impl Rgba {",
    "    /// Creates a colour.",
    "    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {",
    "        Self { r, g, b, a }",
    "    }",
    "}",
    "",
  ];
  const rsColor = (name: string, c: Rgba, source: string) => {
    const a = Math.round(c.a * 255);
    out.push(`/// \`${source}\``);
    out.push(`pub const ${name}: Rgba = Rgba::new(${c.r}, ${c.g}, ${c.b}, ${a});`);
  };
  for (const [p, v] of flat) {
    const c = parseColor(v);
    if (c) rsColor(snake(p), c, v);
  }
  for (const l of glassLevels)
    rsColor(`GLASS_SOLID_${l.toUpperCase()}`, dark.glassSolid[l], "composited");
  for (const [p, v] of flat) {
    const px = /^(\d+(?:\.\d+)?)px$/.exec(v);
    if (px && (p[0] === "space" || p[0] === "radius" || p[0] === "layout")) {
      const n = Number(px[1]).toFixed(1);
      out.push(`/// \`${v}\``);
      out.push(`pub const ${snake(p)}: f32 = ${n};`);
    }
  }
  out.push("");
  return out.join("\n");
}

/** Colours for native Android surfaces (the home-screen widget). Android
    writes alpha first: #AARRGGBB. The light theme is the default resource
    and the dark theme goes in values-night, so widgets follow the system. */
function buildAndroid(theme: string): string {
  const d = derive(theme);
  const argb = (c: Rgba) =>
    "#" +
    [Math.round(c.a * 255), c.r, c.g, c.b]
      .map((v) => v.toString(16).padStart(2, "0"))
      .join("")
      .toUpperCase();
  const colors: [string, Rgba][] = [
    ["ta_surface", d.glassSolid.thick],
    ["ta_surface_raised", d.color("color.base.plinthRaised")],
    ["ta_hairline", d.color("color.line.strong")],
    ["ta_text_primary", d.color("color.text.primary")],
    ["ta_text_secondary", d.color("color.text.secondary")],
    ["ta_accent", d.color("color.accent.default")],
    ["ta_accent_on", d.color("color.accent.on")],
    ["ta_status_bit_perfect", d.color("color.status.bitPerfect")],
    ["ta_status_modified", d.color("color.status.modified")],
    ["ta_status_problem", d.color("color.status.problem")],
    ["ta_status_unknown", d.color("color.status.unknown")],
    // The widget draws its glass like glass.css; see WidgetGlass.kt.
    ["ta_plinth", d.plinth],
    ["ta_glass_sheen", d.color("glass.sheen")],
    ["ta_glass_specular", d.color("glass.specular")],
    ["ta_glass_edge", d.color("glass.edge")],
    ["ta_glass_inner_light", d.color("glass.innerLight")],
    ["ta_glass_rim_bright", d.color("glass.rim.bright")],
    ["ta_glass_rim_dim", d.color("glass.rim.dim")],
    ["ta_grain", d.grain],
    ["ta_shadow_soft", d.color("color.shadow.soft")],
    ["ta_art_dominant", d.color("art.dominant")],
    ["ta_art_vibrant", d.color("art.vibrant")],
  ];
  const fraction = (path: string) => percent(d.get(path));
  const numbers: [string, number][] = [
    ["ta_glass_art_mix", fraction("glass.artMix")],
    ["ta_glass_art_darken", fraction("glass.artDarken")],
    ["ta_glass_rim_art_mix", fraction("glass.rimArtMix")],
    ["ta_glass_transmission", Number(d.get("glass.transmission"))],
    ["ta_glass_overlay_transmission", Number(d.get("glass.overlayTransmission"))],
    ["ta_glass_transparency", Number(d.get("glass.defaultTransparency")) / 100],
    ["ta_grain_strength", Number(d.get("glass.defaultGrainStrength")) / 100],
    ["ta_ambient_opacity", Number(d.get("ambient.opacity"))],
    ["ta_ambient_art_mix", fraction("ambient.artMix")],
    ["ta_ambient_saturate", fraction("ambient.saturate")],
  ];
  return [
    '<?xml version="1.0" encoding="utf-8"?>',
    `<!-- ${header} Theme: ${theme}. -->`,
    "<resources>",
    ...colors.map(([name, c]) => `    <color name="${name}">${argb(c)}</color>`),
    ...numbers.map(
      ([name, n]) =>
        `    <item name="${name}" format="float" type="dimen">${Number(n.toFixed(4))}</item>`,
    ),
    `    <bool name="ta_glass_lighten">${d.get("glass.attenuation") === "lighten"}</bool>`,
    "</resources>",
    "",
  ].join("\n");
}

/** Spacing, corner radii and type sizes for Android, in dp and sp (1 CSS px = 1 dp; 1rem = 16sp). */
function buildAndroidDimens(): string {
  const lines: string[] = [];
  for (const [p, v] of flat) {
    const px = /^(\d+(?:\.\d+)?)px$/.exec(v);
    const rem = /^(\d+(?:\.\d+)?)rem$/.exec(v);
    const name = "ta_" + p.map((x) => x.replace(/[A-Z]/g, (c) => "_" + c.toLowerCase())).join("_");
    if (px && (p[0] === "space" || (p[0] === "radius" && p[1] !== "pill")))
      lines.push(`    <dimen name="${name}">${Number(px[1])}dp</dimen>`);
    if (rem && p[0] === "font" && p[1] === "size")
      lines.push(`    <dimen name="${name}">${Number(rem[1]) * 16}sp</dimen>`);
  }
  return [
    '<?xml version="1.0" encoding="utf-8"?>',
    `<!-- ${header} -->`,
    "<resources>",
    ...lines,
    "</resources>",
    "",
  ].join("\n");
}

// ---------- grain tiles ----------

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(buf: Buffer): number {
  let c = 0xffffffff;
  for (const byte of buf) c = (crcTable[(c ^ byte) & 0xff] ?? 0) ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function pngChunk(type: string, data: Buffer): Buffer {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, "ascii");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, crc]);
}

/** A square tile of random specks (about half the pixels) in the theme's grain
    colour and alpha on transparent: a 1-bit palette PNG. Seeded, so the
    output is the same on every build. */
function grainTile(speck: Rgba, size: number): Buffer {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 1; // bit depth
  ihdr[9] = 3; // palette
  const rowBytes = size / 8;
  const raw = Buffer.alloc((rowBytes + 1) * size);
  let x = 0x2545f491;
  for (let y = 0; y < size; y++) {
    for (let i = 0; i < rowBytes; i++) {
      x ^= x << 13;
      x ^= x >>> 17;
      x ^= x << 5;
      raw[y * (rowBytes + 1) + 1 + i] = x & 0xff;
    }
  }
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk("IHDR", ihdr),
    pngChunk("PLTE", Buffer.from([0, 0, 0, speck.r, speck.g, speck.b])),
    pngChunk("tRNS", Buffer.from([0, Math.round(speck.a * 255)])),
    // Noise doesn't compress. Store it in a single block so different zlib
    // implementations produce the same PNG bytes for the same pixels.
    pngChunk("IDAT", deflateSync(raw, { level: 0, chunkSize: raw.length + 64 })),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

const tileSize = Number(/^(\d+)px$/.exec(get("glass.grainTile"))?.[1]);
if (!tileSize || tileSize % 8) throw new Error("glass.grainTile must be a multiple of 8px");

const outputs: [string, string | Buffer][] = [
  [OUT_CSS, buildCss()],
  [OUT_TS, buildTs()],
  [OUT_RS, buildRs()],
  [resolve(ANDROID_RES, "values/tonearm_colors.xml"), buildAndroid("light")],
  [resolve(ANDROID_RES, "values-night/tonearm_colors.xml"), buildAndroid("dark")],
  [resolve(ANDROID_RES, "values/tonearm_dimens.xml"), buildAndroidDimens()],
  ...themes.map((t): [string, Buffer] => [
    resolve(pkg, `src/generated/grain-${t}.png`),
    grainTile(derive(t).grain, tileSize),
  ]),
];

const checkOnly = process.argv.includes("--check");
const stale: string[] = [];
for (const [file, content] of outputs) {
  const bytes = typeof content === "string" ? Buffer.from(content) : content;
  let current = Buffer.alloc(0);
  try {
    current = readFileSync(file);
  } catch {
    // missing file counts as stale
  }
  if (current.equals(bytes)) continue;
  if (checkOnly) stale.push(file);
  else writeFileSync(file, content);
}

console.log(`contrast: ${checked} pairs checked, ${failures.length} below minimum`);
if (failures.length) console.error(failures.join("\n"));
if (stale.length) {
  console.error(`stale generated files (run \`pnpm tokens\`):\n  ${stale.join("\n  ")}`);
}
if (failures.length || stale.length) process.exit(1);
