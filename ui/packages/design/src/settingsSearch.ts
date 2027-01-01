/** Shared by the searches through settings in the app and the server admin. */

/** Lower case without accents, for comparing what people type. */
export const foldText = (s: string) =>
  s
    .toLocaleLowerCase()
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "");

/** Words people use for the same thing. Any of them finds settings that use another. */
const SAME: readonly (readonly string[])[] = [
  ["dark", "light", "night", "theme"],
  ["loud", "loudness", "normal", "normalization", "replaygain", "volume", "level"],
  ["quality", "bitrate", "kbps", "mp3", "lossless"],
  ["mobile data", "cellular", "lte", "5g", "wi-fi", "wifi"],
  ["cache", "storage", "space", "disk"],
  ["lights", "lamp", "govee", "lighting", "hue"],
  ["headphones", "speaker", "dac", "output", "sound card"],
  ["transparency", "opacity", "blur", "glass"],
  ["crossfade", "fade", "transition", "overlap"],
  ["scrobble", "listenbrainz", "last.fm", "lastfm"],
  ["hotkey", "shortcut", "keyboard", "keys"],
  ["tray", "background", "minimize", "close"],
  ["alarm", "wake", "timer", "schedule"],
  ["certificate", "https", "ssl", "tls"],
  ["login", "account", "sign in", "sign out", "server", "disconnect"],
  ["folder", "directory", "path", "location"],
  ["update", "version", "release", "upgrade"],
  ["tutorial", "welcome", "setup", "onboarding", "guide"],
];

/** The word itself and what else it can be called. Short beginnings don't count. */
export function alike(word: string): string[] {
  const groups =
    word.length < 3
      ? []
      : SAME.filter((g) => g.some((w) => w.startsWith(word) || word === `${w}s`));
  return [word, ...groups.flat()];
}

/** Scrolls a setting into view, opens what hides it, puts the cursor on it and marks it. */
export function reveal(el: HTMLElement) {
  for (let box = el.closest("details"); box; box = box.parentElement?.closest("details") ?? null)
    box.setAttribute("open", "");
  el.scrollIntoView({ block: "center", behavior: "instant" });
  el.querySelector<HTMLElement>("input, select, textarea, button")?.focus({ preventScroll: true });
  el.removeAttribute("data-found");
  // Restart the mark's animation when the same setting is found twice.
  void el.offsetWidth;
  el.setAttribute("data-found", "");
  el.addEventListener("animationend", () => el.removeAttribute("data-found"), { once: true });
}
