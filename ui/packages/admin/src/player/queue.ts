import type { Track } from "./client";

// Matches tonearm_cast::connect::MAX_QUEUE for this tab and remote outputs.
export const MAX_QUEUE = 10_000;
export function checkQueueSize(size: number) {
  if (size > MAX_QUEUE)
    throw new RangeError("A queue can hold up to 10,000 tracks. Choose fewer tracks to play.");
}

// An output in shuffle mode randomizes everything after the current track.
export function randomFirst(tracks: readonly Track[]) {
  const i = Math.floor(Math.random() * tracks.length);
  const first = tracks[i];
  return first ? [first, ...tracks.slice(0, i), ...tracks.slice(i + 1)] : tracks;
}

/** Randomize a whole collection before enqueueing, without touching the displayed list. */
export function shuffled(tracks: readonly Track[]) {
  const result = [...tracks];
  for (let i = result.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    const a = result[i],
      b = result[j];
    if (a && b) {
      result[i] = b;
      result[j] = a;
    }
  }
  return result;
}
