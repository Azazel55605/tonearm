/** Two or more editions of an album beside each other, track by track. */
import { useMemo } from "react";
import {
  editionRows,
  type EditionAlbum,
  type EditionMatchKind,
  type EditionTrack,
} from "../types/editions";
import { formatDuration } from "../util";
import { Artwork } from "./Artwork";

const matchLabels: Record<EditionMatchKind, string> = {
  exactFile: "Same file",
  candidateRecording: "Probably the same recording",
  possibleAlternateEncoding: "Possibly another encoding",
  possibleAlternateMaster: "Possibly another master",
};

const level = (n: number, unit: string) => `${n.toFixed(1).replace("-", "−")}\u00a0${unit}`;

function formatOf(t: EditionTrack) {
  const codec = t.codec.toUpperCase();
  if (!t.lossless && t.bitrateKbps) return `${codec} ${t.bitrateKbps} kbps`;
  if (t.bitDepth && t.sampleRate)
    return `${codec} ${t.bitDepth}/${Math.round(t.sampleRate / 100) / 10}`;
  return codec;
}

/** The format most of an edition's tracks have, or that they differ. */
export function editionFormat(album: EditionAlbum) {
  const formats = new Set(album.tracks.map(formatOf));
  return formats.size > 1 ? "Mixed formats" : ([...formats][0] ?? "No tracks");
}

function levels(m: {
  loudnessLufs: number | null;
  truePeakDb: number | null;
  dynamicRangeDb?: number | null;
  loudnessRangeLu?: number | null;
}) {
  return [
    m.loudnessLufs != null && level(m.loudnessLufs, "LUFS"),
    m.truePeakDb != null && `peak ${level(m.truePeakDb, "dBTP")}`,
    m.dynamicRangeDb != null && `peak to loudness ${level(m.dynamicRangeDb, "dB")}`,
    m.loudnessRangeLu != null && `range ${level(m.loudnessRangeLu, "LU")}`,
  ]
    .filter(Boolean)
    .join(" · ");
}

export function EditionComparison({
  albums,
  preferredId,
  artUrl,
  rowStops = false,
}: {
  albums: readonly EditionAlbum[];
  preferredId?: number | undefined;
  artUrl: (artworkId: number | null) => string | undefined;
  /** For a TV remote, which scrolls by moving focus from row to row. */
  rowStops?: boolean;
}) {
  const rows = useMemo(() => editionRows(albums), [albums]);
  const shared = rows.filter((r) => r.every(Boolean)).length;
  return (
    <div className="ta-editions">
      <p className="ta-secondary">
        {shared} of {rows.length} tracks{" "}
        {albums.length > 2 ? "are on every edition" : "are on both"}. Matches other than “Same file”
        are suggestions from tags and measurements.
      </p>
      <div
        className="ta-editions__scroll"
        role="region"
        aria-label="Editions side by side"
        tabIndex={rowStops ? undefined : 0}
        data-no-swipe=""
      >
        <table className="ta-editions__table">
          <thead>
            <tr>
              {albums.map((a) => (
                <th key={a.id} scope="col">
                  <Artwork
                    src={artUrl(a.artworkId)}
                    seed={`${a.artist} — ${a.title}`}
                    alt=""
                    className="ta-editions__art"
                  />
                  <span className="ta-editions__title">{a.title}</span>
                  <span className="ta-secondary">
                    {[a.year, editionFormat(a)].filter(Boolean).join(" · ")}
                  </span>
                  <span className="ta-data ta-secondary">
                    {levels(a) || "Loudness not measured yet"}
                  </span>
                  {a.id === preferredId && <span className="ta-editions__badge">Preferred</span>}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr
                key={row.find(Boolean)?.track.id}
                {...(rowStops && { tabIndex: 0, "data-tv-stop": "" })}
              >
                {row.map((cell, i) => (
                  <td key={albums[i]?.id}>
                    {cell ? (
                      <>
                        <span className="ta-editions__track">
                          <span className="ta-data ta-secondary">
                            {(cell.track.disc ?? 1) > 1 && `${cell.track.disc}-`}
                            {cell.track.number ?? "–"}
                          </span>
                          <span>{cell.track.title}</span>
                        </span>
                        <span className="ta-data ta-secondary">
                          {formatDuration(cell.track.durationMs / 1000)} · {formatOf(cell.track)}
                        </span>
                        <span className="ta-data ta-secondary">
                          {levels(cell.track) || "Not measured yet"}
                        </span>
                        {cell.kind && (
                          <span className="ta-editions__match">{matchLabels[cell.kind]}</span>
                        )}
                      </>
                    ) : (
                      <span className="ta-secondary">No match</span>
                    )}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
