import { Cast, Globe, Home, Pause, Square } from "lucide-react";
import type { StreamSession } from "../types/player";
import { formatDuration } from "../util";
import { Artwork } from "./Artwork";
import { Button } from "./Button";
import { Glass } from "./Glass";
import { LevelMeter } from "./LevelMeter";
import { StatusBadge } from "./Status";

const mbps = (kbps: number) => (kbps >= 1000 ? `${(kbps / 1000).toFixed(1)} Mbps` : `${kbps} kbps`);

export function describeDelivery(s: StreamSession): string {
  const d = s.delivery;
  return d.kind === "original"
    ? `Original · ${d.format} · ${mbps(d.bitrateKbps)}`
    : `Transcoded · ${d.from} → ${d.to} · ${d.bitrateKbps ? mbps(d.bitrateKbps) : "Variable bitrate"}`;
}

export interface StreamSessionCardProps {
  session: StreamSession;
  /** Admin actions. Omit for read-only views. */
  onStop?: ((id: string) => void) | undefined;
  /** Pauses a playing stream. */
  onPause?: ((id: string) => void) | undefined;
  onShowSignalPath?: ((id: string) => void) | undefined;
  /** Opens the playback timeline of an app that shares one. */
  onShowTimeline?: ((id: string) => void) | undefined;
}

/** One active stream: who, where, what is playing, and exactly what the server sends. */
export function StreamSessionCard({
  session: s,
  onStop,
  onPause,
  onShowSignalPath,
  onShowTimeline,
}: StreamSessionCardProps) {
  const timeline = s.traceId ? onShowTimeline : undefined;
  const pct = s.track.durationSec ? (s.positionSec / s.track.durationSec) * 100 : 0;
  return (
    <Glass as="article" className="ta-session" aria-label={`${s.user} on ${s.client.device}`}>
      <header className="ta-session__who">
        <span className="ta-session__user">{s.user}</span>
        <span className="ta-secondary">
          {s.client.app} · {s.client.device}
        </span>
        <span className="ta-session__network ta-data ta-tertiary">
          {s.network === "local" ? (
            <Home size={13} aria-hidden="true" />
          ) : (
            <Globe size={13} aria-hidden="true" />
          )}
          {s.network === "local" ? "Home network" : "Remote"}
          {s.address && ` · ${s.address}`}
        </span>
      </header>
      <div className="ta-session__track">
        <Artwork
          src={s.track.artUrl}
          seed={`${s.track.artist} — ${s.track.album}`}
          alt=""
          size={52}
        />
        <div className="ta-session__titles">
          <span className="ta-session__title">{s.track.title}</span>
          <span className="ta-secondary">
            {s.track.artist} · {s.track.album}
          </span>
          <span className="ta-session__progress" aria-hidden="true">
            <span style={{ width: `${pct}%` }} />
          </span>
          <span className="ta-data ta-secondary ta-session__time">
            {s.state === "paused" ? (
              <Pause size={12} aria-label="Paused" />
            ) : (
              <span role="img" aria-label="Playing" className="ta-session__level">
                <LevelMeter />
              </span>
            )}{" "}
            {formatDuration(s.positionSec)} / {formatDuration(s.track.durationSec)}
          </span>
        </div>
      </div>
      <dl className="ta-session__facts">
        <div>
          <dt className="ta-label">Sending</dt>
          <dd className="ta-data">{describeDelivery(s)}</dd>
          {s.delivery.kind === "transcoded" && (
            <dd className="ta-secondary">{s.delivery.reason}</dd>
          )}
        </div>
        <div>
          <dt className="ta-label">Transport</dt>
          <dd>
            <StatusBadge status={s.transport} />
          </dd>
        </div>
        <div>
          <dt className="ta-label">Plays on</dt>
          <dd className="ta-session__output">
            {s.castTo ? (
              <>
                <Cast size={14} aria-hidden="true" /> {s.castTo}{" "}
                <span className="ta-tertiary">(hosted by this server)</span>
              </>
            ) : (
              (s.output ?? <span className="ta-tertiary">not reported by the app</span>)
            )}
          </dd>
        </div>
      </dl>
      {(onStop ?? onPause ?? onShowSignalPath ?? timeline) && (
        <footer className="ta-session__actions">
          {onShowSignalPath && (
            <Button size="sm" variant="ghost" onClick={() => onShowSignalPath(s.id)}>
              Signal path
            </Button>
          )}
          {timeline && (
            <Button size="sm" variant="ghost" onClick={() => timeline(s.id)}>
              Timeline
            </Button>
          )}
          {onPause && s.state === "playing" && (
            <Button
              size="sm"
              variant="ghost"
              icon={<Pause size={14} />}
              onClick={() => onPause(s.id)}
            >
              Pause
            </Button>
          )}
          {onStop && (
            <Button
              size="sm"
              variant="glass"
              icon={<Square size={14} />}
              onClick={() => onStop(s.id)}
            >
              Stop stream
            </Button>
          )}
        </footer>
      )}
    </Glass>
  );
}

export interface NowStreamingProps {
  sessions: StreamSession[];
  onStop?: (id: string) => void;
  onPause?: (id: string) => void;
  onShowSignalPath?: (id: string) => void;
  onShowTimeline?: (id: string) => void;
}

/** Server: every active stream, with a summary of total bandwidth. */
export function NowStreaming({
  sessions,
  onStop,
  onPause,
  onShowSignalPath,
  onShowTimeline,
}: NowStreamingProps) {
  const total = sessions.reduce(
    (sum, s) => sum + (s.state === "playing" ? s.delivery.bitrateKbps : 0),
    0,
  );
  const transcoded = sessions.filter((s) => s.delivery.kind === "transcoded").length;
  if (sessions.length === 0) {
    return (
      <div className="ta-empty">
        <h2 className="ta-title">Nobody is listening right now</h2>
        <p className="ta-secondary">
          Streams appear here as soon as an app or cast device starts playing.
        </p>
      </div>
    );
  }
  return (
    <div className="ta-streaming">
      <p className="ta-streaming__summary ta-data ta-secondary" aria-live="polite">
        {sessions.length} {sessions.length === 1 ? "stream" : "streams"} · {transcoded} transcoded ·{" "}
        {mbps(total)} out
      </p>
      <div className="ta-streaming__grid">
        {sessions.map((s) => (
          <StreamSessionCard
            key={s.id}
            session={s}
            onStop={onStop}
            onPause={onPause}
            onShowSignalPath={onShowSignalPath}
            onShowTimeline={onShowTimeline}
          />
        ))}
      </div>
    </div>
  );
}
