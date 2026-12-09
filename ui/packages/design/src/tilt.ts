import { useEffect, type RefObject } from "react";

/** Largest tilt, in degrees, at the edge of the view or a full phone tilt. */
const MAX_DEG = 9;
/** Degrees of phone rotation that give the full tilt. */
const MOTION_RANGE = 25;

export type TiltMode = "pointer" | "motion" | "off";

const clamp = (v: number) => Math.max(-1, Math.min(1, v));

/**
 * Tilts the `.ta-tilt` element inside `area` toward the pointer, or with the
 * phone's orientation. Writes `--ta-tilt-x`, `--ta-tilt-y` (degrees) and
 * `--ta-shine-x`, `--ta-shine-y` (percent) on `area`; the CSS does the rest.
 * Off when the system asks for reduced motion.
 */
export function useCoverTilt(area: RefObject<HTMLElement | null>, mode: TiltMode) {
  useEffect(() => {
    const el = area.current;
    if (!el || mode === "off") return;
    if (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return;

    let frame = 0;
    let next: [number, number] | null = null;
    const set = (dx: number, dy: number) => {
      next = [clamp(dx), clamp(dy)];
      if (frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        if (!next) return;
        const [x, y] = next;
        el.style.setProperty("--ta-tilt-x", `${(-y * MAX_DEG).toFixed(2)}deg`);
        el.style.setProperty("--ta-tilt-y", `${(x * MAX_DEG).toFixed(2)}deg`);
        el.style.setProperty("--ta-shine-x", `${(50 + x * 45).toFixed(1)}%`);
        el.style.setProperty("--ta-shine-y", `${(50 + y * 45).toFixed(1)}%`);
      });
    };
    const reset = () => {
      delete el.dataset.tilting;
      set(0, 0);
    };

    if (mode === "pointer") {
      const move = (e: PointerEvent) => {
        if (e.pointerType === "touch") return;
        const cover = el.querySelector(".ta-tilt");
        if (!cover) return;
        const r = cover.getBoundingClientRect();
        const a = el.getBoundingClientRect();
        // Full tilt when the pointer reaches the edge of the view.
        const reachX = Math.max(
          r.width / 2,
          a.right - (r.left + r.width / 2),
          r.left + r.width / 2 - a.left,
        );
        const reachY = Math.max(
          r.height / 2,
          a.bottom - (r.top + r.height / 2),
          r.top + r.height / 2 - a.top,
        );
        el.dataset.tilting = "";
        set(
          (e.clientX - (r.left + r.width / 2)) / reachX,
          (e.clientY - (r.top + r.height / 2)) / reachY,
        );
      };
      el.addEventListener("pointermove", move);
      el.addEventListener("pointerleave", reset);
      return () => {
        cancelAnimationFrame(frame);
        el.removeEventListener("pointermove", move);
        el.removeEventListener("pointerleave", reset);
        reset();
      };
    }

    // Motion: relative to how the phone was held when the view opened.
    let base: [number, number] | null = null;
    const orient = (e: DeviceOrientationEvent) => {
      if (e.beta === null || e.gamma === null) return;
      base ??= [e.beta, e.gamma];
      el.dataset.tilting = "";
      set((e.gamma - base[1]) / MOTION_RANGE, (e.beta - base[0]) / MOTION_RANGE);
    };
    window.addEventListener("deviceorientation", orient);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("deviceorientation", orient);
      reset();
    };
  }, [area, mode]);
}
