/** Ambient sound's picture across the whole screen. */
import {
  useEffect,
  useState,
  useSyncExternalStore,
  type CSSProperties,
  type RefObject,
} from "react";
import { ambientScene } from "./ambientArt";
import type { AmbientMix } from "./bridge";
import { MovingCover } from "./MovingCover";

const KEY = "tonearm.ambient-screen";

/** Whether ambient sound last filled the screen in the Listening Room. */
export function prefersAmbientScreen(): boolean {
  try {
    return localStorage.getItem(KEY) === "on";
  } catch {
    return false;
  }
}
export function keepAmbientScreen(on: boolean): void {
  try {
    localStorage.setItem(KEY, on ? "on" : "off");
  } catch {
    // Without storage it starts with the cover next time.
  }
}

const onResize = (notify: () => void) => {
  window.addEventListener("resize", notify);
  return () => window.removeEventListener("resize", notify);
};

export function AmbientScreen({ mix, playing }: { mix: AmbientMix; playing: boolean }) {
  const aspect = useSyncExternalStore(
    onResize,
    () => window.innerWidth / Math.max(1, window.innerHeight),
  );
  const { layers, width } = ambientScene(mix, aspect);
  return (
    <div className="app-ambient-screen" aria-hidden="true">
      <div style={{ "--_wide": width / 400 } as CSSProperties}>
        <MovingCover layers={layers} width={width} playing={playing} />
      </div>
    </div>
  );
}

/** Quiet time before the controls fade and only the picture is left. */
export const SCREEN_CONTROLS_HIDE_MS = 4000;

/** True once nothing was touched for a while; any press, key or pointer movement ends it. */
export function useQuiet(active: boolean, area: RefObject<HTMLElement | null>): boolean {
  const [quiet, setQuiet] = useState(false);
  if (!active && quiet) setQuiet(false);
  useEffect(() => {
    const el = area.current;
    if (!active || !el) return;
    let timer: ReturnType<typeof setTimeout>;
    const wake = () => {
      clearTimeout(timer);
      setQuiet(false);
      timer = setTimeout(() => setQuiet(true), SCREEN_CONTROLS_HIDE_MS);
    };
    wake();
    const events = ["pointermove", "pointerdown", "keydown", "focusin"] as const;
    for (const e of events) el.addEventListener(e, wake);
    return () => {
      clearTimeout(timer);
      for (const e of events) el.removeEventListener(e, wake);
    };
  }, [active, area]);
  return quiet;
}
