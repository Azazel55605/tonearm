import type { CSSProperties } from "react";
import { X } from "lucide-react";
import { cx, formatDuration } from "../util";
import { Button, IconButton } from "./Button";

/** The shortest passage the engine repeats. */
export const MIN_LOOP_SEC = 0.1;

/** The markers on the seek bar, in seconds. Without `b`, A waits for its partner. */
export interface LoopMarkers {
  a: number;
  b: number | null;
}

export interface LoopControl {
  /** Null while nothing is marked. */
  markers: LoopMarkers | null;
  /** Marks the start at the current position. */
  onSetA: () => void;
  /** Marks the end at the current position, which starts the loop. */
  onSetB: () => void;
  onClear: () => void;
}

/** The marked passage over the waveform or rail: two flags and the range between them. */
export function LoopRange({ markers, duration }: { markers: LoopMarkers; duration: number }) {
  if (duration <= 0) return null;
  const at = (sec: number) => `${Math.max(0, Math.min(100, (100 * sec) / duration))}%`;
  const { a, b } = markers;
  return (
    <span
      className="ta-loop-range"
      data-looping={b !== null || undefined}
      style={{ "--loop-a": at(a), "--loop-b": at(b ?? a) } as CSSProperties}
      aria-hidden="true"
    >
      <span className="ta-loop-range__fill" />
      <span className="ta-loop-range__flag" data-marker="a">
        A
      </span>
      {b !== null && (
        <span className="ta-loop-range__flag" data-marker="b">
          B
        </span>
      )}
    </span>
  );
}

/** Set A, Set B and, once something is marked, Clear. */
export function LoopButtons({
  loop,
  position,
  className,
}: {
  loop: LoopControl;
  /** Seconds, to say why B can't be set yet. */
  position: number;
  className?: string | undefined;
}) {
  const { markers } = loop;
  const early = !!markers && position < markers.a + MIN_LOOP_SEC;
  const status = !markers
    ? ""
    : markers.b === null
      ? `Loop starts at ${formatDuration(markers.a)}. Set B where it ends.`
      : `Repeating ${formatDuration(markers.a)} to ${formatDuration(markers.b)}`;
  return (
    <div role="group" aria-label="Loop a passage" className={cx("ta-loop-buttons", className)}>
      <Button size="sm" variant="ghost" onClick={loop.onSetA}>
        Set A
      </Button>
      <Button
        size="sm"
        variant="ghost"
        disabled={!markers || early}
        title={
          !markers ? "Set A first" : early ? "Play past A, then set where the loop ends" : undefined
        }
        onClick={loop.onSetB}
      >
        Set B
      </Button>
      {markers && (
        <IconButton size="sm" label="Clear loop" icon={<X size={16} />} onClick={loop.onClear} />
      )}
      <span className="ta-visually-hidden" role="status">
        {status}
      </span>
    </div>
  );
}
