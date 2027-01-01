import type { ReactNode } from "react";
import { Info } from "lucide-react";
import type { TrackCredit } from "../types/credits";
import type { TrackDetailsData, TrackProfile, TrackTexture } from "../types/player";
import type { SignalPath } from "../types/signalPath";
import { CreditList, groupCredits } from "./Credits";
import { EmptyState } from "./EmptyState";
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

const TEXTURE: Record<TrackTexture["textures"][number], string> = {
  percussive: "Percussive",
  sustained: "Sustained tones",
  bassForward: "Strong bass",
  bright: "Bright",
};
const VOCALS: Record<TrackTexture["vocals"], string | null> = {
  lyrics: "Has lyrics",
  instrumentalTag: "Tagged as instrumental",
  unknown: null,
};

/** Relative measurements used by Discover. Missing ones are left out. */
function Profile({
  profile: p,
  texture,
}: {
  profile?: TrackProfile | null | undefined;
  texture?: TrackTexture | undefined;
}) {
  const vocals = texture && VOCALS[texture.vocals];
  const textures = texture?.textures.map((t) => TEXTURE[t]).filter(Boolean) ?? [];
  if (!p && !vocals && !textures.length) return null;
  const level = (n: number) => `${Math.round(n)} of 100`;
  return (
    <section className="ta-details__section" aria-label="Sound character">
      <h3 className="ta-label">Sound character</h3>
      <dl>
        {p && (
          <>
            <Row term="Energy" data>
              {level(p.energy)}
            </Row>
            <Row term="Rhythm" data>
              {level(p.rhythm)}
            </Row>
            <Row term="Bass" data>
              {level(p.bass)}
            </Row>
            <Row term="Midrange" data>
              {level(p.midrange)}
            </Row>
            <Row term="Brightness" data>
              {level(p.brightness)}
            </Row>
            <Row term="Tonal" data>
              {level(p.tonal)}
            </Row>
          </>
        )}
        {textures.length > 0 && <Row term="May sound">{textures.join(", ")}</Row>}
        {vocals && <Row term="Vocals">{vocals}</Row>}
      </dl>
      <p className="ta-secondary">
        Rough estimates for comparing tracks. They describe the recording, not its singers or
        instruments.
      </p>
    </section>
  );
}

export interface TrackDetailsProps {
  details: TrackDetailsData;
  signalPath?: SignalPath | undefined;
  /** Whether ReplayGain is currently applied to playback. */
  replayGainApplied?: boolean;
  /** Opens a credited person; leave out to show plain names. */
  onPerson?: ((credit: TrackCredit) => void) | undefined;
  /** Nothing is playing, so there is nothing to describe. */
  idle?: boolean | undefined;
}

/** Everything known about the playing track: credits, the file itself, and loudness data. */
export function TrackDetails({
  details: d,
  signalPath,
  replayGainApplied = false,
  onPerson,
  idle = false,
}: TrackDetailsProps) {
  if (idle)
    return (
      <EmptyState
        icon={<Info size={24} />}
        title="Nothing playing"
        body="The track's details show up here once it plays."
      />
    );
  const f = d.file;
  const tags = d.recordingTags;
  const measured = d.analysis?.status === "ready" ? d.analysis : null;
  const bpm = d.profile?.bpm ?? measured?.bpm;
  const key = d.profile?.key ?? measured?.key;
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
          {tags?.label && <Row term="Label">{tags.label}</Row>}
          {tags?.catalogNumber && (
            <Row term="Catalogue number" data>
              {tags.catalogNumber}
            </Row>
          )}
          {tags?.country && <Row term="Release country">{tags.country}</Row>}
          {tags?.barcode && (
            <Row term="Barcode" data>
              {tags.barcode}
            </Row>
          )}
          {tags?.isrc && (
            <Row term="ISRC" data>
              {tags.isrc}
            </Row>
          )}
        </dl>
      </section>
      {d.analysis && (
        <section className="ta-details__section" aria-label="Audio analysis">
          <h3 className="ta-label">Audio analysis</h3>
          {d.analysis.status === "ready" ? (
            <>
              <dl>
                <Row term="Tempo" data>
                  {bpm ? `${Math.round(bpm)} BPM` : "—"}
                </Row>
                <Row term="Key">{key ?? "—"}</Row>
                <Row term="Loudness" data>
                  {measurement(d.analysis.loudnessLufs, "LUFS")}
                </Row>
                {d.analysis.albumLufs !== undefined && (
                  <Row term="Album loudness" data>
                    {measurement(d.analysis.albumLufs, "LUFS")}
                  </Row>
                )}
                {d.analysis.albumPeakDb !== undefined && (
                  <Row term="Album true peak" data>
                    {measurement(d.analysis.albumPeakDb, "dBTP")}
                  </Row>
                )}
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
      <Profile profile={d.profile} texture={d.texture} />
      {d.people?.length ? (
        <section className="ta-details__section">
          <h3 className="ta-label">Credits</h3>
          <CreditList groups={groupCredits(d.people)} onPerson={onPerson} />
        </section>
      ) : d.credits.length > 0 ? (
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
      ) : null}
      <section className="ta-details__section">
        <h3 className="ta-label">File</h3>
        <dl>
          <Row term="Format" data>
            {f.codec} in {f.container}
          </Row>
          <Row term="Audio" data>
            {[
              // Zero means the file doesn't say, as in most lossy formats.
              [f.bitDepth && `${f.bitDepth}-bit`, f.sampleRate && `${f.sampleRate / 1000} kHz`]
                .filter(Boolean)
                .join(" / "),
              f.channels && (f.channels === 2 ? "stereo" : `${f.channels} ch`),
            ]
              .filter(Boolean)
              .join(" · ") || "—"}
          </Row>
          <Row term="Bitrate" data>
            {f.bitrateKbps ? `${f.bitrateKbps.toLocaleString("en")} kbps` : "—"}
          </Row>
          <Row term="Size" data>
            {formatBytes(f.sizeBytes)}
          </Row>
          <Row term="Path" data>
            <span className="ta-details__path">{f.path}</span>
          </Row>
        </dl>
      </section>
      {d.levels && d.analysis?.status !== "ready" && (
        <section className="ta-details__section" aria-label="Measured levels">
          <h3 className="ta-label">Measured levels</h3>
          <dl>
            <Row term="Loudness" data>
              {measurement(d.levels.trackLufs, "LUFS")}
            </Row>
            <Row term="True peak" data>
              {measurement(d.levels.trackPeakDb, "dBTP")}
            </Row>
            <Row term="Album loudness" data>
              {measurement(d.levels.albumLufs, "LUFS")}
            </Row>
            <Row term="Album true peak" data>
              {measurement(d.levels.albumPeakDb, "dBTP")}
            </Row>
          </dl>
        </section>
      )}
      {d.replayGain && (
        <section className="ta-details__section">
          <h3 className="ta-label">Loudness</h3>
          <dl>
            {d.replayGain.trackGainDb != null && (
              <Row term="Track gain" data>
                {signed(d.replayGain.trackGainDb)}
              </Row>
            )}
            {d.replayGain.albumGainDb != null && (
              <Row term="Album gain" data>
                {signed(d.replayGain.albumGainDb)}
              </Row>
            )}
            {d.replayGain.trackPeak != null && (
              <Row term="Track peak" data>
                {d.replayGain.trackPeak.toFixed(6)}
              </Row>
            )}
            {d.replayGain.albumPeak != null && (
              <Row term="Album peak" data>
                {d.replayGain.albumPeak.toFixed(6)}
              </Row>
            )}
          </dl>
          <p className="ta-tertiary ta-details__note">
            {replayGainApplied
              ? "Playing at the level of these values, so the output is not bit-perfect."
              : "Read from the file. Loudness normalization can use them, but they aren't applied to this track now."}
          </p>
        </section>
      )}
      {(d.acoustidId || d.hasAcoustidFingerprint) && (
        <section className="ta-details__section">
          <h3 className="ta-label">AcoustID</h3>
          <dl>
            {d.acoustidId && (
              <Row term="Track ID" data>
                {d.acoustidId}
              </Row>
            )}
            {d.identifiedAs && <Row term="Identified as">{d.identifiedAs}</Row>}
            {d.identificationSource && (
              <Row term="Matched using">
                {
                  {
                    taggedId: "ID in file",
                    taggedFingerprint: "Fingerprint in file",
                    generated: "Fingerprint generated on server",
                  }[d.identificationSource]
                }
              </Row>
            )}
            {d.hasAcoustidFingerprint && d.identificationSource !== "taggedFingerprint" && (
              <Row term="Fingerprint">In file</Row>
            )}
          </dl>
        </section>
      )}
      {(d.musicBrainz || tags?.artistId || tags?.releaseGroupId || tags?.releaseTrackId) && (
        <section className="ta-details__section">
          <h3 className="ta-label">MusicBrainz</h3>
          <dl>
            {d.musicBrainz?.recordingId && (
              <Row term="Recording" data>
                {d.musicBrainz.recordingId}
              </Row>
            )}
            {d.musicBrainz?.releaseId && (
              <Row term="Release" data>
                {d.musicBrainz.releaseId}
              </Row>
            )}
            {tags?.artistId && (
              <Row term="Artist" data>
                {tags.artistId}
              </Row>
            )}
            {tags?.releaseGroupId && (
              <Row term="Release group" data>
                {tags.releaseGroupId}
              </Row>
            )}
            {tags?.releaseTrackId && (
              <Row term="Release track" data>
                {tags.releaseTrackId}
              </Row>
            )}
          </dl>
        </section>
      )}
    </div>
  );
}
