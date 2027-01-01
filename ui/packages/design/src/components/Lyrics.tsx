import { useEffect, useRef } from "react";
import { MicVocal } from "lucide-react";
import type { Lyrics } from "../types/player";
import { cx } from "../util";
import { EmptyState } from "./EmptyState";

export interface LyricsViewProps {
  lyrics: Lyrics | null;
  positionMs: number;
  /** Seeks to a synced line. */
  onSeek?: (ms: number) => void;
  className?: string;
  /** Nothing is playing, which isn't the same as a track without lyrics. */
  idle?: boolean | undefined;
}

/** Index of the line being sung, or -1 before the first line. */
export function activeLine(lyrics: Lyrics, positionMs: number): number {
  let active = -1;
  lyrics.lines.forEach((l, i) => {
    if (l.timeMs !== null && l.timeMs <= positionMs) active = i;
  });
  return active;
}

const prefersReducedMotion = () =>
  typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

/**
 * Synced lyrics follow playback: the current line glides to the centre and
 * brightens, and selecting a line seeks to it. Scrolling by hand pauses the
 * follow for a few seconds. Unsynced lyrics are shown as plain text.
 */
export function LyricsView({
  lyrics,
  positionMs,
  onSeek,
  className,
  idle = false,
}: LyricsViewProps) {
  const ref = useRef<HTMLDivElement>(null);
  const manualUntil = useRef(0);
  const synced =
    !!lyrics && lyrics.lines.length > 0 && lyrics.lines.every((l) => l.timeMs !== null);
  const active = synced && lyrics ? activeLine(lyrics, positionMs) : -1;

  useEffect(() => {
    const box = ref.current;
    if (!box || active < 0 || Date.now() < manualUntil.current) return;
    const line = box.querySelectorAll<HTMLElement>("[data-line]")[active];
    if (!line) return;
    box.scrollTo?.({
      top: line.offsetTop - box.clientHeight / 2 + line.offsetHeight / 2,
      behavior: prefersReducedMotion() ? "auto" : "smooth",
    });
  }, [active]);

  if (idle)
    return (
      <EmptyState
        icon={<MicVocal size={24} />}
        title="Nothing playing"
        body="Lyrics show up here once a track plays."
      />
    );
  if (!lyrics || lyrics.lines.length === 0) {
    return (
      <div className={cx("ta-lyrics ta-lyrics--empty", className)}>
        <p className="ta-title">No lyrics for this track</p>
        <p className="ta-secondary">
          Add a .lrc file with the same name next to the music file, or embed lyrics in its tags.
        </p>
      </div>
    );
  }

  const pauseFollow = () => {
    manualUntil.current = Date.now() + 4000;
  };

  return (
    <div
      ref={ref}
      className={cx("ta-lyrics", className)}
      data-synced={synced || undefined}
      onWheel={pauseFollow}
      onTouchMove={pauseFollow}
    >
      {lyrics.lines.map((line, i) => {
        const state = !synced
          ? undefined
          : i === active
            ? "current"
            : i < active
              ? "past"
              : "future";
        const text = line.text || "♪";
        return synced && line.timeMs !== null ? (
          <button
            key={i}
            type="button"
            data-line=""
            data-state={state}
            aria-current={state === "current" ? "true" : undefined}
            className="ta-lyrics__line"
            onClick={() => line.timeMs !== null && onSeek?.(line.timeMs)}
          >
            {text}
          </button>
        ) : (
          <p key={i} data-line="" className="ta-lyrics__line">
            {text}
          </p>
        );
      })}
      <p className="ta-lyrics__source ta-data ta-tertiary">{lyrics.source}</p>
    </div>
  );
}
