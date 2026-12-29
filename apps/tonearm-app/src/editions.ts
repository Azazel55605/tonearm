import type { EditionAlbum, EditionIndex } from "@tonearm/design";
import { server } from "./bridge";

export interface OtherEdition {
  album: EditionAlbum;
  /** This album as compared with the edition, for showing the two side by side. */
  current: EditionAlbum;
  /** Suggested by the server, not confirmed by an admin. */
  possible: boolean;
}

export interface AlbumEditions {
  preferredId: number | undefined;
  others: OtherEdition[];
}

/** One comparison covers this many albums, this one included. */
const COMPARED = 12;

/** Every other edition of a server album. Older servers answer 404. */
export async function loadEditions(id: number): Promise<AlbumEditions> {
  const index = await server.get<EditionIndex>(`library/editions?album=${id}`);
  const grouped = new Set(index.groups.flatMap((g) => g.albumIds));
  const ids = [...new Set([...grouped, ...index.suggestions.flatMap((s) => s.albumIds)])].filter(
    (other) => other !== id,
  );
  const others: OtherEdition[] = [];
  for (let at = 0; at < ids.length; at += COMPARED - 1) {
    const { albums } = await server.send<{ albums: EditionAlbum[] }>(
      "POST",
      "library/editions/compare",
      { albumIds: [id, ...ids.slice(at, at + COMPARED - 1)] },
    );
    const [current, ...rest] = albums;
    if (current)
      others.push(...rest.map((album) => ({ album, current, possible: !grouped.has(album.id) })));
  }
  return { preferredId: index.groups[0]?.preferredAlbumId, others };
}

/** What sets an edition apart, in a line. */
export function editionNote(e: OtherEdition, preferredId: number | undefined) {
  return e.album.id === preferredId ? "Preferred" : e.possible ? "Possible edition" : null;
}
