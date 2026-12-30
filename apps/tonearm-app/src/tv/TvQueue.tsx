import { useEffect, useRef, useState } from "react";
import { Dialog, LiveBar } from "@tonearm/design";
import { errorText, type Track } from "../bridge";
import { LiveSchedule, useLive } from "../live";
import { leaveLive, useTuner, type TunedStation } from "../tunerStore";
import { useTv } from "./context";
import { tvId } from "./nav";
import { TRACK_ROW_HEIGHT, TvError, TvTrackRow, useTvWindow } from "./parts";
import { tvPlayer, type TvQueuePage } from "./player";
import { TvQueueSessions } from "./TvQueueSessions";
import { TvRadioControls } from "./TvRadio";

const PAGE = 32;

/** The programme of a followed station, which nobody can edit. */
function TvLiveQueue({ station }: { station: TunedStation }) {
  const { say } = useTv();
  const { live, error } = useLive(station.id);
  return (
    <div className="tv-page tv-queue">
      <header className="tv-page__header">
        <h1 className="tv-page__title">Queue</h1>
        <LiveBar detail={station.name} />
        <button
          type="button"
          id="tv-queue-leave"
          className="tv-pill"
          data-tv-default
          onClick={() => void leaveLive(say)}
        >
          Leave {station.name}
        </button>
      </header>
      {error && <TvError message={error} />}
      <div className="tv-scroll ta-queue">{live && <LiveSchedule live={live} />}</div>
    </div>
  );
}

export function TvQueue() {
  const { station } = useTuner();
  return station ? <TvLiveQueue key={station.id} station={station} /> : <TvOwnQueue />;
}

/**
 * The TV's queue around the current track. Rows are keyed by absolute position,
 * so the same track twice stays two rows. Pages from an older revision are dropped.
 */
function TvOwnQueue() {
  const { playback, say } = useTv();
  const revision = playback?.revision ?? -1;
  const total = playback?.total ?? 0;
  const index = playback?.index ?? 0;
  const [loaded, setLoaded] = useState(() => ({ revision, pages: new Map<number, TvQueuePage>() }));
  // A new revision means the queue changed: earlier pages no longer apply.
  const pages = loaded.revision === revision ? loaded.pages : new Map<number, TvQueuePage>();
  const requestedFor = useRef(revision);
  const [error, setError] = useState<string | null>(null);
  const [chosen, setChosen] = useState<{ at: number; track: Track } | null>(null);
  const requested = useRef(new Set<number>());
  const scroller = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const visible = useTvWindow(scroller, list, TRACK_ROW_HEIGHT, total, 4);
  const centred = useRef(false);

  // Open at the current track, a few rows below the top.
  useEffect(() => {
    const el = scroller.current;
    if (!el || centred.current || !total) return;
    centred.current = true;
    el.scrollTop = Math.max(0, index - 2) * TRACK_ROW_HEIGHT;
  }, [index, total]);

  useEffect(() => {
    if (!total) return;
    if (requestedFor.current !== revision) {
      requestedFor.current = revision;
      requested.current.clear();
    }
    for (let block = Math.floor(visible.first / PAGE); block * PAGE < visible.last; block++) {
      if (requested.current.has(block)) continue;
      requested.current.add(block);
      tvPlayer.queue(block * PAGE, PAGE).then(
        (page) => {
          if (page.revision !== revision) return;
          setLoaded((l) => ({
            revision,
            pages: new Map(l.revision === revision ? l.pages : []).set(block, page),
          }));
        },
        (e: unknown) => {
          requested.current.delete(block);
          setError(errorText(e));
        },
      );
    }
  }, [revision, total, visible.first, visible.last]);

  // Put the cursor on the current track once its row has loaded.
  const focused = useRef(false);
  useEffect(() => {
    if (focused.current) return;
    const row = document.getElementById(tvId("queue", index));
    if (!row) return;
    focused.current = true;
    row.focus({ preventScroll: true });
  }, [loaded, index]);

  const edit = (action: Promise<unknown>, done?: string) => {
    setChosen(null);
    action.then(
      () => done && say(done),
      (e: unknown) => say(errorText(e)),
    );
  };

  if (!playback) return null;

  const rows = [];
  for (let at = visible.first; at < visible.last; at++) {
    const page = pages.get(Math.floor(at / PAGE));
    const track = page?.items[at - page.offset];
    const style = { transform: `translateY(${at * TRACK_ROW_HEIGHT}px)` };
    rows.push(
      <div key={at} className="tv-list__row" style={style}>
        {track ? (
          <TvTrackRow
            id={tvId("queue", at)}
            track={track}
            cover
            number={at + 1}
            current={at === index}
            onPlay={() => edit(tvPlayer.edit("jump", at))}
            onMore={() => setChosen({ at, track })}
          />
        ) : (
          <div className="tv-list__row--loading" />
        )}
      </div>,
    );
  }

  return (
    <div className="tv-page tv-queue">
      <header className="tv-page__header">
        <h1 className="tv-page__title">Queue</h1>
        {total > 0 && (
          <>
            <p className="tv-hint">
              {index + 1} of {total}
            </p>
            <button
              type="button"
              className="tv-pill"
              disabled={index + 1 >= total}
              onClick={() => edit(tvPlayer.edit("clearUpcoming"), "Cleared upcoming tracks")}
            >
              Clear upcoming
            </button>
          </>
        )}
        <TvQueueSessions />
        {total > 0 && <TvRadioControls />}
      </header>
      {!total && (
        <p className="tv-empty">The queue is empty. Choose an album or playlist to play.</p>
      )}
      {error && <TvError message={error} />}
      <div className="tv-scroll tv-queue__rows" ref={scroller}>
        <div
          ref={list}
          className="tv-list"
          style={{ blockSize: total * TRACK_ROW_HEIGHT }}
          role="list"
        >
          {rows}
        </div>
      </div>
      <Dialog open={!!chosen} onClose={() => setChosen(null)} title={chosen?.track.title ?? ""}>
        {chosen && (
          <div className="tv-menu__actions">
            <button
              type="button"
              className="tv-menu__item"
              data-tv-default
              onClick={() => edit(tvPlayer.edit("jump", chosen.at))}
            >
              Play now
            </button>
            {chosen.at > index + 1 && (
              <button
                type="button"
                className="tv-menu__item"
                onClick={() => edit(tvPlayer.edit("move", chosen.at, index + 1), "Playing next")}
              >
                Play next
              </button>
            )}
            {chosen.at !== index && (
              <button
                type="button"
                className="tv-menu__item"
                onClick={() => edit(tvPlayer.edit("remove", chosen.at), "Removed from the queue")}
              >
                Remove from queue
              </button>
            )}
          </div>
        )}
      </Dialog>
    </div>
  );
}
