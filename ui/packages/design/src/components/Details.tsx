import type { ReactNode } from "react";
import type { TrackDetailsData } from "../types/player";
import type { SignalPath } from "../types/signalPath";
import { describeSignalPath, SignalTrace } from "./SignalPath";

export function formatBytes(bytes: number): string {
  const units = ["B", "KB", "MB", "GB"];
  let v = bytes;
  let u = 0;
  while (v >= 1000 && u < units.length - 1) {
    v /= 1000;
    u++;
  }
  return `${v.toFixed(u === 0 ? 0 : 1)} ${units[u]}`;
}

const measurement = (n: number | null, unit: string) =>
  n == null ? "—" : `${n.toFixed(1).replace("-", "−")} ${unit}`;

const signed = (db: number) => `${db > 0 ? "+" : db < 0 ? "−" : ""}${Math.abs(db).toFixed(2)} dB`;

function Row({
  term,
  children,
  data = false,
}: {
  term: string;
  children: ReactNode;
  data?: boolean;
}) {
  return (
    <div className="ta-details__row">
      <dt>{term}</dt>
      <dd className={data ? "ta-data" : undefined}>{children}</dd>
    </div>
  );
}

export interface TrackDetailsProps {
  details: TrackDetailsData;
  signalPath?: SignalPath | undefined;
  /** Whether ReplayGain is currently applied to playback. */
  replayGainApplied?: boolean;
}

/** Everything known about the playing track: credits, the file itself, and loudness data. */
export function TrackDetails({
  details: d,
  signalPath,
  replayGainApplied = false,
}: TrackDetailsProps) {
  const f = d.file;
  const position =
    d.trackNumber !== undefined
      ? `${d.discNumber !== undefined ? `Disc ${d.discNumber}, ` : ""}track ${d.trackNumber}${d.trackCount ? ` of ${d.trackCount}` : ""}`
      : undefined;
  return (
    <div className="ta-details">
      {signalPath && (
        <section className="ta-details__section" aria-label="Signal path summary">
          <h3 className="ta-label">Signal path</h3>
          <p className="ta-details__signal">
            <SignalTrace path={signalPath} />
            <span>{describeSignalPath(signalPath)}</span>
          </p>
        </section>
      )}
      <section className="ta-details__section">
        <h3 className="ta-label">Track</h3>
        <dl>
          <Row term="Album">{d.album}</Row>
          {d.albumArtist && d.albumArtist !== d.artist && (
            <Row term="Album artist">{d.albumArtist}</Row>
          )}
          {position && <Row term="Position">{position}</Row>}
          {d.year !== undefined && <Row term="Year">{d.year}</Row>}
          {d.genre && <Row term="Genre">{d.genre}</Row>}
        </dl>
      </section>
      {d.analysis && (
        <section className="ta-details__section" aria-label="Audio analysis">
          <h3 className="ta-label">Audio analysis</h3>
          {d.analysis.status === "ready" ? (
            <>
              <dl>
                <Row term="Tempo" data>
                  {d.analysis.bpm ? `${d.analysis.bpm} BPM` : "—"}
                </Row>
                <Row term="Key">{d.analysis.key ?? "—"}</Row>
                <Row term="Loudness" data>
                  {measurement(d.analysis.loudnessLufs, "LUFS")}
                </Row>
                <Row term="True peak" data>
                  {measurement(d.analysis.truePeakDb, "dBTP")}
                </Row>
                <Row term="Dynamic range (PLR)" data>
                  {measurement(d.analysis.dynamicRangeDb, "dB")}
                </Row>
                <Row term="Loudness range" data>
                  {measurement(d.analysis.loudnessRangeLu, "LU")}
                </Row>
              </dl>
              <p className="ta-secondary">
                Tempo and key are estimates. PLR compares true peak with integrated loudness.
              </p>
            </>
          ) : (
            <p className="ta-secondary">
              {d.analysis.status === "pending"
                ? "Analysing on the server…"
                : "Analysis unavailable."}
            </p>
          )}
        </section>
      )}
      {d.credits.length > 0 && (
        <section className="ta-details__section">
          <h3 className="ta-label">Credits</h3>
          <dl>
            {d.credits.map((c) => (
              <Row key={c.role} term={c.role}>
                {c.names.join(", ")}
              </Row>
            ))}
          </dl>
        </section>
      )}
      <section className="ta-details__section">
        <h3 className="ta-label">File</h3>
        <dl>
          <Row term="Format" data>
            {f.codec} in {f.container}
          </Row>
          <Row term="Audio" data>
            {f.bitDepth}-bit / {f.sampleRate / 1000} kHz ·{" "}
            {f.channels === 2 ? "stereo" : `${f.channels} ch`}
          </Row>
          <Row term="Bitrate" data>
            {f.bitrateKbps.toLocaleString("en")} kbps
          </Row>
          <Row term="Size" data>
            {formatBytes(f.sizeBytes)}
          </Row>
          <Row term="Path" data>
            <span className="ta-details__path">{f.path}</span>
          </Row>
        </dl>
      </section>
      {d.replayGain && (
        <section className="ta-details__section">
          <h3 className="ta-label">Loudness</h3>
          <dl>
            <Row term="Track gain" data>
              {signed(d.replayGain.trackGainDb)}
            </Row>
            <Row term="Album gain" data>
              {signed(d.replayGain.albumGainDb)}
            </Row>
            <Row term="Track peak" data>
              {d.replayGain.trackPeak.toFixed(6)}
            </Row>
          </dl>
          <p className="ta-tertiary ta-details__note">
            {replayGainApplied
              ? "ReplayGain is on: playback volume is adjusted, so output is not bit-perfect."
              : "ReplayGain is off. These values are read from the file and not applied."}
          </p>
        </section>
      )}
      {d.musicBrainz && (
        <section className="ta-details__section">
          <h3 className="ta-label">MusicBrainz</h3>
          <dl>
            {d.musicBrainz.recordingId && (
              <Row term="Recording" data>
                {d.musicBrainz.recordingId}
              </Row>
            )}
            {d.musicBrainz.releaseId && (
              <Row term="Release" data>
                {d.musicBrainz.releaseId}
              </Row>
            )}
          </dl>
        </section>
      )}
    </div>
  );
}
