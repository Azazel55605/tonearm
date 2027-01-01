import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { TrackList } from "@tonearm/design";
import type { Track } from "../client";

// All player rows have one title line, one artist line and no expansion.
// Measure the actual row instead of tying the scroll calculation to a theme.
const BUFFER = 8;
const WINDOW_AFTER = 60;

export function TrackWindow({
  label,
  tracks,
  children,
}: {
  label: string;
  tracks: readonly Track[];
  children: (track: Track, index: number) => ReactNode;
}) {
  const list = useRef<HTMLOListElement>(null);
  const [range, setRange] = useState({ start: 0, end: WINDOW_AFTER, height: 0 });
  const [focus, setFocus] = useState(0);
  const count = tracks.length;
  const windowed = count > WINDOW_AFTER;

  useLayoutEffect(() => {
    const el = list.current;
    if (!el || !windowed) return;
    const pane = el.closest<HTMLElement>(".player-pane__scroll");
    const scroll = pane ?? window;
    function remember(event: FocusEvent) {
      const row = event.target instanceof Element && event.target.closest("[aria-posinset]");
      if (row) setFocus(Number(row.getAttribute("aria-posinset")) - 1);
    }
    const measure = () => {
      const height = el.firstElementChild?.getBoundingClientRect().height;
      if (!height) return;
      const top = (pane?.getBoundingClientRect().top ?? 0) - el.getBoundingClientRect().top;
      const bottom = top + (pane?.clientHeight ?? window.innerHeight);
      // Move by several rows at a time, keeping a buffer in both directions.
      const start = Math.max(0, Math.floor(top / height / BUFFER) * BUFFER - BUFFER);
      const end = Math.ceil(bottom / height / BUFFER) * BUFFER + BUFFER;
      setRange((r) =>
        r.start === start && r.end === end && r.height === height ? r : { start, end, height },
      );
    };
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    if (el.firstElementChild) observer?.observe(el.firstElementChild);
    if (el.parentElement) observer?.observe(el.parentElement);
    if (pane) observer?.observe(pane);
    window.addEventListener("resize", measure);
    scroll.addEventListener("scroll", measure, { passive: true });
    el.addEventListener("focusin", remember);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", measure);
      scroll.removeEventListener("scroll", measure);
      el.removeEventListener("focusin", remember);
    };
  }, [windowed, tracks]);

  const visible: ReactNode[] = [];
  if (windowed) {
    // Keep both tab entry points, the focused button (including a menu
    // opener) and its neighbours mounted even during a scrollbar jump.
    const indexes = new Set([0, count - 1, focus - 1, focus, focus + 1]);
    for (let i = range.start; i < Math.min(count, range.end); i++) indexes.add(i);
    let next = 0;
    for (const index of [...indexes].sort((a, b) => a - b)) {
      const track = tracks[index];
      if (!track) continue;
      if (index > next)
        visible.push(
          <li
            key={`space-${next}`}
            aria-hidden="true"
            style={{ height: (index - next) * range.height }}
          />,
        );
      visible.push(children(track, index));
      next = index + 1;
    }
  }
  return (
    <TrackList ref={list} label={label} className="player-tracks">
      {windowed ? visible : tracks.map(children)}
    </TrackList>
  );
}
