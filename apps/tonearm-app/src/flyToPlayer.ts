/** Something added to the queue flies from where it was chosen to the player, which holds the queue. */
import { trackArt, type Track } from "./bridge";

/** The cover in the player: the bar on desktop, the mini player on phones. */
const TARGET = ":is(.ta-player-bar__art, .ta-mini-player__expand) :is(.ta-artwork, .ta-turntable)";
const SIZE = 56;
const FLIGHT_MS = 420;
/** An older press than this didn't ask for it: the queue was changed by something else. */
const RECENT_MS = 15_000;

let pressed: { x: number; y: number; at: number } | null = null;

/** Remembers where the listener last pressed, for the start of the flight. */
export function watchPresses(surface: Window = window): () => void {
  const note = (e: PointerEvent) => {
    pressed = { x: e.clientX, y: e.clientY, at: Date.now() };
  };
  surface.addEventListener("pointerdown", note, { capture: true, passive: true });
  return () => surface.removeEventListener("pointerdown", note, { capture: true });
}

const nudge = (el: Element) =>
  el.animate([{ scale: 1 }, { scale: 1.12, offset: 0.4 }, { scale: 1 }], {
    duration: 240,
    easing: "ease-out",
  });

export function flyToPlayer(track: Track | undefined): void {
  const from = pressed;
  pressed = null;
  if (!track || !from || Date.now() - from.at > RECENT_MS) return;
  if (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return;
  const to = [...document.querySelectorAll(TARGET)].find((el) => el.getClientRects().length);
  if (!to || typeof to.animate !== "function") return;
  const box = to.getBoundingClientRect();
  const src = trackArt(track, 96);
  if (!src) return void nudge(to);
  const cover = document.createElement("img");
  cover.src = src;
  cover.alt = "";
  cover.className = "app-flying";
  const at = (x: number, y: number, scale: number) =>
    `translate(${x - SIZE / 2}px, ${y - SIZE / 2}px) scale(${scale})`;
  const end = { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  document.body.append(cover);
  const flight = cover.animate(
    [
      { transform: at(from.x, from.y, 0.6), opacity: 0 },
      { transform: at(from.x, from.y - 24, 1), opacity: 1, offset: 0.25 },
      { transform: at(end.x, end.y, box.width / SIZE), opacity: 0.9 },
    ],
    { duration: FLIGHT_MS, easing: "cubic-bezier(0.4, 0, 0.2, 1)" },
  );
  const done = () => cover.remove();
  flight.onfinish = () => {
    done();
    nudge(to);
  };
  flight.oncancel = done;
}
