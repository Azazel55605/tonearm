/** Comparing a saved playlist version with the playlist as it is now. */
import type { Version, VersionPreview } from "./personal";
import type { PlaylistEntry } from "./playlists";

export interface VersionDiff {
  /** Entry IDs a restore brings back. */
  added: Set<string>;
  /** Entries of today's playlist a restore takes out. */
  removed: PlaylistEntry[];
  /** The tracks in both are in another order. */
  reordered: boolean;
}

export function compareVersion(
  now: readonly PlaylistEntry[],
  then: VersionPreview["entries"],
): VersionDiff {
  const current = new Set(now.map((e) => e.entryId));
  const saved = new Set(then.map((e) => e.entryId));
  const kept = now.filter((e) => saved.has(e.entryId)).map((e) => e.entryId);
  const before = then.filter((e) => current.has(e.entryId)).map((e) => e.entryId);
  return {
    added: new Set([...saved].filter((id) => !current.has(id))),
    removed: now.filter((e) => !saved.has(e.entryId)),
    reordered: kept.some((id, i) => id !== before[i]),
  };
}

const n = (count: number) => (count === 1 ? "1 track" : `${count.toLocaleString()} tracks`);

/** "Brings back 2 tracks, removes 1 track and changes the order." */
export function diffText(diff: VersionDiff, details = false): string {
  const parts = [
    diff.added.size && `brings back ${n(diff.added.size)}`,
    diff.removed.length && `removes ${n(diff.removed.length)}`,
    diff.reordered && "changes the order",
    details && "changes the name or description",
  ].filter((s): s is string => !!s);
  const last = parts.pop();
  if (!last) return "The same as the playlist now.";
  const text = parts.length ? `${parts.join(", ")} and ${last}` : last;
  return `Restoring ${text}.`;
}

export const operationText: Record<Version["operation"], string> = {
  create: "Made the playlist",
  baseline: "First saved version",
  edit: "Changed the name or description",
  add: "Added tracks",
  remove: "Removed tracks",
  reorder: "Changed the order",
  sharing: "Changed who can see it",
  restore: "Restored an earlier version",
};

/** The last part of a path from either kind of system. */
export const fileOf = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

/** A playlist name from a file name: "Road trip.m3u8" is "Road trip". */
export const nameOf = (file: string) => file.replace(/\.(m3u8?|xspf)$/i, "").trim();
