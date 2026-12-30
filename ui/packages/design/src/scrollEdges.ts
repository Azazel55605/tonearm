/** Whether the page draws its own scrollbars; see `::-webkit-scrollbar` in base.css. */
const FINE_POINTER = "(hover: hover) and (pointer: fine)";
const REDUCED = "(prefers-reduced-motion: reduce)";

interface Bar {
  top: number;
  start: boolean;
  end: boolean;
  /** The running or held animation of each property. */
  moves: Map<string, Animation>;
}

/**
 * Lets a scrollbar's thumb melt into the top or bottom of its track when the content gets there,
 * squashing a little with the speed it arrived at, and round off again when it leaves.
 *
 * Scrollbar parts can't be animated themselves. They read registered properties of the scrolling
 * element (base.css), and those can. An untouched scroller is at its top, which is where the
 * properties start.
 */
export function installScrollEdges(surface: Window = window): () => void {
  const bars = new WeakMap<Element, Bar>();

  const move = (el: Element, bar: Bar, name: string, frames: number[], easing: string) => {
    const from = Number(getComputedStyle(el).getPropertyValue(name)) || 0;
    bar.moves.get(name)?.cancel();
    bar.moves.set(
      name,
      el.animate(
        {
          [name]: [from, ...frames].map(String),
          // Makes WebKitGTK redraw the scrollbar; see base.css.
          "--ta-scroll-tick": ["0", "1"],
        } as PropertyIndexedKeyframes,
        {
          duration: surface.matchMedia(REDUCED).matches ? 0 : 420,
          easing,
          fill: "forwards",
        },
      ),
    );
  };

  const onScroll = (event: Event) => {
    const target = event.target;
    const el = target instanceof Document ? target.scrollingElement : target;
    if (!(el instanceof Element) || typeof el.animate !== "function") return;
    if (!surface.matchMedia?.(FINE_POINTER).matches) return;
    const { scrollTop: top, scrollHeight, clientHeight } = el;
    if (scrollHeight <= clientHeight) return;
    const bar = bars.get(el) ?? { top: 0, start: true, end: false, moves: new Map() };
    const next = { start: top <= 1, end: top + clientHeight >= scrollHeight - 1 };
    const force = Math.min(1, Math.max(0.35, Math.abs(top - bar.top) / 80));
    bar.top = top;
    bars.set(el, bar);
    for (const side of ["start", "end"] as const) {
      if (next[side] === bar[side]) continue;
      bar[side] = next[side];
      move(el, bar, `--ta-scroll-${side}`, [next[side] ? 1 : 0], "cubic-bezier(0.2, 0, 0, 1)");
      if (next[side] && !surface.matchMedia(REDUCED).matches)
        move(el, bar, `--ta-scroll-press-${side}`, [force, 0], "ease-out");
    }
  };

  // Scroll events don't bubble, but they can be caught on the way down.
  const options = { capture: true, passive: true };
  surface.addEventListener("scroll", onScroll, options);
  return () => surface.removeEventListener("scroll", onScroll, options);
}
