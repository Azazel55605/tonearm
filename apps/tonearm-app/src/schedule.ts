/** Rules and texts for a scheduled station's programmes. */
import type { BroadcastDraft, OwnedBroadcast, Programme } from "./broadcasts";

export const STATION_NAME_LIMIT = 100;
export const MAX_PROGRAMMES = 24;

/** Monday first, as the server counts. 1 January 2024 was a Monday. */
export const dayName = (day: number, style: "long" | "short" = "short") =>
  new Date(2024, 0, day).toLocaleDateString(undefined, { weekday: style });
export const WEEK = [1, 2, 3, 4, 5, 6, 7];

export const clockText = (minute: number) =>
  new Date(2000, 0, 1, Math.floor(minute / 60), minute % 60).toLocaleTimeString(undefined, {
    hour: "2-digit",
    minute: "2-digit",
  });

/** "Every day", "Mon–Fri" or "Tue, Sat". */
export function daysText(days: number[]) {
  const sorted = [...new Set(days)].sort((a, b) => a - b);
  if (sorted.length === 7) return "Every day";
  const runs: number[][] = [];
  for (const day of sorted) {
    const run = runs.at(-1);
    if (run && run.at(-1) === day - 1) run.push(day);
    else runs.push([day]);
  }
  return runs
    .flatMap((run) =>
      run.length > 2
        ? [`${dayName(run[0] as number)}–${dayName(run.at(-1) as number)}`]
        : run.map((d) => dayName(d)),
    )
    .join(", ");
}

/** This device's time zone, and the ones a station can use. */
export const localZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
export function zones(...extra: string[]) {
  let known: string[] = [];
  try {
    known = Intl.supportedValuesOf("timeZone");
  } catch {
    // An older webview: the device's own zone still works.
  }
  return [...new Set([...known, "UTC", localZone(), ...extra])].sort();
}

/** The first thing to fix before saving, or null. */
export function draftError(draft: BroadcastDraft): string | null {
  const name = draft.name.trim();
  if (!name) return "Enter a name for the station.";
  if (name.length > STATION_NAME_LIMIT) return `Use at most ${STATION_NAME_LIMIT} characters.`;
  if (!draft.programmes.length) return "Add a programme.";
  const starts = new Map<string, string>();
  for (const p of draft.programmes) {
    const title = p.name.trim();
    if (!title) return "Enter a name for every programme.";
    if (title.length > STATION_NAME_LIMIT)
      return `Use at most ${STATION_NAME_LIMIT} characters for a programme name.`;
    if (!p.days.length) return `Choose at least one day for ${title}.`;
    if ("id" in p.source ? !p.source.id : !p.source.trackIds.length)
      return `Choose what ${title} plays.`;
    for (const day of p.days) {
      const at = `${day}/${p.minute}`;
      const other = starts.get(at);
      if (other !== undefined)
        return `${other} and ${title} both start on ${dayName(day, "long")} at ${clockText(p.minute)}.`;
      starts.set(at, title);
    }
  }
  return null;
}

const plays = (p: Programme) => [[...p.days].sort((a, b) => a - b), p.minute, p.source];

/** Whether saving starts the station's clock again. Names, cover and requests don't. */
export function republishes(before: OwnedBroadcast, after: BroadcastDraft) {
  return (
    before.timeZone !== after.timeZone ||
    JSON.stringify(before.programmes.map(plays)) !== JSON.stringify(after.programmes.map(plays))
  );
}

/** The next free hour, so a new programme never collides with the others. */
export function nextProgramme(programmes: Programme[]): Programme {
  const used = new Set(programmes.map((p) => p.minute));
  let hour = programmes.length ? Math.floor((programmes.at(-1)?.minute ?? 0) / 60) + 3 : 8;
  for (let i = 0; i < 24 && used.has((hour % 24) * 60); i++) hour++;
  return {
    name: programmes.length ? "" : "All day",
    days: [...WEEK],
    minute: (hour % 24) * 60,
    source: { kind: "playlist", id: "" },
  };
}
