/**
 * Generates CSS variables, a TypeScript module and Rust constants from
 * tokens.json, and checks WCAG contrast for the pairs listed under "contrast".
 *
 *   node scripts/build-tokens.ts           write outputs, fail on contrast errors
 *   node scripts/build-tokens.ts --check   fail if outputs are stale or contrast fails
 */
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const pkg = resolve(here, "..");
const repo = resolve(pkg, "../../..");
const OUT_CSS = resolve(pkg, "src/generated/tokens.css");
const OUT_TS = resolve(pkg, "src/generated/tokens.ts");
const OUT_RS = resolve(repo, "crates/tonearm-core/src/tokens.rs");

type Json = string | number | { [k: string]: Json };
type Tree = { [k: string]: Json };

const raw = JSON.parse(readFileSync(resolve(pkg, "tokens.json"), "utf8")) as Tree;

// ---------- helpers ----------

/** Removes "$description" style keys and the contrast spec. */
function strip(node: Json): Json {
  if (typeof node !== "object") return node;
  const out: Tree = {};
  for (const [k, v] of Object.entries(node)) {
    if (k.startsWith("$") || k === "contrast") continue;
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
const get = (path: string): string => {
  const parts = path.split(".");
  let node: Json = tokens;
  for (const p of parts) {
    const next: Json | undefined = typeof node === "object" ? node[p] : undefined;
    if (next === undefined) throw new Error(`unknown token ${path}`);
    node = next;
  }
  return String(node);
};
const color = (path: string): Rgba => {
  const c = parseColor(get(path));
  if (!c) throw new Error(`${path} is not a color`);
  return c;
};

const plinth = color("color.base.plinth");
const white: Rgba = { r: 255, g: 255, b: 255, a: Number(get("ambient.opacity")) };
/** Brightest backdrop the ambient album-art layer can produce. */
const grain = color("glass.grainHighlight");
const ambientWorst = over(grain, over(white, plinth));
const glassLevels = ["thin", "regular", "thick"] as const;
/** Opaque fallbacks used when transparency is reduced. */
const glassSolid = Object.fromEntries(
  glassLevels.map((l) => [l, over(color(`glass.tint.${l}`), plinth)]),
) as Record<(typeof glassLevels)[number], Rgba>;

const whiteOpaque: Rgba = { r: 255, g: 255, b: 255, a: 1 };
const artMix = percent(get("glass.artMix"));
/** Brightest backdrop of the immersive Now Playing background, scrim included. */
const immersiveWorst = (() => {
  const art = over({ ...whiteOpaque, a: Number(get("immersive.opacity")) }, plinth);
  const field = over({ ...whiteOpaque, a: Number(get("immersive.fieldOpacity")) }, art);
  const secondField = over({ ...whiteOpaque, a: Number(get("immersive.fieldOpacity")) }, field);
  return over(grain, over(color("immersive.scrim"), secondField));
})();

/** Expands a contrast surface name into the opaque backdrops it can appear on. */
function surfaces(name: string): [string, Rgba][] {
  if (name === "ambient") return [["ambient (worst case)", ambientWorst]];
  if (name === "immersive") return [["immersive (worst case)", immersiveWorst]];
  const g = /^glass\.(\w+)$/.exec(name);
  if (g) {
    const level = g[1] as (typeof glassLevels)[number];
    const artColour = mix(whiteOpaque, plinth, percent(get("glass.artDarken")));
    const tint = mix(glassSolid[level], artColour, artMix);
    const lit = (bg: Rgba) => over(grain, over(color("glass.sheen"), bg));
    const checked: [string, Rgba][] = [[name + " opaque", lit(tint)]];
    const transmission = Number(get("glass.transmission"));
    const overlayTransmission = Number(get("glass.overlayTransmission"));
    const backdrops: [string, Rgba, number][] = [
      ["plinth", plinth, transmission],
      ["ambient", ambientWorst, transmission],
      ["immersive", immersiveWorst, transmission],
      ["overlay on a white cover", whiteOpaque, overlayTransmission],
    ];
    const pane = (bg: Rgba, gain: number, transparency: number) => {
      const filtered = { r: bg.r * gain, g: bg.g * gain, b: bg.b * gain, a: 1 };
      return lit(over({ ...tint, a: 1 - transparency / 100 }, filtered));
    };
    for (const [label, bg, gain] of backdrops) {
      for (const transparency of [0, Number(get("glass.defaultTransparency")), 100]) {
        const single = pane(bg, gain, transparency);
        const description = name + " at " + transparency + "% over " + label;
        checked.push(
          [description, single],
          [description + ", two panes", pane(single, transmission, transparency)],
        );
      }
    }
    return checked;
  }
  return [[name, color(`color.${name}`)]];
}

// ---------- contrast check ----------

interface Spec {
  minimum: number;
  foregrounds: string[];
  surfaces: string[];
}
const failures: string[] = [];
let checked = 0;
for (const [group, spec] of Object.entries(raw.contrast as unknown as Record<string, Spec>)) {
  if (group.startsWith("$")) continue;
  for (const fgName of spec.foregrounds) {
    const fg = color(`color.${fgName}`);
    for (const sName of spec.surfaces) {
      for (const [label, bg] of surfaces(sName)) {
        checked++;
        const ratio = contrast(over(fg, bg), bg);
        if (ratio < spec.minimum) {
          failures.push(
            `  ${group}: ${fgName} on ${label} = ${ratio.toFixed(2)} (needs ${spec.minimum})`,
          );
        }
      }
    }
  }
}

// ---------- outputs ----------

const header =
  "Generated from ui/packages/design/tokens.json by scripts/build-tokens.ts. Do not edit.";

function buildCss(): string {
  const lines = flat.map(([p, v]) => `  ${cssName(p)}: ${v};`);
  const solid = glassLevels.map((l) => `  --ta-glass-solid-${l}: ${toHex(glassSolid[l])};`);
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
    ...solid,
    "  --ta-glass-transparency: var(--ta-preferred-transparency, calc(var(--ta-glass-default-transparency) * 1%));",
    `  --ta-ambient-worst: ${toHex(ambientWorst)};`,
    "  /* Alpha of the white grain specks (grain.png is opaque white on transparent). */",
    `  --ta-glass-grain-alpha: ${grain.a};`,
    "}",
    "",
    "/* Reduced transparency: glass becomes solid smoked surfaces, ambient light is off. */",
    "@media (prefers-reduced-transparency: reduce) {",
    "  :root {",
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
      Object.fromEntries(glassLevels.map((l) => [l, toHex(glassSolid[l])])),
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
    rsColor(`GLASS_SOLID_${l.toUpperCase()}`, glassSolid[l], "composited");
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

const outputs: [string, string][] = [
  [OUT_CSS, buildCss()],
  [OUT_TS, buildTs()],
  [OUT_RS, buildRs()],
];

const checkOnly = process.argv.includes("--check");
const stale: string[] = [];
for (const [file, content] of outputs) {
  let current = "";
  try {
    current = readFileSync(file, "utf8");
  } catch {
    // missing file counts as stale
  }
  if (current === content) continue;
  if (checkOnly) stale.push(file);
  else writeFileSync(file, content);
}

console.log(`contrast: ${checked} pairs checked, ${failures.length} below minimum`);
if (failures.length) console.error(failures.join("\n"));
if (stale.length) {
  console.error(`stale generated files (run \`pnpm tokens\`):\n  ${stale.join("\n  ")}`);
}
if (failures.length || stale.length) process.exit(1);
