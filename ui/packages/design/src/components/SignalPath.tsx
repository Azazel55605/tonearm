import { useId, useState, type CSSProperties } from "react";
import {
  STAGE_KINDS,
  STAGE_LABEL,
  STATUS_LABEL,
  formatAudio,
  overallStatus,
  propertyLabel,
  type SignalPath,
  type Stage,
  type StageProperty,
} from "../types/signalPath";
import { cx } from "../util";
import { StatusBadge } from "./Status";

/** One sentence describing the path, used as the panel headline and the trace's accessible name. */
export function describeSignalPath(path: SignalPath): string {
  const overall = overallStatus(path);
  if (path.stages.length === 0) return "No signal path yet";
  if (overall === "bitPerfect") return "Bit-perfect from source to output";
  const worst = path.stages.find((s) => s.status === overall);
  return worst ? `${STAGE_LABEL[worst.kind]}: ${worst.summary}` : STATUS_LABEL[overall];
}

export interface SignalTraceProps {
  path: SignalPath;
  className?: string;
  /** What is playing. When it changes, light runs once along the path. */
  run?: string | number | undefined;
}

/** How long each stage stays lit, in steps: those that change the sound hold the light. */
const holdOf = (status: Stage["status"] | undefined) =>
  status === undefined ? 1 : status === "bitPerfect" ? 2 : 6;

/**
 * The compact trace: one line from source to output, coloured stage by stage.
 * Absent stages are drawn as a quiet gap so the five positions never move.
 */
export function SignalTrace({ path, className, run }: SignalTraceProps) {
  const byKind = new Map(path.stages.map((s) => [s.kind, s]));
  // Remember the previous path so a stage whose status changes can pulse once.
  const [prev, setPrev] = useState(path);
  const [changed, setChanged] = useState<ReadonlySet<string>>(new Set());
  if (prev !== path) {
    const before = new Map(prev.stages.map((s) => [s.kind, s.status]));
    setChanged(
      new Set(path.stages.filter((s) => before.get(s.kind) !== s.status).map((s) => s.kind)),
    );
    setPrev(path);
  }
  const [lastRun, setLastRun] = useState(run);
  const [sweep, setSweep] = useState(0);
  if (lastRun !== run) {
    setLastRun(run);
    setSweep(run === undefined ? 0 : sweep + 1);
  }
  const waits: number[] = [];
  STAGE_KINDS.reduce((wait, kind) => {
    waits.push(wait);
    return wait + holdOf(byKind.get(kind)?.status) / 2;
  }, 0);
  const description = describeSignalPath(path);
  return (
    <span
      className={cx("ta-trace", className)}
      role="img"
      aria-label={`Signal path, ${STATUS_LABEL[overallStatus(path)]}. ${description}.`}
    >
      {STAGE_KINDS.map((kind, i) => {
        const stage = byKind.get(kind);
        return (
          <span
            // Remount on a status or track change so the animation replays.
            key={`${kind}-${stage?.status ?? "absent"}-${sweep}`}
            className="ta-trace__segment"
            data-status={stage?.status ?? "absent"}
            data-changed={changed.has(kind) || undefined}
            data-sweep={sweep > 0 || undefined}
            style={
              sweep > 0
                ? ({ "--_wait": waits[i], "--_hold": holdOf(stage?.status) } as CSSProperties)
                : undefined
            }
          />
        );
      })}
    </span>
  );
}

function PropertyRow({ p }: { p: StageProperty }) {
  const mismatch = p.configured !== null && p.reported !== null && p.configured !== p.reported;
  return (
    <tr data-mismatch={mismatch || undefined}>
      <th scope="row">{propertyLabel(p.key)}</th>
      <td>{p.configured ?? "—"}</td>
      <td>{p.reported ?? <span className="ta-tertiary">not reported</span>}</td>
    </tr>
  );
}

function StageRow({ stage }: { stage: Stage }) {
  const from = stage.input && formatAudio(stage.input);
  const to = stage.output && formatAudio(stage.output);
  return (
    <li className="ta-signal-stage" data-status={stage.status}>
      <span className="ta-signal-stage__node" aria-hidden="true" />
      <div className="ta-signal-stage__head">
        <span className="ta-label">{STAGE_LABEL[stage.kind]}</span>
        <StatusBadge status={stage.status} />
      </div>
      <p className="ta-signal-stage__summary">{stage.summary}</p>
      {(from ?? to) && (
        <p className="ta-data ta-secondary">
          {from && to && from !== to ? (
            <>
              {from}
              <span className="ta-arrow" aria-hidden="true">
                {" → "}
              </span>
              <span className="ta-visually-hidden"> to </span>
              {to}
            </>
          ) : (
            (to ?? from)
          )}
        </p>
      )}
      {stage.properties.length > 0 && (
        <table className="ta-signal-props">
          <thead>
            <tr>
              <th scope="col">
                <span className="ta-visually-hidden">Property</span>
              </th>
              <th scope="col">Configured</th>
              <th scope="col">Reported</th>
            </tr>
          </thead>
          <tbody>
            {stage.properties.map((p) => (
              <PropertyRow key={p.key} p={p} />
            ))}
          </tbody>
        </table>
      )}
      {stage.notes.map((n) => (
        <p key={n} className="ta-signal-stage__note">
          {n}
        </p>
      ))}
    </li>
  );
}

export interface SignalPathPanelProps {
  path: SignalPath;
  className?: string;
  /** Hide the "Signal path" eyebrow when the container already says it (e.g. a sheet title). */
  hideLabel?: boolean;
}

/** The full Signal Path: every stage, configured vs reported values, and plain-language notes. */
export function SignalPathPanel({ path, className, hideLabel = false }: SignalPathPanelProps) {
  const titleId = useId();
  const overall = overallStatus(path);
  const stages = [...path.stages].sort(
    (a, b) => STAGE_KINDS.indexOf(a.kind) - STAGE_KINDS.indexOf(b.kind),
  );
  return (
    <section className={cx("ta-signal-panel", className)} aria-labelledby={titleId}>
      <header className="ta-signal-panel__header">
        {!hideLabel && <span className="ta-label">Signal path</span>}
        <h2 id={titleId} className="ta-title">
          {describeSignalPath(path)}
        </h2>
        <StatusBadge status={overall} />
      </header>
      <ol className="ta-signal-stages" role="list">
        {stages.map((s) => (
          <StageRow key={s.kind} stage={s} />
        ))}
      </ol>
    </section>
  );
}
