import { useSyncExternalStore } from "react";
import { tokens } from "./generated/tokens";

export type Theme = "dark" | "light" | "system";
const themes: readonly Theme[] = ["dark", "light", "system"];
/** How the light behind the Now playing cover follows the music. */
export type GlowLevel = "off" | "subtle" | "lively";
const glowLevels: readonly GlowLevel[] = ["off", "subtle", "lively"];

interface Materials {
  /** Colour theme; "system" follows the operating system's light or dark setting. */
  theme: Theme;
  glass: boolean;
  grain: boolean;
  grainStrength: number;
  transparency: number;
  /** Tilt the Now playing cover with the phone's motion (off by default). */
  motionTilt: boolean;
  /** Glow behind the cover moving with the music (off by default). */
  glow: GlowLevel;
  /** Whether that glow also lights the desktop mini player (on, while the glow is on). */
  miniGlow: boolean;
  /** Whether that glow also lights the desktop player bar (off by default). */
  barGlow: boolean;
  /** Light or dark to suit the album cover, when the app reports one (off by default). */
  artworkTheme: boolean;
}

const key = "tonearm.materials";
const legacyKey = "tonearm.transparency";
const defaults: Materials = {
  theme: "dark",
  glass: true,
  grain: true,
  grainStrength: tokens.glass.defaultGrainStrength,
  transparency: tokens.glass.defaultTransparency,
  motionTilt: false,
  glow: "off",
  miniGlow: true,
  barGlow: false,
  artworkTheme: false,
};
let current = defaults;
let simpleDefaults = false;
const listeners = new Set<() => void>();

function percentage(value: unknown, fallback: number) {
  return typeof value === "number" && Number.isFinite(value)
    ? Math.max(0, Math.min(100, Math.round(value)))
    : fallback;
}

function read(): Materials {
  let glass = !simpleDefaults && defaults.glass;
  const grain = !simpleDefaults && defaults.grain;
  try {
    glass = glass && localStorage.getItem(legacyKey) !== "reduced";
    const saved = JSON.parse(localStorage.getItem(key) ?? "{}") as Partial<Materials> | null;
    return {
      theme: themes.includes(saved?.theme as Theme) ? (saved?.theme as Theme) : defaults.theme,
      glass: typeof saved?.glass === "boolean" ? saved.glass : glass,
      grain: typeof saved?.grain === "boolean" ? saved.grain : grain,
      grainStrength: percentage(saved?.grainStrength, defaults.grainStrength),
      transparency: percentage(saved?.transparency, defaults.transparency),
      motionTilt: typeof saved?.motionTilt === "boolean" ? saved.motionTilt : defaults.motionTilt,
      glow: glowLevels.includes(saved?.glow as GlowLevel)
        ? (saved?.glow as GlowLevel)
        : defaults.glow,
      miniGlow: typeof saved?.miniGlow === "boolean" ? saved.miniGlow : defaults.miniGlow,
      barGlow: typeof saved?.barGlow === "boolean" ? saved.barGlow : defaults.barGlow,
      artworkTheme:
        typeof saved?.artworkTheme === "boolean" ? saved.artworkTheme : defaults.artworkTheme,
    };
  } catch {
    return { ...defaults, glass, grain };
  }
}

const lightQuery = "(prefers-color-scheme: light)";

/** A theme decided outside the setting: by the cover, or by the main window. */
let imposed: { theme: "light" | "dark"; always: boolean } | null = null;

/** The theme the setting alone gives, with "system" resolved. */
export function chosenTheme(theme: Theme = current.theme): "light" | "dark" {
  return theme === "light" || (theme === "system" && !!window.matchMedia?.(lightQuery).matches)
    ? "light"
    : "dark";
}

/**
 * Shows `theme` in place of the setting: the app's pick for the current cover, which applies
 * only while "Match theme to album artwork" is on, or with `always` the main window's theme in
 * a companion window (mini player, detached visualizer). Null returns to the setting.
 */
export function imposeTheme(theme: "light" | "dark" | null, { always = false } = {}) {
  imposed = theme ? { theme, always } : null;
  apply(current);
}

function apply(materials: Materials) {
  current = materials;
  const root = document.documentElement;
  const light =
    imposed && (imposed.always || materials.artworkTheme)
      ? imposed.theme === "light"
      : chosenTheme(materials.theme) === "light";
  if (light) root.dataset.theme = "light";
  else delete root.dataset.theme;
  if (materials.glass) delete root.dataset.transparency;
  else root.dataset.transparency = "reduced";
  root.dataset.grain = materials.grain && materials.grainStrength > 0 ? "on" : "off";
  root.style.setProperty("--ta-grain-strength", String(materials.grainStrength / 100));
  root.style.setProperty("--ta-preferred-transparency", materials.transparency + "%");
  listeners.forEach((notify) => notify());
}

function restore(event: StorageEvent) {
  if (event.key === key || event.key === legacyKey || event.key === null) apply(read());
}

/** Apply saved materials before the first React render, including the old Diagnostics preference. */
export function initializeMaterials(options: { simpleDefaults?: boolean } = {}) {
  simpleDefaults = !!options.simpleDefaults;
  apply(read());
  window.addEventListener("storage", restore);
  // "Match system" follows changes while the app is open.
  window.matchMedia?.(lightQuery).addEventListener("change", () => apply(current));
}

function subscribe(notify: () => void) {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
}

export function useMaterials() {
  return useSyncExternalStore(
    subscribe,
    () => current,
    () => defaults,
  );
}

/** Changes and saves material settings. */
export function updateMaterials(change: Partial<Materials>) {
  apply({ ...current, ...change });
  try {
    localStorage.setItem(key, JSON.stringify(current));
  } catch {
    // The controls still work for this session when storage is unavailable.
  }
}

const mediaQuery = "(prefers-reduced-transparency: reduce)";
function subscribeSystem(notify: () => void) {
  const media = window.matchMedia?.(mediaQuery);
  media?.addEventListener("change", notify);
  return () => media?.removeEventListener("change", notify);
}

export function useSystemReducedTransparency() {
  return useSyncExternalStore(subscribeSystem, () => !!window.matchMedia?.(mediaQuery).matches);
}
