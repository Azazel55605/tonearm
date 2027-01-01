/**
 * The ambient mixer's recipe without the UI: sounds, settings, comparisons,
 * checks and the controls each sound offers. See docs/ambient-v2.md and
 * docs/ambient-mixer-ui-plan.md.
 *
 * The original six sounds keep their wire format: levels at the root of the
 * mix, settings at `settings.ocean` and so on. Every other sound lives
 * entirely at `settings.layers[id]`, level included.
 */
import type {
  AmbientCatalogue,
  AmbientCategory,
  AmbientLayer,
  AmbientMix,
  AmbientPosition,
  AmbientQuality,
  AmbientScene,
  AmbientSceneDraft,
  AmbientSettings,
  AmbientSettingsDraft,
  ExtraLayers,
  Pcm,
  SoundDefinition,
  SoundValues,
  Track,
} from "./bridge";

export const LAYERS = [
  ["white", "White noise"],
  ["pink", "Pink noise"],
  ["brown", "Brown noise"],
  ["ocean", "Ocean waves"],
  ["rain", "Rain"],
  ["wind", "Wind"],
] as const satisfies readonly (readonly [AmbientLayer, string])[];
export type Layer = AmbientLayer;
export const layerName = Object.fromEntries(LAYERS) as Record<Layer, string>;

export const NAME_LIMIT = 64;
export const MINUTES_MAX = 360;
export const DEFAULT_MINUTES = 60;
export const SEED_MAX = 4_294_967_295;

export function starterNamed(catalogue: AmbientCatalogue | null, name: string) {
  return (
    catalogue?.builtins.find((p) => p.name === name) ??
    catalogue?.soundscapes?.find((p) => p.name === name) ??
    catalogue?.timelines?.find((p) => p.name === name)
  );
}

const defaultScene: AmbientScene = {
  layout: "stereo",
  room: "dry",
  reverb: 30,
  evolution: 0,
  period: 120,
  positions: {},
};
export const defaultPosition: AmbientPosition = { azimuth: 0, distance: 0, motion: 0 };

/** Fill omitted scene defaults for the controls and for saved-mix comparisons. */
export function sceneOf(draft?: AmbientSceneDraft): AmbientScene {
  const positions: AmbientScene["positions"] = {};
  for (const [id, values] of Object.entries(draft?.positions ?? {})) {
    const position = { ...defaultPosition, ...values };
    if (position.azimuth || position.distance || position.motion) positions[id] = position;
  }
  return { ...defaultScene, ...draft, positions };
}

/** Keep earlier recipes unchanged until a scene setting actually changes. */
export function withScene(settings: AmbientSettings, scene: AmbientSceneDraft) {
  const next = { ...settings };
  const full = sceneOf(scene);
  if (canonical(full) === canonical(defaultScene)) delete next.scene;
  else next.scene = full;
  return next;
}

export function withPosition(
  settings: AmbientSettings,
  id: string,
  position: AmbientPosition = defaultPosition,
) {
  return withScene(settings, {
    ...settings.scene,
    positions: { ...settings.scene?.positions, [id]: position },
  });
}

export type Levels = Record<Layer, number>;
const isLegacy = (id: string): id is Layer => id in layerName;

/** Where the original six appear in the sound picker. */
const LEGACY_CATEGORY: Record<Layer, AmbientCategory> = {
  ocean: "nature",
  rain: "nature",
  wind: "nature",
  white: "synthetic",
  pink: "synthetic",
  brown: "synthetic",
};
/** A muted original sound comes back at this level when nothing better is known. */
const LEGACY_LEVEL = 50;

/** Any sound the picker offers, original or added. */
export interface SoundEntry {
  id: string;
  name: string;
  category: AmbientCategory;
  headphones: boolean;
  /** One of the original six, with its own settings and controls. */
  legacy: boolean;
  /** The level it starts at when added or unmuted. */
  level: number;
  presets: string[];
  definition?: SoundDefinition;
}

export const CATEGORIES: [AmbientCategory, string][] = [
  ["nature", "Nature"],
  ["everyday", "Everyday"],
  ["synthetic", "Synthetic"],
];

/** Every sound the app can make: the original six first in each category, then the others. */
export function soundsOf(catalogue: AmbientCatalogue | null): SoundEntry[] {
  const legacy = LAYERS.map(([id, name]): SoundEntry => ({
    id,
    name,
    category: LEGACY_CATEGORY[id],
    headphones: false,
    legacy: true,
    level: LEGACY_LEVEL,
    presets: (catalogue?.layerPresets?.[id] ?? []).map((p) => p.name),
  }));
  const extra = (catalogue?.sounds ?? []).map((d): SoundEntry => ({
    id: d.id,
    name: d.name,
    category: d.category,
    headphones: d.headphones,
    legacy: false,
    level: d.defaults.level,
    presets: d.presets.map((p) => p.name),
    definition: d,
  }));
  return CATEGORIES.flatMap(([c]) => [...legacy, ...extra].filter((s) => s.category === c));
}

/** Lower case without accents, so "cafe" finds "Café". */
const folded = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().trim();

/** Sounds in a category (or all) whose name or preset names contain the query. */
export function findSounds(
  sounds: SoundEntry[],
  query: string,
  category: AmbientCategory | "all",
): SoundEntry[] {
  const q = folded(query);
  return sounds.filter(
    (s) =>
      (category === "all" || s.category === category) &&
      (!q || [s.name, ...s.presets].some((t) => folded(t).includes(q))),
  );
}

const definitionOf = (sounds: SoundDefinition[] | undefined, id: string) =>
  sounds?.find((d) => d.id === id);

/**
 * The sounds in a mix and their levels, in order: the original six first, then
 * the others as stored. A muted original sound counts when its settings were
 * changed; a muted added sound always does. Sounds this version doesn't know
 * aren't included: they stay in `settings.layers` untouched.
 */
export function levelsOf(
  mix: AmbientMix,
  defaults?: AmbientSettings | null,
  sounds?: SoundDefinition[],
): Record<string, number> {
  const out: Record<string, number> = {};
  const { positions } = sceneOf(mix.settings?.scene);
  for (const [k] of LAYERS) {
    const level = mix[k] ?? 0;
    const own = mix.settings?.[k];
    const changed =
      !!own && !!defaults && canonical({ ...defaults[k], ...own }) !== canonical(defaults[k]);
    if (level > 0 || changed || positions[k]) out[k] = level;
  }
  for (const [id, v] of Object.entries(mix.settings?.layers ?? {})) {
    const d = definitionOf(sounds, id);
    if (d) out[id] = Number(v.level ?? d.defaults.level);
  }
  return out;
}

/** The one sound a mix plays, or null when it has several, none, changes or unknown ones. */
export function soloSound(
  mix: AmbientMix,
  defaults?: AmbientSettings | null,
  sounds?: SoundDefinition[],
): string | null {
  if (mix.timeline?.length || unknownLayers(mix, sounds).length) return null;
  const ids = Object.entries(levelsOf(mix, defaults, sounds))
    .filter(([, level]) => level > 0)
    .map(([id]) => id);
  return ids.length === 1 ? (ids[0] ?? null) : null;
}

/** Added sounds in the mix that this version of the app can't edit. */
export function unknownLayers(mix: AmbientMix, sounds?: SoundDefinition[]): string[] {
  return Object.keys(mix.settings?.layers ?? {}).filter((id) => !definitionOf(sounds, id));
}

/** The level a sound starts at, or comes back at after a restart. */
export function startLevel(id: string, sounds?: SoundDefinition[]) {
  return isLegacy(id) ? LEGACY_LEVEL : (definitionOf(sounds, id)?.defaults.level ?? LEGACY_LEVEL);
}

/** All the levels in a mix, including sounds this version can't edit. */
export function totalLevel(mix: AmbientMix): number {
  return (
    LAYERS.reduce((sum, [k]) => sum + (mix[k] ?? 0), 0) +
    Object.values(mix.settings?.layers ?? {}).reduce((sum, v) => sum + Number(v.level ?? 0), 0)
  );
}

/** One added sound's values: its defaults with the stored values over them. */
export function valuesOf(definition: SoundDefinition, stored: Partial<SoundValues> | undefined) {
  return { ...definition.defaults, ...stored } as SoundValues;
}

/** Trimmed, 1–64 characters, no control characters. Returns why not, or null. */
export function nameProblem(name: string): string | null {
  const n = name.trim();
  if (!n) return "Give the mix a name to save it.";
  if ([...n].length > NAME_LIMIT) return `Use ${NAME_LIMIT} characters or fewer.`;
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f-\u009f]/.test(n)) return "Use letters, numbers and punctuation only.";
  return null;
}

/** Whole minutes from 1 to 360, or null. */
export function minutesOf(text: string): number | null {
  if (!/^\d+$/.test(text.trim())) return null;
  const m = Number(text);
  return m >= 1 && m <= MINUTES_MAX ? m : null;
}

/**
 * Full settings: what the backend left out is the default. Added sounds that
 * are present get their own defaults; ones this version doesn't know are kept
 * as they are. `layers` is always there, empty when there are none.
 */
export function complete(
  defaults: AmbientSettings,
  draft: AmbientSettingsDraft | undefined,
  sounds?: SoundDefinition[],
): AmbientSettings & { layers: ExtraLayers } {
  const out = { ...defaults, ...draft } as AmbientSettings;
  for (const [layer] of LAYERS) {
    const part = draft?.[layer] as object | undefined;
    (out as unknown as Record<Layer, object>)[layer] = { ...defaults[layer], ...part };
  }
  const layers = Object.fromEntries(
    Object.entries(draft?.layers ?? {}).map(([id, v]) => {
      const d = definitionOf(sounds, id);
      return [id, d ? valuesOf(d, v) : { ...v }];
    }),
  );
  return { ...(out.scene ? withScene(out, out.scene) : out), layers };
}

/** JSON with sorted keys, so key order never makes two recipes look different. */
export function canonical(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  if (value && typeof value === "object")
    return `{${Object.keys(value)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canonical((value as Record<string, unknown>)[k])}`)
      .join(",")}}`;
  return JSON.stringify(value ?? null);
}

/** Seeds up to this are picked anew for each play. Keep in step with `TAKES` in Rust. */
const TAKES = 16;

/** The variation someone chose, or 0 when each play picks one. */
export const chosenSeed = (seed: number | undefined) => (seed && seed > TAKES ? seed : 0);

const withoutTake = (settings: AmbientMix["settings"]) =>
  settings?.seed === undefined ? settings : { ...settings, seed: chosenSeed(settings.seed) };

/**
 * The same sound: levels, length and settings, with left-out settings as
 * defaults. Key order, a missing and an empty `layers` map don't matter, nor
 * does the variation an automatic play picked.
 */
export function sameMix(
  a: AmbientMix,
  b: AmbientMix,
  defaults: AmbientSettings | null,
  sounds?: SoundDefinition[],
) {
  const settings = (m: AmbientMix) =>
    defaults
      ? canonical(withoutTake(complete(defaults, m.settings, sounds)))
      : canonical({ ...withoutTake(m.settings), layers: m.settings?.layers ?? {} });
  const cues = (m: AmbientMix) =>
    canonical(
      (m.timeline ?? []).map((cue) => ({
        ...cue,
        mix: { ...cue.mix, settings: withoutTake(cue.mix.settings) },
      })),
    );
  return (
    LAYERS.every(([k]) => (a[k] ?? 0) === (b[k] ?? 0)) &&
    (a.minutes ?? DEFAULT_MINUTES) === (b.minutes ?? DEFAULT_MINUTES) &&
    cues(a) === cues(b) &&
    settings(a) === settings(b)
  );
}

/** A copy without one key. */
export function omit<T extends object>(value: T, key: string): T {
  return Object.fromEntries(Object.entries(value).filter(([k]) => k !== key)) as T;
}

function withoutLayers(settings: AmbientSettings): AmbientSettings {
  const copy = { ...settings };
  delete copy.layers;
  return copy;
}

/**
 * The mix as the native commands and the server take it.
 *
 * `levels` lists the sounds in the mix. Original sounds go at the root when
 * they aren't muted; their settings stay even when they are. Added sounds go
 * in `settings.layers` with their level and only the values that differ from
 * their defaults. Sounds this version doesn't know are passed on untouched.
 * Settings are left out when everything is the default.
 */
export function mixOf(
  levels: Partial<Record<string, number>>,
  minutes: number,
  settings?: AmbientSettings | null,
  defaults?: AmbientSettings | null,
  sounds?: SoundDefinition[],
): AmbientMix {
  const mix: AmbientMix = { minutes };
  for (const [k] of LAYERS) {
    const level = levels[k] ?? 0;
    if (level > 0) mix[k] = level;
  }
  if (!settings) return mix;
  const layers: ExtraLayers = {};
  for (const [id, stored] of Object.entries(settings.layers ?? {})) {
    const d = definitionOf(sounds, id);
    if (!d) {
      layers[id] = stored;
      continue;
    }
    const level = levels[id];
    if (level === undefined) continue;
    const values = valuesOf(d, stored);
    const changed = Object.fromEntries(
      Object.entries(values).filter(([key, v]) => key !== "level" && d.defaults[key] !== v),
    );
    layers[id] = { ...changed, level };
  }
  // A sound added without any values yet.
  for (const [id, level] of Object.entries(levels))
    if (level !== undefined && !isLegacy(id) && !(id in layers) && definitionOf(sounds, id))
      layers[id] = { level };
  let rest = withoutLayers(settings);
  if (settings.scene) {
    // The Sounds tab can play one layer from a draft containing several.
    const positions = Object.fromEntries(
      Object.entries(settings.scene.positions ?? {}).filter(([id]) => id in levels || id in layers),
    );
    rest = withScene(rest, { ...settings.scene, positions });
  }
  const base = defaults ? withoutLayers(defaults) : null;
  const plain = !Object.keys(layers).length;
  if (plain && base && canonical(rest) === canonical(base)) return mix;
  mix.settings = plain ? rest : { ...rest, layers };
  return mix;
}

/** A sound's recipe, local or from the server, as a preset for the mixer. */
export function presetOf(track: Track) {
  const mix = track.ambient ?? track.provider?.ambient;
  return mix ? { name: track.title, mix } : undefined;
}

/** Why the settings can't play, or null. */
export function settingsProblem(s: AmbientSettings | null): string | null {
  if (!s) return null;
  for (const [layer, name] of LAYERS.slice(0, 3)) {
    const n = s[layer as "white"];
    if (n.lowCutHz > 0 && n.highCutHz > 0 && n.lowCutHz >= n.highCutHz)
      return `${name}: the low cut must be lower than the high cut.`;
  }
  return null;
}

/** A different variation: new timing and noise patterns, same controls. */
export function newSeed(
  current: number,
  random = () => crypto.getRandomValues(new Uint32Array(1))[0] ?? 0,
) {
  let seed = random() >>> 0;
  if (seed <= TAKES) seed += TAKES + 1;
  if (seed === current) seed = seed < SEED_MAX ? seed + 1 : seed - 1;
  return seed;
}

export const qualityName: Record<AmbientQuality, string> = {
  auto: "Auto",
  standard: "Standard",
  high: "High",
  hiRes: "Hi-Res",
  ultra: "Ultra",
  custom: "Custom",
};
const qualityDetail: Partial<Record<AmbientQuality, string>> = {
  standard: "48 kHz / 16-bit",
  high: "48 kHz / 24-bit",
  hiRes: "96 kHz / 24-bit",
  ultra: "192 kHz / 24-bit",
};
export const qualityLabel = (q: AmbientQuality) =>
  qualityDetail[q] ? `${qualityName[q]} · ${qualityDetail[q]}` : qualityName[q];

export const rateText = (hz: number) => `${Number((hz / 1000).toFixed(1))} kHz`;
export const pcmText = (p: Pcm) => `${rateText(p.sampleRate)} / ${p.bitDepth}-bit`;

export function bytesText(bytes: number) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let u = 0;
  while (v >= 1000 && u < units.length - 1) {
    v /= 1000;
    u++;
  }
  return `${u === 0 ? v : v.toFixed(2)} ${units[u]}`;
}

// Filter cuts: a slider from Off through 20 Hz to 20 kHz on a log scale.
const CUT_STEPS = 100;
/** Slider position → Hz; 0 is off. */
export function cutHz(position: number): number {
  if (position <= 0) return 0;
  const hz = 20 * 1000 ** ((position - 1) / (CUT_STEPS - 1));
  return Math.min(20_000, Math.round(hz / (hz < 1000 ? 5 : 50)) * (hz < 1000 ? 5 : 50));
}
/** Hz → the nearest slider position. */
export function cutPosition(hz: number): number {
  if (hz <= 0) return 0;
  return Math.max(
    1,
    Math.min(CUT_STEPS, Math.round(1 + ((CUT_STEPS - 1) * Math.log(hz / 20)) / Math.log(1000))),
  );
}
export const cutText = (hz: number) => (hz > 0 ? `${hz.toLocaleString()} Hz` : "Off");

/** One control in a layer's settings. */
export type Control =
  | {
      kind: "amount";
      key: string;
      label: string;
      min?: number;
      max?: number;
      /** Shown after the value, e.g. "s". */
      unit?: string;
      /** Shown only when this is true; the value is kept. */
      when?: (layer: Record<string, unknown>) => boolean;
    }
  | { kind: "choice"; key: string; label: string; options: [string, string][] };

const amount = (
  key: string,
  label: string,
  extra: Partial<Extract<Control, { kind: "amount" }>> = {},
) => ({ kind: "amount", key, label, ...extra }) as Control;

/** The controls of ocean, rain and wind. Noise layers have their own, see NOISE_CONTROLS. */
export const CONTROLS: Record<"ocean" | "rain" | "wind", Control[]> = {
  ocean: [
    amount("interval", "Time between waves", { min: 3, max: 30, unit: "s" }),
    amount("duration", "Wave length", { min: 1, max: 15, unit: "s" }),
    amount("strength", "Strength"),
    amount("irregularity", "Irregularity"),
    amount("foam", "Foam"),
    amount("undertow", "Undertow"),
    amount("distance", "Distance"),
    amount("movement", "Movement"),
  ],
  rain: [
    amount("intensity", "Heaviness"),
    amount("dropSize", "Drop size"),
    amount("variation", "Variation"),
    {
      kind: "choice",
      key: "surface",
      label: "Surface",
      options: [
        ["water", "Water"],
        ["leaves", "Leaves"],
        ["window", "Window"],
        ["roof", "Roof"],
        ["pavement", "Pavement"],
      ],
    },
    amount("droplets", "Small droplets"),
    amount("drips", "Drips"),
    amount("dripInterval", "Time between drips", {
      min: 1,
      max: 60,
      unit: "s",
      when: (l) => Number(l.drips) > 0,
    }),
    amount("distance", "Distance"),
    amount("thunder", "Thunder"),
  ],
  wind: [
    amount("strength", "Steady wind"),
    amount("gustStrength", "Gust strength"),
    amount("interval", "Time between gusts", { min: 2, max: 60, unit: "s" }),
    amount("duration", "Gust length", { min: 1, max: 20, unit: "s" }),
    amount("swell", "Swell"),
    amount("turbulence", "Turbulence"),
    amount("whistling", "Whistling"),
    amount("movement", "Movement"),
    {
      kind: "choice",
      key: "environment",
      label: "Surroundings",
      options: [
        ["open", "Open"],
        ["trees", "Trees"],
        ["mountain", "Mountain"],
        ["buildings", "Buildings"],
      ],
    },
  ],
};

/** The noise layers' controls after Colour and the two cuts. */
export const NOISE_CONTROLS: Control[] = [
  amount("width", "Stereo width"),
  amount("modulation", "Level changes"),
  amount("period", "Change every", {
    min: 1,
    max: 60,
    unit: "s",
    when: (l) => Number(l.modulation) > 0,
  }),
];

/** Colour 0 is white, 50 pink and 100 brown. */
export function colourText(colour: number) {
  if (colour < 17) return "White";
  if (colour < 40) return "Between white and pink";
  if (colour <= 60) return "Pink";
  if (colour < 84) return "Between pink and brown";
  return "Brown";
}
