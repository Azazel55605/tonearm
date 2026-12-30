/** A scheduled station's shared programme: the clock, what's on, what's next and what was on. */
import { useEffect, useState } from "react";
import { Artwork, Button, LiveBar, formatDuration } from "@tonearm/design";
import { errorText, trackArt } from "./bridge";
import { broadcasts, type BroadcastLive, type BroadcastTrack } from "./broadcasts";
import { tunerStore } from "./tunerStore";

export interface LiveView {
  live: BroadcastLive | null;
  /** `performance.now()` when `live` arrived; positions count on from here. */
  at: number;
  error: string | null;
  refresh: () => void;
}

/** Longest wait between reads: requests and edits show up without a track change. */
const SLOWEST_MS = 30_000;
const RETRY_MS = 10_000;

/** When to read again: just after the current track, or the next programme when off air. */
export function nextRead(live: BroadcastLive) {
  const boundary = live.queue[0]?.endMs ?? live.nextProgrammeMs;
  const left = boundary ? boundary - live.serverTimeMs + 500 : SLOWEST_MS;
  return Math.min(SLOWEST_MS, Math.max(1000, left));
}

/** Reads a station's programme while it's on screen. The audio never depends on this. */
export function useLive(id: string | null, load = broadcasts.live): LiveView {
  const [state, setState] = useState<{
    id: string | null;
    live: BroadcastLive | null;
    at: number;
    error: string | null;
  }>({ id: null, live: null, at: 0, error: null });
  const [round, setRound] = useState(0);
  useEffect(() => {
    if (!id) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let busy = false;
    const read = () => {
      clearTimeout(timer);
      if (busy || document.hidden) return;
      busy = true;
      load(id).then(
        (live) => {
          if (!active) return;
          busy = false;
          setState({ id, live, at: performance.now(), error: null });
          tunerStore.know([live.station]);
          timer = setTimeout(read, nextRead(live));
        },
        (e: unknown) => {
          if (!active) return;
          busy = false;
          setState((s) => ({
            id,
            live: s.id === id ? s.live : null,
            at: s.at,
            error: errorText(e),
          }));
          timer = setTimeout(read, RETRY_MS);
        },
      );
    };
    read();
    document.addEventListener("visibilitychange", read);
    return () => {
      active = false;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", read);
    };
  }, [id, load, round]);
  const own = state.id === id;
  return {
    live: own ? state.live : null,
    at: state.at,
    error: own ? state.error : null,
    refresh: () => setRound((r) => r + 1),
  };
}

/** Where the station is in its current track, counted on from the last read. */
export function livePosition(view: Pick<LiveView, "live" | "at">, now: number) {
  const item = view.live?.queue[0];
  if (!item || view.live?.positionMs == null) return null;
  const length = item.endMs - item.startMs;
  return { ms: Math.min(length, Math.max(0, view.live.positionMs + now - view.at)), length };
}

/** The station's clock. Nobody can seek it, so it's a line and two times, not a slider. */
export function LiveProgress({ view }: { view: LiveView }) {
  const [now, setNow] = useState(() => performance.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(performance.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const position = livePosition(view, Math.max(now, view.at));
  if (!position) return null;
  const share = position.length ? position.ms / position.length : 0;
  return (
    <div className="app-live-progress">
      <span className="ta-data ta-secondary">{formatDuration(position.ms / 1000)}</span>
      <span className="ta-progress" aria-hidden="true">
        <span style={{ inlineSize: `${100 * share}%` }} />
      </span>
      <span className="ta-data ta-secondary">{formatDuration(position.length / 1000)}</span>
    </div>
  );
}

const time = (ms: number) =>
  new Date(ms).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

/** "at 14:30", with the day when it isn't today. */
export function whenText(ms: number, now = Date.now()) {
  const day = new Date(ms).toDateString();
  return day === new Date(now).toDateString()
    ? `at ${time(ms)}`
    : `on ${new Date(ms).toLocaleDateString(undefined, { weekday: "long" })} at ${time(ms)}`;
}

/** An unavailable slot has no track, or one without an ID. */
const missing = (item: BroadcastTrack) => !item.track || !item.track.id;

export function LiveTracks({ label, items }: { label: string; items: BroadcastTrack[] }) {
  return (
    <ol className="ta-queue-list" role="list" aria-label={label}>
      {items.map((item) => {
        const track = missing(item) ? null : item.track;
        return (
          // Nothing to press here, but the TV remote has to reach every row to scroll.
          <li
            key={item.startMs}
            className="ta-queue-row"
            data-tv-stop
            tabIndex={-1}
            data-unplayable={track ? undefined : ""}
          >
            <div className="ta-queue-row__main">
              <Artwork
                src={track ? trackArt(track, 96) : undefined}
                seed={track ? `${track.artist.name} — ${track.album.name}` : "Unavailable"}
                alt=""
                size={40}
              />
              <span className="ta-queue-row__text">
                <span className="ta-queue-row__title">{track?.title ?? "Unavailable track"}</span>
                <span className="ta-secondary">
                  {[track?.artist.name, item.requested && "Requested"].filter(Boolean).join(" · ")}
                </span>
              </span>
              <span className="ta-data ta-secondary">{time(item.startMs)}</span>
            </div>
          </li>
        );
      })}
    </ol>
  );
}

/** Programme, up next and recent tracks: the same for everyone who listens. */
export function LiveSchedule({ live }: { live: BroadcastLive }) {
  const upcoming = live.queue.slice(1);
  return (
    <>
      <section className="ta-queue__section" aria-labelledby={`live-next-${live.station.id}`}>
        <h3 id={`live-next-${live.station.id}`} className="ta-label">
          Up next
        </h3>
        {upcoming.length ? (
          <LiveTracks label="Up next" items={upcoming} />
        ) : (
          <p className="ta-secondary">Nothing scheduled right now.</p>
        )}
        {live.nextProgrammeMs !== null && (
          <p className="ta-secondary">The programme changes {whenText(live.nextProgrammeMs)}.</p>
        )}
      </section>
      {live.recent.length > 0 && (
        <section className="ta-queue__section" aria-labelledby={`live-recent-${live.station.id}`}>
          <h3 id={`live-recent-${live.station.id}`} className="ta-label">
            Recently played
          </h3>
          <LiveTracks label="Recently played" items={live.recent} />
        </section>
      )}
    </>
  );
}

/** The Queue tab while following a station. It can't be edited, so nothing offers to. */
export function LiveQueue({
  id,
  name,
  onLeave,
  onOpen,
}: {
  id: string;
  name: string;
  onLeave: () => void;
  onOpen: () => void;
}) {
  const view = useLive(id);
  const programme = view.live?.queue[0]?.programme;
  return (
    <div className="ta-queue app-live-queue">
      <div className="ta-queue__summary">
        <LiveBar detail={programme ? `${name} · ${programme}` : name} />
        <div className="ta-queue__actions">
          <Button size="sm" variant="ghost" onClick={onOpen}>
            Open station
          </Button>
          <Button size="sm" aria-label={`Leave ${name}`} onClick={onLeave}>
            Leave
          </Button>
        </div>
      </div>
      <p className="ta-secondary">
        Everyone hears the same programme. Leave the station to choose your own music.
      </p>
      {view.error && (
        <p className="app-error" role="alert">
          {view.error}
        </p>
      )}
      {view.live && <LiveSchedule live={view.live} />}
    </div>
  );
}
