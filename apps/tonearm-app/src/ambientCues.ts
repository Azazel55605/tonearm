/** Checks and text for the changes in a soundscape's timeline. */
import { destination, MAX_CHANGES } from "./ambientTimeline";
import {
  DEFAULT_MINUTES,
  complete,
  levelsOf,
  settingsProblem,
  soundsOf,
  totalLevel,
} from "./ambientMix";
import type { AmbientCatalogue, AmbientKeyframe, AmbientMix } from "./bridge";

/** 95 → "1:35", 3700 → "1:01:40". */
export function clock(seconds: number): string {
  const s = Math.floor(seconds % 60);
  const m = Math.floor(seconds / 60) % 60;
  const h = Math.floor(seconds / 3600);
  const two = (n: number) => String(n).padStart(2, "0");
  return h ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
}

/** "1:35", "1:01:40" or plain seconds; NaN when it's none of them. */
export function parseClock(text: string): number {
  const t = text.trim();
  if (!/^\d+(:[0-5]?\d){0,2}$/.test(t)) return NaN;
  return t.split(":").reduce((sum, part) => sum * 60 + Number(part), 0);
}

/** Whole seconds, undefined when left blank, NaN when it isn't a number. */
export function parseFade(text: string): number | undefined {
  const t = text.trim();
  return t ? (/^\d+$/.test(t) ? Number(t) : NaN) : undefined;
}

export const isSilent = (mix: AmbientMix) => totalLevel(mix) === 0;

/** Why each change can't play, in order; null for the ones that can. */
export function cueProblems(
  cues: readonly AmbientKeyframe[],
  minutes: number,
  catalogue: AmbientCatalogue | null,
): (string | null)[] {
  let before = 0;
  return cues.map((cue, i) => {
    const from = before;
    // A time that can't be read doesn't make the ones after it wrong.
    if (Number.isFinite(cue.atSec)) before = Math.max(before, cue.atSec);
    if (!Number.isFinite(cue.atSec)) return "Enter a time like 1:30.";
    if (cue.atSec <= from)
      return i
        ? `Set a time after the change before it, ${clock(from)}.`
        : "Set a time after the start.";
    if (cue.atSec > minutes * 60) return `Set a time within the length, ${clock(minutes * 60)}.`;
    const room = cue.atSec - from;
    if (cue.fadeSec !== undefined && !(cue.fadeSec >= 1 && cue.fadeSec <= room))
      return `Fade for 1 to ${room} seconds, or leave it blank.`;
    if (isSilent(cue.mix)) return "Add or turn up a sound in this change.";
    return catalogue?.defaults
      ? settingsProblem(complete(catalogue.defaults, cue.mix.settings, catalogue.sounds))
      : null;
  });
}

/** Changes in the order they happen; ones without a readable time stay where they are. */
export const inOrder = (cues: AmbientKeyframe[]) =>
  cues.every((c) => Number.isFinite(c.atSec)) ? [...cues].sort((a, b) => a.atSec - b.atSec) : cues;

/** A new change after the last one, starting as a copy of how it sounds by then. */
export function nextCue(
  start: AmbientMix,
  cues: readonly AmbientKeyframe[],
  minutes: number,
): AmbientKeyframe | null {
  const last = cues.at(-1);
  const from = last?.atSec ?? 0;
  const room = minutes * 60 - from;
  if (cues.length >= MAX_CHANGES || !(room >= 2)) return null;
  const step = Math.floor(room / 2);
  return { atSec: from + step, fadeSec: Math.min(30, step), mix: destination(last?.mix ?? start) };
}

/** The sounds heard in a mix: "Rain, Wind". */
export function soundNames(mix: AmbientMix, catalogue: AmbientCatalogue | null): string {
  const names = new Map(soundsOf(catalogue).map((s) => [s.id, s.name]));
  const heard = Object.entries(levelsOf(mix, catalogue?.defaults, catalogue?.sounds))
    .filter(([, level]) => level > 0)
    .map(([id]) => names.get(id) ?? id);
  return heard.join(", ") || "No sounds";
}

export const changesText = (n: number) => `${n} ${n === 1 ? "change" : "changes"}`;

/** Where each part starts and how long it takes to arrive, as shares of the whole length. */
export function stages(mix: AmbientMix) {
  const total = (mix.minutes ?? DEFAULT_MINUTES) * 60;
  let from = 0;
  return [
    { mix, start: 0, fade: 0 },
    ...(mix.timeline ?? []).map((cue) => {
      const fade = cue.fadeSec ?? cue.atSec - from;
      const start = Math.min(1, Math.max(0, (cue.atSec - fade) / total));
      from = cue.atSec;
      return { mix: cue.mix, start, fade: Math.max(0, fade / total) };
    }),
  ];
}
