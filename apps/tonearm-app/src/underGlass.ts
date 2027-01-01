/** Lights the edge of the phone's floating player while a page passes beneath it. */
export function watchUnderGlass(surface: Window = window): () => void {
  const root = surface.document.documentElement;
  const onScroll = (e: Event) => {
    const el = e.target;
    if (!(el instanceof Element) || !el.closest(".app-mobile__content")) return;
    // Sideways rows and short pages say nothing about what is under the player.
    if (el.scrollHeight <= el.clientHeight + 1) return;
    const more = el.scrollTop + el.clientHeight < el.scrollHeight - 8 && el.scrollTop > 8;
    if (more !== "underGlass" in root.dataset) {
      if (more) root.dataset.underGlass = "";
      else delete root.dataset.underGlass;
    }
  };
  const options = { capture: true, passive: true };
  surface.addEventListener("scroll", onScroll, options);
  return () => {
    surface.removeEventListener("scroll", onScroll, options);
    delete root.dataset.underGlass;
  };
}
