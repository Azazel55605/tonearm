/** Editions of one album, as the server's `library/editions` endpoints describe them. */

export interface EditionGroup {
  id: number;
  name: string;
  /** A hint for display. Every edition stays reachable. */
  preferredAlbumId: number;
  albumIds: number[];
}

export interface EditionSuggestion {
  albumIds: number[];
  reason: "releaseGroup" | "artistTitle";
}

export interface EditionIndex {
  groups: EditionGroup[];
  suggestions: EditionSuggestion[];
}

/** Only `exactFile` is certain; the others are suggestions. */
export type EditionMatchKind =
  "exactFile" | "candidateRecording" | "possibleAlternateEncoding" | "possibleAlternateMaster";

export interface EditionTrack {
  id: number;
  disc: number | null;
  number: number | null;
  title: string;
  durationMs: number;
  codec: string;
  lossless: boolean;
  sampleRate: number | null;
  bitDepth: number | null;
  channels: number | null;
  bitrateKbps: number | null;
  loudnessLufs: number | null;
  truePeakDb: number | null;
  dynamicRangeDb: number | null;
  loudnessRangeLu: number | null;
  matches: { trackId: number; kind: EditionMatchKind }[];
}

export interface EditionAlbum {
  id: number;
  title: string;
  artist: string;
  year: number | null;
  /** Separated by hand from another album. */
  manual: boolean;
  artworkId: number | null;
  loudnessLufs: number | null;
  truePeakDb: number | null;
  tracks: EditionTrack[];
}

export interface EditionCell {
  track: EditionTrack;
  /** How it relates to the first track in its row. */
  kind?: EditionMatchKind | undefined;
}

const certainty: EditionMatchKind[] = [
  "exactFile",
  "candidateRecording",
  "possibleAlternateEncoding",
  "possibleAlternateMaster",
];

/** One row per recording, one cell per album. A track without a match gets its own row. */
export function editionRows(albums: readonly EditionAlbum[]): (EditionCell | null)[][] {
  const placed = new Set<number>();
  return albums.flatMap((album, column) =>
    album.tracks.flatMap((track) => {
      if (placed.has(track.id)) return [];
      placed.add(track.id);
      return [
        albums.map((other, i): EditionCell | null => {
          if (i === column) return { track };
          if (i < column) return null;
          const free = track.matches.filter(
            (m) => !placed.has(m.trackId) && other.tracks.some((t) => t.id === m.trackId),
          );
          const best = certainty.flatMap((kind) => free.filter((m) => m.kind === kind))[0];
          const match = best && other.tracks.find((t) => t.id === best.trackId);
          if (!best || !match) return null;
          placed.add(match.id);
          return { track: match, kind: best.kind };
        }),
      ];
    }),
  );
}
