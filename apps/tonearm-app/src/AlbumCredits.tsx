/** Everyone credited on an album, and how a credit leads to a person. */
import { CreditList, groupCredits, type TrackCredit } from "@tonearm/design";
import { onDevice, type Track } from "./bridge";

/** Which person, and in which library: the same ID can exist in both. */
export interface PersonRef {
  source: "server" | "device";
  id: string;
  name: string;
}

export const personOf = (track: Pick<Track, "id">, credit: TrackCredit): PersonRef => ({
  source: onDevice(track.id) ? "device" : "server",
  id: credit.personId,
  name: credit.name,
});

/** Which of an album's tracks a credit covers; nothing when it's all of them. */
function coverage(on: Track[], all: Track[]): string | undefined {
  const own = [...new Set(on)];
  if (own.length >= all.length) return undefined;
  if (own.length > 4 || own.some((t) => t.trackNumber === null)) return `on ${own.length} tracks`;
  const discs = new Set(all.map((t) => t.discNumber ?? 1)).size > 1;
  const numbers = own.map((t) =>
    discs ? `${t.discNumber ?? 1}-${t.trackNumber}` : `${t.trackNumber}`,
  );
  return `on ${numbers.length === 1 ? "track" : "tracks"} ${numbers.join(", ")}`;
}

/** Everyone credited on an album, by role. Older libraries have none, and nothing shows. */
export function AlbumCredits({
  tracks,
  onPerson,
}: {
  tracks: Track[];
  onPerson?: ((person: PersonRef) => void) | undefined;
}) {
  const credits = tracks.flatMap((track) => (track.credits ?? []).map((c) => ({ ...c, track })));
  const [first] = tracks;
  if (!credits.length || !first) return null;
  return (
    <section className="app-section app-credits" aria-labelledby="album-credits">
      <h2 id="album-credits" className="ta-title">
        Credits
      </h2>
      <CreditList
        groups={groupCredits(credits, (own) =>
          coverage(
            own.map((c) => c.track),
            tracks,
          ),
        )}
        onPerson={onPerson && ((credit) => onPerson(personOf(first, credit)))}
      />
    </section>
  );
}
