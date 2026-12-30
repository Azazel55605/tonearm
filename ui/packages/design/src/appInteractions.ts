import { installScrollEdges } from "./scrollEdges";

/** Keep browser commands out of the player and admin UI. Events still reach the app's
 * own handlers, including long presses, text editing, sliders and navigation. Also gives the
 * scrollbars their reaction to the ends of a page. */
export function installAppInteractions(surface: Window = window): () => void {
  const prevent = (event: Event) => event.preventDefault();
  const keydown = (event: KeyboardEvent) => {
    const key = event.key.toLowerCase();
    if (key === "f5" || key === "browserrefresh" || key === "f12") {
      event.preventDefault();
      return;
    }
    if ((!event.ctrlKey && !event.metaKey) || (event.ctrlKey && event.altKey && !event.metaKey))
      return;
    if (
      ["r", "+", "=", "-", "_", "0", "p", "s", "o", "u"].includes(key) ||
      ["NumpadAdd", "NumpadSubtract", "Numpad0", "Digit0"].includes(event.code) ||
      (event.shiftKey && ["i", "j", "c"].includes(key))
    ) {
      event.preventDefault();
    }
  };
  const wheel = (event: WheelEvent) => {
    if (event.ctrlKey || event.metaKey) event.preventDefault();
  };
  const options = { capture: true, passive: false };
  surface.addEventListener("contextmenu", prevent, true);
  surface.addEventListener("keydown", keydown, true);
  surface.addEventListener("wheel", wheel, options);
  surface.addEventListener("gesturestart", prevent, options);
  surface.addEventListener("gesturechange", prevent, options);
  const removeScrollEdges = installScrollEdges(surface);
  return () => {
    removeScrollEdges();
    surface.removeEventListener("contextmenu", prevent, true);
    surface.removeEventListener("keydown", keydown, true);
    surface.removeEventListener("wheel", wheel, true);
    surface.removeEventListener("gesturestart", prevent, true);
    surface.removeEventListener("gesturechange", prevent, true);
  };
}
