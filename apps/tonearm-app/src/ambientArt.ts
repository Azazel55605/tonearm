/**
 * Covers for ambient sound, drawn from the mix: each sound has its own colour,
 * place and pattern (grain for the noises, swells, streaks, wind lines, specks,
 * rings, bands and stems), and a mix of several sounds blends them by level.
 * A sound's look depends only on its ID, never on its controls or the seed. Like the
 * generated album covers, it's an SVG data URL so it also feeds the cover
 * glow, backdrop and palette.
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

/** Each sound's own pattern, in a lighter shade of its colour, stronger when it's louder. */
function motif(
  layer: Layer,
  weight: number,
  i: number,
  animated: boolean,
): { def: string; draw: string } {
  /** A looping SMIL animation; nothing when the cover is still. */
  const loop = (attrs: string) => (animated ? `<animate ${attrs} repeatCount="indefinite"/>` : "");
  const [[h, sat, l], pattern] = lookOf(layer);
  const ink = css(rgb([h, Math.min(100, sat + 10), Math.min(92, l + 24)]));
  const o = (0.3 + 0.6 * weight).toFixed(2);
  const next = sequence(hash(layer) % 997);
  /** Moving, a copy one cover away follows the first, so the loop is seamless. */
  const drift = (shapes: string, dx: number, dy: number, seconds: number) =>
    animated
      ? `<g>${shapes}<g transform="translate(${-dx} ${-dy})">${shapes}</g><animateTransform attributeName="transform" type="translate" values="0 0;${dx} ${dy}" dur="${seconds}s" repeatCount="indefinite"/></g>`
      : shapes;
  let paths = "";
  switch (pattern.kind) {
    case "grain": {
      const g = pattern.grain;
      const [r, gr, b] = rgb([h, sat, Math.min(92, l + 24)]).map((v) => (v / 255).toFixed(3));
      return {
        def:
          `<filter id="m${i}" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="${g[0]}" numOctaves="2" seed="${7 + i}"/>` +
          `<feColorMatrix values="0 0 0 0 ${r} 0 0 0 0 ${gr} 0 0 0 0 ${b} 0 0 0 ${g[1]} ${g[2]}"/></filter>`,
        // Grain fills the whole cover, so it stays softer than the drawn patterns.
        // Moving, it only breathes: refiltering the grain every frame costs too much.
        draw: `<rect width="400" height="400" filter="url(#m${i})" opacity="${(0.2 + 0.4 * weight).toFixed(2)}">${loop(`attributeName="opacity" values="${(0.2 + 0.4 * weight).toFixed(2)};${(0.1 + 0.2 * weight).toFixed(2)};${(0.2 + 0.4 * weight).toFixed(2)}" dur="${9 + i}s"`)}</rect>`,
      };
    }
    case "swells": {
      // Swells across the lower half, wider apart towards the front; flatter ones run on.
      const flat = pattern.flat ?? false;
      for (let k = 0; k < 6; k++) {
        const y = flat ? 150 + k * 40 : 214 + k * k * 5 + k * 18;
        const a = flat ? 4 + k : 8 + k * 2.5;
        const w = flat ? 90 + k * 12 : 50 + k * 8;
        // Moving swells start a wavelength further left and roll one wavelength per loop.
        const start = animated ? -20 - w : -20;
        let d = `M${start} ${y}`;
        for (let x = start; x < 420; x += w) d += ` q${w / 4} ${-a} ${w / 2} 0 t${w / 2} 0`;
        const roll = animated
          ? `<animateTransform attributeName="transform" type="translate" values="0 0;${w / 2} ${flat ? 0 : -3};${w} 0" dur="${(flat ? 4 : 7) + k * 0.8}s" repeatCount="indefinite"/>`
          : "";
        paths += `<path d="${d}" fill="none" stroke="${ink}" stroke-width="${2 + k * 0.6}" stroke-opacity="${(0.45 + k * 0.1).toFixed(2)}" stroke-linecap="round">${roll}</path>`;
      }
      break;
    }
    case "streaks": {
      // Slanted streaks falling across the cover; streaks reach further right so the slant
      // never uncovers a corner while they move.
      const rain = sequence(41);
      const { slant, count } = pattern;
      const total = animated ? Math.round(count * 1.5) : count;
      let drops = "";
      for (let k = 0; k < total; k++) {
        const x = rain() * (animated ? 440 + 420 * slant : 440) - 20;
        const y = rain() * 420 - 20;
        const len = (slant === 0 ? 30 : 14) + rain() * 22;
        drops += `<line x1="${x.toFixed(1)}" y1="${y.toFixed(1)}" x2="${(x - len * slant).toFixed(1)}" y2="${(y + len).toFixed(1)}" stroke="${ink}" stroke-width="${(1.5 + rain() * 1.5).toFixed(1)}" stroke-opacity="${(0.35 + rain() * 0.5).toFixed(2)}" stroke-linecap="round"/>`;
      }
      paths = drift(drops, -420 * slant, 420, slant === 0 ? 3 : 5);
      if (pattern.bolt)
        paths += `<path d="M236 30 L196 150 L228 150 L182 280" fill="none" stroke="${ink}" stroke-width="5" stroke-linejoin="round" stroke-opacity="0.8">${loop(`attributeName="stroke-opacity" values="0;0;0.95;0.2;0.9;0" keyTimes="0;0.78;0.8;0.83;0.86;1" dur="7s"`)}</path>`;
      break;
    }
    case "gusts": {
      // Long sweeping lines, some ending in a curl.
      const lines = [
        "M-10 92 C 90 60, 170 128, 262 92 S 372 70, 410 104",
        "M-10 150 C 70 132, 150 178, 236 150 c 30 -10, 40 -40, 14 -46 c -18 -4, -26 14, -12 22",
        "M30 262 C 120 236, 210 286, 300 252 S 390 232, 420 248",
        "M-10 318 C 80 300, 150 340, 220 318 c 28 -9, 34 -36, 10 -40 c -16 -2, -22 12, -10 18",
        "M120 206 C 190 192, 260 222, 330 200 S 400 190, 420 196",
      ];
      // A mountain's wind sits over a ridge.
      if (layer === "mountain")
        paths += `<path d="M-10 360 L90 250 L150 300 L240 190 L330 290 L410 240" fill="none" stroke="${ink}" stroke-width="3" stroke-opacity="0.6" stroke-linejoin="round"/>`;
      paths += lines
        .map(
          (d, k) =>
            `<path d="${d}" fill="none" stroke="${ink}" stroke-width="${3 - (k % 2)}" stroke-opacity="${(0.5 + (k % 3) * 0.15).toFixed(2)}" stroke-linecap="round"${
              // Moving, the lines break into gusts that flow along their path.
              animated ? ` stroke-dasharray="140 40 60 30"` : ""
            }>${loop(`attributeName="stroke-dashoffset" values="0;-270" dur="${6 + k * 1.3}s"`)}</path>`,
        )
        .join("");
      break;
    }
    case "specks": {
      // Embers and bubbles rise, snow falls, lights and stars twinkle.
      const { move, count, size } = pattern;
      let dots = "";
      for (let k = 0; k < count; k++) {
        const x = next() * 400;
        const y = next() * 400;
        const r = size * (0.5 + next());
        const op = (0.4 + next() * 0.55).toFixed(2);
        // Only a few twinkle, so a moving cover stays light to draw.
        const blink =
          move === "twinkle" && k % 3 === 0
            ? loop(
                `attributeName="opacity" values="${op};0.1;${op}" dur="${(2.5 + next() * 3).toFixed(1)}s"`,
              )
            : "";
        const fill =
          move === "up" && underwaterLike(layer)
            ? `fill="none" stroke="${ink}" stroke-width="1.5"`
            : `fill="${ink}"`;
        dots += `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r.toFixed(1)}" ${fill} opacity="${op}">${blink}</circle>`;
      }
      paths =
        move === "up" ? drift(dots, 0, -400, 9) : move === "down" ? drift(dots, -80, 400, 7) : dots;
      break;
    }
    case "rings": {
      // Ripples spread from each centre; a turning record or fan spins its broken grooves.
      const spin = pattern.spin ?? false;
      for (const [cx, cy] of pattern.centres) {
        let rings = "";
        const gap = spin ? 16 : 26;
        for (let k = 1; k <= (spin ? 10 : 7); k++) {
          const r = 24 + k * gap;
          const grow =
            !spin && animated
              ? `<animate attributeName="r" values="${r};${r + gap}" dur="4s" repeatCount="indefinite"/>`
              : "";
          rings += `<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="${ink}" stroke-width="${spin ? 1.5 : 2.5}" stroke-opacity="${(0.75 - k * 0.07).toFixed(2)}"${spin ? ` stroke-dasharray="${40 + k * 9} ${12 + k * 3}"` : ""}>${grow}</circle>`;
        }
        paths +=
          spin && animated
            ? `<g>${rings}<animateTransform attributeName="transform" type="rotate" values="0 ${cx} ${cy};360 ${cx} ${cy}" dur="${layer === "fan" ? 6 : 12}s" repeatCount="indefinite"/></g>`
            : rings;
      }
      break;
    }
    case "bands": {
      // Speed lines passing a window.
      for (let k = 0; k < 9; k++) {
        const y = 70 + k * 32 + next() * 10;
        paths += `<line x1="-20" y1="${y.toFixed(1)}" x2="420" y2="${y.toFixed(1)}" stroke="${ink}" stroke-width="${(1.5 + next() * 2).toFixed(1)}" stroke-opacity="${(0.4 + next() * 0.45).toFixed(2)}" stroke-linecap="round" stroke-dasharray="${Math.round(60 + next() * 120)} ${Math.round(30 + next() * 60)}">${loop(`attributeName="stroke-dashoffset" values="0;${-300 - k * 20}" dur="${(2 + next() * 2).toFixed(1)}s"`)}</line>`;
      }
      break;
    }
    case "stems": {
      // Tree trunks with a few leaves; moving, they sway from their base.
      for (let k = 0; k < 9; k++) {
        const x = 24 + k * 44 + next() * 16;
        const top = 60 + next() * 140;
        const bend = (next() - 0.5) * 30;
        const sway = loop(
          `attributeName="transform" attributeType="XML" type="rotate" values="0 ${x.toFixed(0)} 400;${(k % 2 ? 1.5 : -1.5).toFixed(1)} ${x.toFixed(0)} 400;0 ${x.toFixed(0)} 400" dur="${(6 + next() * 4).toFixed(1)}s"`,
        ).replace("<animate ", "<animateTransform ");
        paths += `<path d="M${x.toFixed(1)} 420 Q ${(x + bend).toFixed(1)} ${(top + 200) / 2} ${(x + bend / 2).toFixed(1)} ${top.toFixed(1)}" fill="none" stroke="${ink}" stroke-width="${(3 + next() * 4).toFixed(1)}" stroke-opacity="0.6" stroke-linecap="round">${sway}</path>`;
        paths += `<circle cx="${(x + bend / 2).toFixed(1)}" cy="${top.toFixed(1)}" r="${(10 + next() * 14).toFixed(1)}" fill="${ink}" opacity="0.35"/>`;
      }
      break;
    }
  }
  return { def: "", draw: `<g opacity="${o}">${paths}</g>` };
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

/**
 * `animated`: the patterns move in slow loops, for the Listening Room only.
 * Everywhere else the cover is drawn many times at once and stays still.
 */
export function ambientCover(mix: AmbientMix, animated = false): string {
  const weights = ambientWeights(mix);
  const key = (animated ? "~" : "") + weights.map((w) => `${w.layer}${w.weight.toFixed(3)}`).join();
  const known = cache.get(key);
  if (known) return known;
  // The base is the mix's average colour, so the whole cover shifts with it.
  const mean: [number, number, number] = [0, 0, 0];
  for (const { layer, weight } of weights)
    rgb(tint(layer)).forEach((v, i) => (mean[i] = (mean[i] ?? 0) + v * weight));
  if (!weights.length) mean.splice(0, 3, 60, 58, 56);
  const single = weights.length === 1;
  const blobs = weights
    .map(({ layer, weight }, i) => {
      const [x, y] = single ? [200, 200] : spot(layer);
      const r = Math.round(single ? 300 : 150 + 230 * weight);
      const o = (0.45 + 0.5 * weight).toFixed(2);
      // Moving, each colour's light drifts slowly around its place.
      const drift = animated
        ? `<animate attributeName="cx" values="${x};${x + 22};${x - 14};${x}" dur="${13 + i * 3}s" repeatCount="indefinite"/><animate attributeName="cy" values="${y};${y - 16};${y + 20};${y}" dur="${17 + i * 2}s" repeatCount="indefinite"/>`
        : "";
      return {
        def: `<radialGradient id="l${i}" cx="${x}" cy="${y}" r="${r}" gradientUnits="userSpaceOnUse">${drift}<stop offset="0" stop-color="${css(rgb(tint(layer)))}" stop-opacity="${o}"/><stop offset="1" stop-color="${css(rgb(tint(layer)))}" stop-opacity="0"/></radialGradient>`,
        rect: `<rect width="400" height="400" fill="url(#l${i})"/>`,
      };
    })
    .reverse(); // The loudest layer is drawn last, on top.
  const motifs = weights.map(({ layer, weight }, i) => motif(layer, weight, i, animated)).reverse();
  const top = weights[0] ? rgb(tint(weights[0].layer)) : mean;
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 400"><defs>` +
    `<linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${css(mean, 0.62)}"/><stop offset="1" stop-color="${css(mean, 0.2)}"/></linearGradient>` +
    blobs.map((b) => b.def).join("") +
    motifs.map((m) => m.def).join("") +
    `</defs><rect width="400" height="400" fill="url(#g)"/>${blobs.map((b) => b.rect).join("")}` +
    motifs.map((m) => m.draw).join("") +
    `<circle cx="200" cy="200" r="22" fill="${css(top, 1.15)}" fill-opacity="0.9"/><circle cx="200" cy="200" r="3" fill="#141312"/></svg>`;
  const url = `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
  if (cache.size > 200) cache.clear();
  cache.set(key, url);
  return url;
}
