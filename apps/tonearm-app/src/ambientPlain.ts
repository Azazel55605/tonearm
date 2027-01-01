/**
 * What the weather changed. A track carries only the finished sound settings; the mix as it
 * was made stays here, for this session, so it can come back when the output changes, when
 * it's edited or when the weather is turned off.
 */
import type { AmbientPreset, Track } from "./bridge";
import { presetOf } from "./ambientMix";
import { weather } from "./ambientTimeline";

const plain = new Map<number, AmbientPreset>();

export const rememberPlain = (id: number, preset: AmbientPreset) => void plain.set(id, preset);
export const forgetPlain = (id: number) => void plain.delete(id);

/** The mix without the weather, or undefined when the weather isn't in it. */
export const plainOf = (id: number) => plain.get(id);

/** The mix to use where others can hear it, when the weather isn't allowed there. */
export async function plainForRoom(id: number): Promise<AmbientPreset | undefined> {
  const preset = plain.get(id);
  if (!preset) return undefined;
  const allowed = await weather.consent().then(
    ({ consent, offline }) => !offline && consent.enabled && consent.sharedRooms,
    () => false,
  );
  return allowed ? undefined : preset;
}

/** A track's recipe to edit or reopen: never the one the weather changed. */
export const editableOf = (track: Track) => plainOf(track.id) ?? presetOf(track);
