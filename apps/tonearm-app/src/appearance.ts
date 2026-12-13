import { useEffect, useLayoutEffect, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { imposeTheme, useMaterials, type ArtPalette } from "@tonearm/design";

type Theme = "light" | "dark";

const system = () => window.matchMedia?.("(prefers-color-scheme: light)");
const watch = (notify: () => void) => {
  const mq = system();
  mq?.addEventListener("change", notify);
  return () => mq?.removeEventListener("change", notify);
};

export function coverTheme(color: string | undefined, fallback: Theme): Theme {
  if (!color || !/^#[0-9a-f]{6}$/i.test(color)) return fallback;
  const linear = (index: number) => {
    const channel = parseInt(color.slice(index, index + 2), 16) / 255;
    return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  };
  const luminance = 0.2126 * linear(1) + 0.7152 * linear(3) + 0.0722 * linear(5);
  // Only select complete, contrast-tested token sets. Never use a cover
  // colour directly for text or controls.
  return luminance >= 0.32 ? "light" : "dark";
}

/**
 * The theme on screen: the Theme setting in Advanced materials, or with "Match theme to album
 * artwork" light or dark for the current cover (`cover` is undefined while it loads, null
 * without one). Shown through the materials, so only they write `data-theme`; also sets the
 * Android system bars, and is sent to the companion windows.
 */
export function useCoverTheme(
  cover: ArtPalette | null | undefined,
  android: boolean,
  room: boolean,
): Theme {
  const { theme: setting, artworkTheme } = useMaterials();
  const light = useSyncExternalStore(watch, () => !!system()?.matches);
  const fallback: Theme = setting === "light" || (setting === "system" && light) ? "light" : "dark";
  const [previous, remember] = useState(fallback);
  const theme = !artworkTheme
    ? fallback
    : cover === undefined
      ? previous
      : coverTheme(cover?.dominant, fallback);
  if (theme !== previous) remember(theme);
  useLayoutEffect(() => {
    imposeTheme(theme);
    return () => imposeTheme(null);
  }, [theme]);
  useEffect(() => {
    if (android)
      void invoke("android_appearance", { light: theme === "light", immersive: room }).catch(
        () => {},
      );
  }, [android, theme, room]);
  useEffect(
    () => () => {
      if (android)
        void invoke("android_appearance", {
          light: document.documentElement.dataset.theme === "light",
          immersive: false,
        }).catch(() => {});
    },
    [android],
  );
  return theme;
}
