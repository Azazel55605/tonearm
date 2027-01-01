/** A playback trace as measurements over time, the events between them, and a report to share. */
import {
  memo,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent,
  type ReactNode,
} from "react";
import { Flag } from "lucide-react";
import {
  timelineEvents,
  timelineLanes,
  type PlaybackSample,
  type TimelineEvent,
  type TimelineLane,
} from "../timeline";
import { Button } from "./Button";
import { Dialog } from "./Dialog";

/** Pauses take no more room than this, so a long evening still fits. */
const GAP_MS = 8000;
const PX_PER_MS = 0.006;
const EDGE = 8;
const LANE_HEIGHT = 48;
const PAD = 6;
const FIRST_EVENTS = 40;

const time = (ms: number) =>
  new Date(ms).toLocaleTimeString(undefined, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });

/** Where each moment sits, with long silences shortened. */
function timeAxis(samples: readonly PlaybackSample[]) {
  const times = [...new Set(samples.map((s) => s.atMs))].sort((a, b) => a - b);
  let end = EDGE;
  const xs = times.map((t, i) => {
    end += Math.min(GAP_MS, t - (times[i - 1] ?? t)) * PX_PER_MS;
    return end;
  });
  /** The last known moment at or before a value of an ordered list. */
  const find = (list: number[], value: number) => {
    let lo = 0;
    let hi = list.length - 1;
    while (lo < hi) {
      const mid = Math.ceil((lo + hi) / 2);
      if ((list[mid] ?? 0) <= value) lo = mid;
      else hi = mid - 1;
    }
    return lo;
  };
  return {
    width: (xs.at(-1) ?? 0) + EDGE,
    x: (atMs: number) => xs[find(times, atMs)] ?? EDGE,
    at: (x: number) => times[find(xs, x)],
  };
}
type Axis = ReturnType<typeof timeAxis>;

/** One measurement on its own scale. The line breaks where nothing was reported. */
const Lane = memo(function Lane({ lane, axis }: { lane: TimelineLane; axis: Axis }) {
  const values = lane.points.map((p) => p.value);
  const low = Math.min(0, ...values);
  const high = Math.max(low + 1, ...values);
  const y = (v: number) => LANE_HEIGHT - PAD - ((v - low) / (high - low)) * (LANE_HEIGHT - 2 * PAD);
  let path = "";
  const alone: { x: number; y: number }[] = [];
  lane.points.forEach((p, i) => {
    const before = lane.points[i - 1];
    const after = lane.points[i + 1];
    const joined = before && p.atMs - before.atMs < GAP_MS;
    const at = { x: axis.x(p.atMs), y: y(p.value) };
    path += `${joined ? "L" : "M"}${at.x.toFixed(1)} ${at.y.toFixed(1)}`;
    if (!joined && !(after && after.atMs - p.atMs < GAP_MS)) alone.push(at);
  });
  return (
    <svg className="ta-timeline__lane" width={axis.width} height={LANE_HEIGHT} aria-hidden="true">
      <line className="ta-timeline__zero" x1={0} x2={axis.width} y1={y(0)} y2={y(0)} />
      <path d={path} />
      {alone.map((p) => (
        <circle key={p.x} cx={p.x} cy={p.y} r={2} />
      ))}
    </svg>
  );
});

/** The value a lane had at a moment, or nothing if it wasn't measured around then. */
function valueAt(lane: TimelineLane, atMs: number) {
  const point = lane.points.findLast((p) => p.atMs <= atMs);
  return point && atMs - point.atMs < GAP_MS ? lane.format(point.value) : "—";
}

export interface PlaybackTimelineProps {
  samples: readonly PlaybackSample[];
  onMark: () => void;
  /** Prepares a report of everything, or of 30 seconds either side of one event. */
  onPreview: (around?: number) => void;
  busy?: boolean;
  /** Shown before anything was recorded. */
  empty: ReactNode;
}

/** Mark a glitch, look at what happened around it, and prepare a report. */
export function PlaybackTimeline({
  samples,
  onMark,
  onPreview,
  busy = false,
  empty,
}: PlaybackTimelineProps) {
  const heading = useId();
  const axis = useMemo(() => timeAxis(samples), [samples]);
  const lanes = useMemo(() => timelineLanes(samples), [samples]);
  const events = useMemo(() => timelineEvents(samples), [samples]);
  const [chosen, setChosen] = useState<TimelineEvent | null>(null);
  const [hover, setHover] = useState<number | null>(null);
  const [shown, setShown] = useState(FIRST_EVENTS);
  const scroller = useRef<HTMLDivElement>(null);
  // Follow new samples until the listener scrolls back.
  const following = useRef(true);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && following.current) el.scrollLeft = el.scrollWidth;
  }, [axis.width]);

  // The trace keeps rolling, so a chosen moment can drop out of it.
  const expired = chosen !== null && (samples[0]?.seq ?? 0) > chosen.seq;
  const selected = expired ? null : chosen;
  const choose = (event: TimelineEvent) => {
    const next = selected?.seq === event.seq ? null : event;
    setChosen(next);
    const el = scroller.current;
    if (!next || !el) return;
    following.current = false;
    el.scrollLeft = axis.x(next.atMs) - el.clientWidth / 2;
  };
  const point = (e: PointerEvent<HTMLElement>) =>
    setHover(axis.at(e.clientX - e.currentTarget.getBoundingClientRect().left) ?? null);

  const moment = hover ?? selected?.atMs ?? samples.at(-1)?.atMs;
  const newest = events.slice(-shown).reverse();
  return (
    <div className="ta-timeline">
      <div className="ta-timeline__actions">
        <Button icon={<Flag size={16} />} onClick={onMark} disabled={busy}>
          Mark glitch
        </Button>
        <Button variant="ghost" onClick={() => onPreview()} disabled={busy || samples.length === 0}>
          Preview report
        </Button>
        {selected && (
          <Button variant="ghost" onClick={() => onPreview(selected.seq)} disabled={busy}>
            Preview 30 s around this event
          </Button>
        )}
      </div>
      {samples.length === 0 && <p className="ta-secondary">{empty}</p>}
      {expired && (
        <p className="ta-secondary" role="status">
          The selected event is older than what the timeline keeps.
        </p>
      )}
      {moment !== undefined && lanes.length > 0 && (
        <>
          <p className="ta-timeline__moment ta-data ta-secondary">{time(moment)}</p>
          <div className="ta-timeline__chart">
            <dl className="ta-timeline__labels">
              {lanes.map((lane) => (
                <div key={lane.id} style={{ blockSize: LANE_HEIGHT }}>
                  <dt>{lane.label}</dt>
                  <dd className="ta-data">{valueAt(lane, moment)}</dd>
                </div>
              ))}
            </dl>
            <div
              ref={scroller}
              className="ta-timeline__scroll"
              role="region"
              aria-label="Measurements over time"
              tabIndex={0}
              onScroll={(e) => {
                const el = e.currentTarget;
                following.current = el.scrollLeft + el.clientWidth >= el.scrollWidth - 4;
              }}
            >
              <div
                className="ta-timeline__plot"
                style={{ inlineSize: axis.width }}
                onPointerMove={point}
                onPointerDown={point}
                onPointerLeave={() => setHover(null)}
              >
                {lanes.map((lane) => (
                  <Lane key={lane.id} lane={lane} axis={axis} />
                ))}
                {events.map((e) => (
                  <span
                    key={e.seq}
                    className="ta-timeline__event"
                    data-mark={e.mark || undefined}
                    data-selected={e.seq === selected?.seq || undefined}
                    style={{ insetInlineStart: axis.x(e.atMs) }}
                  />
                ))}
                {hover !== null && (
                  <span
                    className="ta-timeline__cursor"
                    style={{ insetInlineStart: axis.x(hover) }}
                  />
                )}
              </div>
            </div>
          </div>
        </>
      )}
      {events.length > 0 && (
        <section className="ta-timeline__events" aria-labelledby={heading}>
          <h3 id={heading} className="ta-label">
            Events, newest first
          </h3>
          <ol role="list">
            {newest.map((e) => (
              <li key={e.seq}>
                <button
                  type="button"
                  aria-pressed={e.seq === selected?.seq}
                  onClick={() => choose(e)}
                >
                  <span className="ta-data ta-secondary">{time(e.atMs)}</span>
                  <span>{e.label}</span>
                  {e.mark && <Flag size={14} aria-hidden="true" />}
                </button>
              </li>
            ))}
          </ol>
          {events.length > shown && (
            <Button size="sm" variant="ghost" onClick={() => setShown(shown + 100)}>
              Show earlier events
            </Button>
          )}
        </section>
      )}
    </div>
  );
}

/** The exact text of a report, to read before it goes anywhere. */
export function ReportPreview({
  text,
  onClose,
  actions,
  status,
}: {
  /** Null while closed. */
  text: string | null;
  onClose: () => void;
  actions: ReactNode;
  /** What came of exporting it. */
  status?: ReactNode;
}) {
  return (
    <Dialog
      open={text !== null}
      onClose={onClose}
      title="Playback report"
      className="ta-report"
      actions={actions}
    >
      <p className="ta-secondary">
        This is the whole report: times, measurements and session IDs. It has no track titles, file
        names or account details, and nothing is uploaded.
      </p>
      <pre className="ta-report__text ta-data" role="region" aria-label="Report" tabIndex={0}>
        {text}
      </pre>
      {status && <p role="status">{status}</p>}
    </Dialog>
  );
}
