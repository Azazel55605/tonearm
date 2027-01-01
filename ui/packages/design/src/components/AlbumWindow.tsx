import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { AlbumGrid } from "./Library";

/** Up to this many cards are simply all there. */
const WINDOW_AFTER = 60;
/** What shows before the first measurement, and where nothing can be measured. */
const UNMEASURED = 120;
/** The window moves this many rows at a time, so most scrolling changes nothing. */
const STEP = 2;

interface Measured {
  columns: number;
  /** Height of a row with the gap below it. */
  stride: number;
  gap: number;
  /** First row mounted, and the row after the last. */
  start: number;
  end: number;
}

/** Where a card is among all of them, for `AlbumCard`. */
export interface CardPosition {
  index: number;
  total: number;
}

const scrollerOf = (el: HTMLElement) => {
  for (let e = el.parentElement; e; e = e.parentElement)
    if (/auto|scroll/.test(getComputedStyle(e).overflowY)) return e;
  return null;
};

/**
 * An `AlbumGrid` for thousands of cards: only the rows within about a screen of what's visible
 * are mounted, and empty space of the same height stands in for the others. With all of them
 * mounted every further page froze the app longer, over a second at 3,000 albums in WebKitGTK.
 * All cards must be equally tall, and each must be given its `position`.
 */
export function AlbumWindow<T>({
  items,
  label,
  arrive,
  children,
}: {
  items: readonly T[];
  label: string;
  arrive?: string | undefined;
  children: (item: T, position: CardPosition) => ReactNode;
}) {
  const list = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<Measured | null>(null);
  const [focus, setFocus] = useState(0);
  const total = items.length;
  const windowed = total > WINDOW_AFTER;

  useLayoutEffect(() => {
    const grid = list.current;
    if (!windowed || !grid) return;
    let scroller = scrollerOf(grid);
    const measure = () => {
      const card = grid.firstElementChild?.getBoundingClientRect().height;
      const view = scroller?.clientHeight ?? window.innerHeight;
      // Hidden, e.g. under an open album: keep what's there for the way back.
      if (!card || !view) return;
      const style = getComputedStyle(grid);
      const columns = style.gridTemplateColumns.split(" ").length;
      const gap = parseFloat(style.rowGap) || 0;
      const stride = card + gap;
      const top = (scroller?.getBoundingClientRect().top ?? 0) - grid.getBoundingClientRect().top;
      const start = Math.max(0, Math.floor((top - view) / stride / STEP) * STEP);
      const end = Math.max(0, Math.ceil((top + 2 * view) / stride / STEP) * STEP);
      setAt((m) =>
        m?.columns === columns &&
        m.stride === stride &&
        m.gap === gap &&
        m.start === start &&
        m.end === end
          ? m
          : { columns, stride, gap, start, end },
      );
    };
    const resized = () => {
      scroller = scrollerOf(grid);
      measure();
    };
    // Scroll events don't bubble, and which ancestor scrolls can change with the layout.
    const scrolled = (e: Event) => {
      if (e.target instanceof Node && e.target.contains(grid)) measure();
    };
    const focused = (e: FocusEvent) => {
      const card = e.target instanceof Element && e.target.closest("[aria-posinset]");
      if (card) setFocus(Number(card.getAttribute("aria-posinset")) - 1);
    };
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(resized);
    observer?.observe(grid);
    if (scroller) observer?.observe(scroller);
    document.addEventListener("scroll", scrolled, { capture: true, passive: true });
    grid.addEventListener("focusin", focused);
    return () => {
      observer?.disconnect();
      document.removeEventListener("scroll", scrolled, { capture: true });
      grid.removeEventListener("focusin", focused);
    };
  }, [windowed]);

  const shown: ReactNode[] = [];
  const add = (from: number, to: number) => {
    for (let index = from; index < Math.min(to, total); index++) {
      const item = items[index];
      if (item !== undefined) shown.push(children(item, { index, total }));
    }
  };
  if (!windowed) add(0, total);
  else if (!at) add(0, UNMEASURED);
  else {
    const rows = Math.ceil(total / at.columns);
    const focusRow = Math.floor(focus / at.columns);
    // The first row is measured. The focused one and its neighbours stay, so the keyboard
    // and a closing menu find their place again however far the list was scrolled.
    const mounted = new Set([0, focusRow - 1, focusRow, focusRow + 1, rows - 1]);
    for (let row = at.start; row < at.end; row++) mounted.add(row);
    let next = 0;
    for (const row of [...mounted].sort((a, b) => a - b)) {
      if (row < 0 || row >= rows) continue;
      if (row > next)
        shown.push(
          <div
            key={`space-${next}`}
            aria-hidden="true"
            style={{ gridColumn: "1 / -1", height: (row - next) * at.stride - at.gap }}
          />,
        );
      add(row * at.columns, (row + 1) * at.columns);
      next = row + 1;
    }
  }
  return (
    <AlbumGrid ref={list} label={label} arrive={arrive}>
      {shown}
    </AlbumGrid>
  );
}
