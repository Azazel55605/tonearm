/**
 * Covers for ambient sound, drawn from the mix: each sound has its own colour,
 * place and pattern (grain for the noises, swells, streaks, wind lines, specks,
 * rings, bands and stems), and a mix of several sounds blends them by level.
 * A sound's look depends only on its ID, never on its controls or the seed. The cover is
 * a stack of layers that moves in the Listening Room; everywhere else it's drawn still.
 */
import type { AmbientMix } from "./bridge";

type Layer = string;
type Hsl = [number, number, number];
type Grain = [frequency: number, slope: number, offset: number];

/** A sound's pattern. Every kind has a still and a moving form. */
type Pattern =
  | { kind: "grain"; grain: Grain }
  | { kind: "swells"; flat?: boolean }
  | { kind: "streaks"; slant: number; count: number; bolt?: boolean }
  | { kind: "gusts" }
  | { kind: "specks"; move: "up" | "down" | "twinkle"; count: number; size: number }
  | { kind: "rings"; centres: [number, number][]; spin?: boolean }
  | { kind: "bands" }
  | { kind: "stems" };

const grain = (g: Grain): Pattern => ({ kind: "grain", grain: g });
const specks = (move: "up" | "down" | "twinkle", count: number, size: number): Pattern => ({
  kind: "specks",
  move,
  count,
  size,
});

/**
 * Hue, saturation and lightness, and pattern, of every sound the app knows.
 * Lights and TV covers use the same colours and spots from
 * `crates/tonearm-core/src/ambient/look.rs`; keep the two in step.
 */
const LOOKS: Record<Layer, [Hsl, Pattern]> = {
  // The original six.
  white: [[215, 14, 72], grain([0.9, 1.9, -0.78])],
  pink: [[338, 58, 64], grain([0.14, 1.7, -0.62])],
  brown: [[24, 52, 40], grain([0.028, 1.3, -0.38])],
  ocean: [[196, 68, 46], { kind: "swells" }],
  rain: [[226, 42, 52], { kind: "streaks", slant: 0.28, count: 46 }],
  wind: [[158, 32, 58], { kind: "gusts" }],
  // Nature.
  fireplace: [[18, 78, 52], specks("up", 34, 3)],
  forest: [[128, 38, 38], { kind: "stems" }],
  river: [[188, 56, 48], { kind: "swells", flat: true }],
  waterfall: [[198, 44, 62], { kind: "streaks", slant: 0, count: 40 }],
  thunderstorm: [[248, 30, 40], { kind: "streaks", slant: 0.36, count: 56, bolt: true }],
  summerNight: [[64, 62, 56], specks("twinkle", 26, 3.5)],
  snowstorm: [[205, 30, 84], specks("down", 60, 3)],
  mountain: [[172, 22, 56], { kind: "gusts" }],
  underwater: [[184, 72, 34], specks("up", 22, 6)],
  cave: [[36, 18, 38], { kind: "rings", centres: [[200, 120]] }],
  // Everyday.
  coffeeShop: [[28, 46, 42], grain([0.05, 1.4, -0.45])],
  train: [[8, 34, 46], { kind: "bands" }],
  airplane: [[204, 24, 64], { kind: "bands" }],
  car: [[348, 30, 44], { kind: "bands" }],
  city: [[42, 70, 58], specks("twinkle", 40, 2.5)],
  library: [[40, 34, 60], grain([0.6, 1.5, -0.7])],
  fan: [[190, 14, 66], { kind: "rings", centres: [[200, 200]], spin: true }],
  cabin: [[20, 44, 34], grain([0.04, 1.3, -0.4])],
  vinyl: [[355, 22, 34], { kind: "rings", centres: [[200, 200]], spin: true }],
  spaceship: [[262, 40, 52], { kind: "bands" }],
  // Synthetic.
  green: [[100, 44, 52], grain([0.32, 1.8, -0.7])],
  blue: [[210, 62, 58], grain([1.2, 2, -0.82])],
  violet: [[272, 48, 60], grain([1.6, 2, -0.86])],
  binaural: [
    [176, 48, 54],
    {
      kind: "rings",
      centres: [
        [120, 200],
        [280, 200],
      ],
    },
  ],
  drone: [[282, 32, 44], { kind: "swells", flat: true }],
  bowls: [[44, 58, 54], { kind: "rings", centres: [[200, 230]] }],
  chimes: [[58, 46, 70], specks("twinkle", 18, 4)],
  space: [[236, 46, 40], specks("twinkle", 70, 2.4)],
};
/** The original six keep their places; other sounds get one from their ID. */
const SPOTS: Record<Layer, [number, number]> = {
  white: [96, 84],
  pink: [312, 92],
  brown: [104, 316],
  ocean: [304, 300],
  rain: [204, 60],
  wind: [64, 206],
};
const LEGACY = ["white", "pink", "brown", "ocean", "rain", "wind"] as const;

function hash(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
}
/** A sound this version doesn't know still gets a steady look of its own. */
function lookOf(layer: Layer): [Hsl, Pattern] {
  const known = LOOKS[layer];
  if (known) return known;
  const h = hash(layer);
  return [[h % 360, 40, 52], grain([0.2, 1.6, -0.6])];
}
const tint = (layer: Layer) => lookOf(layer)[0];
function spot(layer: Layer): [number, number] {
  const known = SPOTS[layer];
  if (known) return known;
  const angle = ((hash(layer) % 360) * Math.PI) / 180;
  return [Math.round(200 + 128 * Math.cos(angle)), Math.round(200 + 128 * Math.sin(angle))];
}

function rgb([h, s, l]: Hsl): [number, number, number] {
  const a = (s / 100) * Math.min(l / 100, 1 - l / 100);
  const f = (n: number) => {
    const k = (n + h / 30) % 12;
    return l / 100 - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
  };
  return [f(0), f(8), f(4)].map((v) => Math.round(v * 255)) as [number, number, number];
}
const css = (c: [number, number, number], scale = 1) =>
  `rgb(${c.map((v) => Math.min(255, Math.round(v * scale))).join(" ")})`;

const cache = new Map<string, string>();

/** A fixed sequence of numbers in [0, 1), so a pattern looks the same every time. */
function sequence(seed: number) {
  let x = seed;
  return () => {
    x = (Math.imul(x, 1664525) + 1013904223) >>> 0;
    return x / 2 ** 32;
  };
}

/** A part of a moving cover that changes over time, in cover units (the cover is 400 × 400). */
export interface Motion {
  property: "x" | "y" | "rotate" | "scale" | "opacity";
  /** Evenly spaced over the loop, or at `keyTimes`; linear in between. */
  values: number[];
  keyTimes?: number[];
  seconds: number;
  /** The centre of a rotation or scale. */
  origin?: [number, number];
}

/**
 * One drawn part of a cover: SVG markup in cover units inside `box` (x, y, width, height),
 * and how it moves. A moving cover draws each layer once and only moves or fades it,
 * so phones never redraw the cover's pixels. A `mask` (white shows) stays in place
 * while the layer moves beneath it.
 */
export interface CoverLayer {
  svg: string;
  defs: string;
  box: [number, number, number, number];
  motions: Motion[];
  mask?: string;
}

type Bounds = { x0: number; y0: number; x1: number; y1: number };
const bounds = (): Bounds => ({ x0: Infinity, y0: Infinity, x1: -Infinity, y1: -Infinity });
function grow(b: Bounds, x: number, y: number, pad = 0) {
  b.x0 = Math.min(b.x0, x - pad);
  b.y0 = Math.min(b.y0, y - pad);
  b.x1 = Math.max(b.x1, x + pad);
  b.y1 = Math.max(b.y1, y + pad);
}
const boxOf = (b: Bounds, pad = 4): CoverLayer["box"] => [
  Math.floor(b.x0 - pad),
  Math.floor(b.y0 - pad),
  Math.ceil(b.x1 - b.x0 + 2 * pad),
  Math.ceil(b.y1 - b.y0 + 2 * pad),
];
/** Scenes are as tall as a cover, and as wide as their screen needs. */
const SIDE = 400;

/** Each sound's own pattern, in a lighter shade of its colour, stronger when it's louder. */
function motif(layer: Layer, weight: number, i: number, across: number): CoverLayer[] {
  const wide = across / SIDE;
  const stretch = wide === 1 ? "" : ` transform="scale(${wide} 1)"`;
  const full: CoverLayer["box"] = [0, 0, across, SIDE];
  const [[h, sat, l], pattern] = lookOf(layer);
  const ink = css(rgb([h, Math.min(100, sat + 10), Math.min(92, l + 24)]));
  const o = (0.3 + 0.6 * weight).toFixed(2);
  const next = sequence(hash(layer) % 997);
  const out: CoverLayer[] = [];
  /** Shapes drawn at the sound's strength. */
  const add = (svg: string, box: CoverLayer["box"], motions: Motion[] = [], defs = "") =>
    out.push({ svg: `<g opacity="${o}">${svg}</g>`, defs, box, motions });
  /** A copy one cover away follows the shapes, so the loop is seamless. */
  const drift = (shapes: string, b: Bounds, dx: number, dy: number, seconds: number) => {
    const both = { ...b };
    grow(both, b.x0 - dx, b.y0 - dy);
    grow(both, b.x1 - dx, b.y1 - dy);
    add(`${shapes}<g transform="translate(${-dx} ${-dy})">${shapes}</g>`, boxOf(both), [
      { property: "x", values: [0, dx], seconds },
      { property: "y", values: [0, dy], seconds },
    ]);
  };
  switch (pattern.kind) {
    case "grain": {
      const g = pattern.grain;
      const [r, gr, b] = rgb([h, sat, Math.min(92, l + 24)]).map((v) => (v / 255).toFixed(3));
      const id = `m${i}`;
      // Grain fills the whole cover, so it stays softer than the drawn patterns.
      // Moving, it only breathes.
      const strong = 0.2 + 0.4 * weight;
      const soft = 0.1 + 0.2 * weight;
      out.push({
        defs:
          `<filter id="${id}" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="${g[0]}" numOctaves="2" seed="${7 + i}"/>` +
          `<feColorMatrix values="0 0 0 0 ${r} 0 0 0 0 ${gr} 0 0 0 0 ${b} 0 0 0 ${g[1]} ${g[2]}"/></filter>`,
        svg: `<rect width="${across}" height="400" filter="url(#${id})"/>`,
        box: full,
        motions: [{ property: "opacity", values: [strong, soft, strong], seconds: 9 + i }],
      });
      break;
    }
    case "swells": {
      // Swells across the lower half, wider apart towards the front; flatter ones run on.
      // Each starts a wavelength further left and rolls one wavelength per loop.
      const flat = pattern.flat ?? false;
      for (let k = 0; k < 6; k++) {
        const y = flat ? 150 + k * 40 : 214 + k * k * 5 + k * 18;
        const a = flat ? 4 + k : 8 + k * 2.5;
        const w = flat ? 90 + k * 12 : 50 + k * 8;
        const start = -20 - w;
        let d = `M${start} ${y}`;
        let x = start;
        for (; x < across + 20; x += w) d += ` q${w / 4} ${-a} ${w / 2} 0 t${w / 2} 0`;
        const b = bounds();
        grow(b, start, y - a, 4 + k);
        grow(b, x, y + a, 4 + k);
        const seconds = (flat ? 4 : 7) + k * 0.8;
        add(
          `<path d="${d}" fill="none" stroke="${ink}" stroke-width="${2 + k * 0.6}" stroke-opacity="${(0.45 + k * 0.1).toFixed(2)}" stroke-linecap="round"/>`,
          boxOf(b),
          [
            { property: "x", values: [0, w / 2, w], seconds },
            { property: "y", values: [0, flat ? 0 : -3, 0], seconds },
          ],
        );
      }
      break;
    }
    case "streaks": {
      // Slanted streaks falling across the cover; they reach further right so the slant
      // never uncovers a corner while they move.
      const rain = sequence(41);
      const { slant, count } = pattern;
      const b = bounds();
      let drops = "";
      for (let k = 0; k < Math.round(count * 1.5 * wide); k++) {
        const x = rain() * (across + 40 + 420 * slant) - 20;
        const y = rain() * 420 - 20;
        const len = (slant === 0 ? 30 : 14) + rain() * 22;
        const width = 1.5 + rain() * 1.5;
        grow(b, x, y, width);
        grow(b, x - len * slant, y + len, width);
        drops += `<line x1="${x.toFixed(1)}" y1="${y.toFixed(1)}" x2="${(x - len * slant).toFixed(1)}" y2="${(y + len).toFixed(1)}" stroke="${ink}" stroke-width="${width.toFixed(1)}" stroke-opacity="${(0.35 + rain() * 0.5).toFixed(2)}" stroke-linecap="round"/>`;
      }
      drift(drops, b, -420 * slant, 420, slant === 0 ? 3 : 5);
      if (pattern.bolt)
        add(
          `<path d="M${236 + (across - SIDE) / 2} 30 l-40 120 l32 0 l-46 130" fill="none" stroke="${ink}" stroke-width="5" stroke-linejoin="round"/>`,
          [172 + (across - SIDE) / 2, 20, 74, 270],
          [
            {
              property: "opacity",
              values: [0, 0, 0.95, 0.2, 0.9, 0],
              keyTimes: [0, 0.78, 0.8, 0.83, 0.86, 1],
              seconds: 7,
            },
          ],
        );
      break;
    }
    case "gusts": {
      // Long sweeping lines, some ending in a curl; their gusts flow along them.
      const lines = [
        "M-10 92 C 90 60, 170 128, 262 92 S 372 70, 410 104",
        "M-10 150 C 70 132, 150 178, 236 150 c 30 -10, 40 -40, 14 -46 c -18 -4, -26 14, -12 22",
        "M30 262 C 120 236, 210 286, 300 252 S 390 232, 420 248",
        "M-10 318 C 80 300, 150 340, 220 318 c 28 -9, 34 -36, 10 -40 c -16 -2, -22 12, -10 18",
        "M120 206 C 190 192, 260 222, 330 200 S 400 190, 420 196",
      ];
      // A mountain's wind sits over a ridge.
      if (layer === "mountain")
        add(
          `<path${stretch} d="M-10 360 L90 250 L150 300 L240 190 L330 290 L410 240" fill="none" stroke="${ink}" stroke-width="3" stroke-opacity="0.6" stroke-linejoin="round"/>`,
          full,
        );
      // Each line stays in place as a mask while a strip of dashes slides along beneath it.
      const period = 270;
      lines.forEach((d, k) => {
        let stripes = "";
        // Each line's gusts start at a different place, so the gaps don't line up.
        for (let x = -14 - period - ((k * 97) % period); x < across + 24; x += period)
          stripes += `<rect x="${x}" y="0" width="140" height="400"/><rect x="${x + 180}" y="0" width="60" height="400"/>`;
        out.push({
          svg: `<g opacity="${o}" fill="${ink}" fill-opacity="${(0.5 + (k % 3) * 0.15).toFixed(2)}">${stripes}</g>`,
          defs: "",
          box: [-14 - 2 * period, 0, across + 38 + 2 * period, 400],
          mask: `<path${stretch} d="${d}" fill="none" stroke="#fff" stroke-width="${3 - (k % 2)}" stroke-linecap="round"/>`,
          motions: [{ property: "x", values: [0, period], seconds: 6 + k * 1.3 }],
        });
      });
      break;
    }
    case "specks": {
      // Embers and bubbles rise, snow falls, lights and stars twinkle.
      const { move, size } = pattern;
      const count = Math.round(pattern.count * wide);
      const b = bounds();
      let dots = "";
      for (let k = 0; k < count; k++) {
        const x = next() * across;
        const y = next() * 400;
        const r = size * (0.5 + next());
        const op = 0.4 + next() * 0.55;
        const fill =
          move === "up" && underwaterLike(layer)
            ? `fill="none" stroke="${ink}" stroke-width="1.5"`
            : `fill="${ink}"`;
        // Only a few twinkle, each on its own.
        if (move === "twinkle" && k % 3 === 0) {
          const seconds = Number((2.5 + next() * 3).toFixed(1));
          add(
            `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r.toFixed(1)}" ${fill}/>`,
            [
              Math.floor(x - r - 2),
              Math.floor(y - r - 2),
              Math.ceil(2 * r + 4),
              Math.ceil(2 * r + 4),
            ],
            [{ property: "opacity", values: [op, 0.1, op], seconds }],
          );
          continue;
        }
        grow(b, x, y, r + 2);
        dots += `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r.toFixed(1)}" ${fill} opacity="${op.toFixed(2)}"/>`;
      }
      if (move === "up") drift(dots, b, 0, -400, 9);
      else if (move === "down") drift(dots, b, -80, 400, 7);
      else if (dots) add(dots, full);
      break;
    }
    case "rings": {
      // Ripples spread from each centre; a turning record or fan spins its broken grooves.
      const spin = pattern.spin ?? false;
      const gap = spin ? 16 : 26;
      // Across a whole screen, ripples go on to its edges.
      const ripples = wide > 1 ? Math.ceil((across / 2 + 60) / gap) : 7;
      for (const [x, cy] of pattern.centres) {
        const cx = x + (across - SIDE) / 2;
        let rings = "";
        for (let k = 1; k <= (spin ? 10 : ripples); k++) {
          const r = 24 + k * gap;
          const ring = `<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="${ink}" stroke-width="${spin ? 1.5 : 2.5}" stroke-opacity="${(0.75 - k * (spin ? 0.07 : 0.49 / ripples)).toFixed(2)}"${spin ? ` stroke-dasharray="${40 + k * 9} ${12 + k * 3}"` : ""}/>`;
          if (spin) rings += ring;
          // Each ripple grows to the next one's place.
          else
            add(
              ring,
              [cx - r - 3, cy - r - 3, 2 * r + 6, 2 * r + 6],
              [{ property: "scale", values: [1, (r + gap) / r], seconds: 4, origin: [cx, cy] }],
            );
        }
        if (spin) {
          const r = 24 + 10 * gap + 2;
          add(
            rings,
            [cx - r, cy - r, 2 * r, 2 * r],
            [
              {
                property: "rotate",
                values: [0, 360],
                seconds: layer === "fan" ? 6 : 12,
                origin: [cx, cy],
              },
            ],
          );
        }
      }
      break;
    }
    case "bands": {
      // Speed lines passing a window; each runs on to the left so its dashes can slide in.
      for (let k = 0; k < 9; k++) {
        const y = 70 + k * 32 + next() * 10;
        const width = 1.5 + next() * 2;
        const opacity = 0.4 + next() * 0.45;
        const dash = `${Math.round(60 + next() * 120)} ${Math.round(30 + next() * 60)}`;
        const seconds = Number((2 + next() * 2).toFixed(1));
        const run = 300 + k * 20;
        add(
          `<line x1="${-20 - run}" y1="${y.toFixed(1)}" x2="${across + 20}" y2="${y.toFixed(1)}" stroke="${ink}" stroke-width="${width.toFixed(1)}" stroke-opacity="${opacity.toFixed(2)}" stroke-linecap="round" stroke-dasharray="${dash}" stroke-dashoffset="${-run}"/>`,
          [-24 - run, Math.floor(y - 4), across + 48 + run, 8],
          [{ property: "x", values: [0, run], seconds }],
        );
      }
      break;
    }
    case "stems": {
      // Tree trunks with a few leaves; the trunks sway from their base.
      let leaves = "";
      for (let k = 0; k < Math.round(9 * wide); k++) {
        const x = 24 + k * 44 + next() * 16;
        const top = 60 + next() * 140;
        const bend = (next() - 0.5) * 30;
        const seconds = Number((6 + next() * 4).toFixed(1));
        const width = 3 + next() * 4;
        add(
          `<path d="M${x.toFixed(1)} 420 Q ${(x + bend).toFixed(1)} ${(top + 200) / 2} ${(x + bend / 2).toFixed(1)} ${top.toFixed(1)}" fill="none" stroke="${ink}" stroke-width="${width.toFixed(1)}" stroke-opacity="0.6" stroke-linecap="round"/>`,
          [
            Math.floor(x - Math.abs(bend) - 8),
            Math.floor(top - 8),
            Math.ceil(2 * Math.abs(bend) + 16),
            Math.ceil(436 - top),
          ],
          [
            {
              property: "rotate",
              values: [0, k % 2 ? 1.5 : -1.5, 0],
              seconds,
              origin: [Math.round(x), 400],
            },
          ],
        );
        leaves += `<circle cx="${(x + bend / 2).toFixed(1)}" cy="${top.toFixed(1)}" r="${(10 + next() * 14).toFixed(1)}" fill="${ink}" opacity="0.35"/>`;
      }
      add(leaves, full);
      break;
    }
  }
  return out;
}

/** Bubbles are drawn as rings rather than sparks. */
const underwaterLike = (layer: Layer) => layer === "underwater";

/** An added sound with no level of its own plays at about this level. */
const UNSET_LEVEL = 60;

/** The sounds in use with their share of the mix, loudest first. Muted sounds are left out. */
export function ambientWeights(mix: AmbientMix): { layer: Layer; weight: number }[] {
  const used = [
    ...LEGACY.map((layer) => ({ layer: layer as Layer, level: Math.max(0, mix[layer] ?? 0) })),
    ...Object.entries(mix.settings?.layers ?? {}).map(([layer, v]) => ({
      layer,
      level: Math.max(0, Number(v.level ?? UNSET_LEVEL)),
    })),
  ].filter((l) => l.level > 0);
  const total = used.reduce((sum, l) => sum + l.level, 0);
  return used
    .map(({ layer, level }) => ({ layer, weight: level / total }))
    .sort((a, b) => b.weight - a.weight || a.layer.localeCompare(b.layer));
}

/** The cover's layers, bottom first: the mix's colours, each sound's pattern and the label. */
export function ambientLayers(mix: AmbientMix): CoverLayer[] {
  return layersFor(mix, SIDE, false);
}

/** The same picture drawn to fill a screen `aspect` times as wide as it is tall, without the
 * record's label. Upright screens show the middle of a square one. */
export function ambientScene(mix: AmbientMix, aspect: number): AmbientPicture {
  // In steps, so resizing a window doesn't redraw it for every pixel.
  const width = Math.max(SIDE, Math.ceil((aspect * SIDE) / 40) * 40);
  return { layers: layersFor(mix, width, true), width };
}

export interface AmbientPicture {
  layers: CoverLayer[];
  /** In cover units; it is 400 tall. */
  width: number;
}

function layersFor(mix: AmbientMix, width: number, scene: boolean): CoverLayer[] {
  const weights = ambientWeights(mix);
  // The same look gives the same array, so a moving cover isn't rebuilt on each render.
  const look = weights.map((w) => `${w.layer}${w.weight.toFixed(3)}`).join();
  const key = `${scene ? width : "cover"} ${look}`;
  const known = layerCache.get(key);
  if (known) return known;
  const layers = drawLayers(weights, width, scene);
  if (layerCache.size > 20) layerCache.clear();
  layerCache.set(key, layers);
  return layers;
}

const layerCache = new Map<string, CoverLayer[]>();

function drawLayers(
  weights: { layer: Layer; weight: number }[],
  width: number,
  scene: boolean,
): CoverLayer[] {
  const wide = width / SIDE;
  // The base is the mix's average colour, so the whole cover shifts with it.
  const mean: [number, number, number] = [0, 0, 0];
  for (const { layer, weight } of weights)
    rgb(tint(layer)).forEach((v, i) => (mean[i] = (mean[i] ?? 0) + v * weight));
  if (!weights.length) mean.splice(0, 3, 60, 58, 56);
  const single = weights.length === 1;
  const layers: CoverLayer[] = [
    {
      defs: `<linearGradient id="g" x1="0" y1="0" x2="${width}" y2="400" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="${css(mean, 0.62)}"/><stop offset="1" stop-color="${css(mean, 0.2)}"/></linearGradient>`,
      svg: `<rect width="${width}" height="400" fill="url(#g)"/>`,
      box: [0, 0, width, SIDE],
      motions: [],
    },
  ];
  // The loudest sound is drawn last, on top. Each colour's light drifts around its place.
  [...weights].reverse().forEach(({ layer, weight }) => {
    const i = weights.findIndex((w) => w.layer === layer);
    const [sx, y] = single ? [200, 200] : spot(layer);
    const x = Math.round(sx * wide);
    const r = Math.round((single ? 300 : 150 + 230 * weight) * Math.sqrt(wide));
    const o = (0.45 + 0.5 * weight).toFixed(2);
    const colour = css(rgb(tint(layer)));
    layers.push({
      defs: `<radialGradient id="l${i}" cx="${x}" cy="${y}" r="${r}" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="${colour}" stop-opacity="${o}"/><stop offset="1" stop-color="${colour}" stop-opacity="0"/></radialGradient>`,
      svg: `<rect x="${x - r}" y="${y - r}" width="${2 * r}" height="${2 * r}" fill="url(#l${i})"/>`,
      box: [x - r, y - r, 2 * r, 2 * r],
      motions: [
        { property: "x", values: [0, 22, -14, 0], seconds: 13 + i * 3 },
        { property: "y", values: [0, -16, 20, 0], seconds: 17 + i * 2 },
      ],
    });
  });
  weights
    .map(({ layer, weight }, i) => motif(layer, weight, i, width))
    .reverse()
    .forEach((m) => layers.push(...m));
  if (scene) return layers;
  const top = weights[0] ? rgb(tint(weights[0].layer)) : mean;
  layers.push({
    defs: "",
    svg: `<circle cx="200" cy="200" r="22" fill="${css(top, 1.15)}" fill-opacity="0.9"/><circle cx="200" cy="200" r="3" fill="#141312"/>`,
    box: [176, 176, 48, 48],
    motions: [],
  });
  return layers;
}

/** The value a motion starts from, which a still cover keeps. */
const first = (layer: CoverLayer, property: Motion["property"]) =>
  layer.motions.find((m) => m.property === property)?.values[0];

/** SVG markup as its own document framed to `box`, for a moving cover. */
export function layerUrl(box: CoverLayer["box"], svg: string, defs = ""): string {
  const [x, y, w, h] = box;
  return `data:image/svg+xml;utf8,${encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${x} ${y} ${w} ${h}" width="${w}" height="${h}" preserveAspectRatio="none"><defs>${defs}</defs>${svg}</svg>`,
  )}`;
}

/**
 * A still cover: every layer as it starts. Like the generated album covers, it's an SVG
 * data URL so it also feeds the cover glow, backdrop and palette.
 */
export function ambientCover(mix: AmbientMix): string {
  const weights = ambientWeights(mix);
  const key = weights.map((w) => `${w.layer}${w.weight.toFixed(3)}`).join();
  const known = cache.get(key);
  if (known) return known;
  const layers = ambientLayers(mix);
  // Each layer's own IDs stay apart from the others'.
  const body = layers.map((layer, n) => {
    const ids = (text: string) =>
      text.replace(/id="([^"]+)"|url\(#([^)]+)\)/g, (m, a?: string, b?: string) =>
        a ? `id="${a}-${n}"` : `url(#${b}-${n})`,
      );
    const opacity = first(layer, "opacity");
    const [x, y, w, h] = layer.box;
    let svg = ids(layer.svg);
    if (layer.mask) svg = `<g mask="url(#k-${n})">${svg}</g>`;
    if (opacity !== undefined) svg = `<g opacity="${opacity.toFixed(2)}">${svg}</g>`;
    const mask = layer.mask
      ? `<mask id="k-${n}" maskUnits="userSpaceOnUse" x="${x}" y="${y}" width="${w}" height="${h}">${layer.mask}</mask>`
      : "";
    return { defs: ids(layer.defs) + mask, draw: svg };
  });
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="400" viewBox="0 0 400 400"><defs>${body.map((b) => b.defs).join("")}</defs>` +
    `${body.map((b) => b.draw).join("")}</svg>`;
  const url = `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
  if (cache.size > 200) cache.clear();
  cache.set(key, url);
  return url;
}
