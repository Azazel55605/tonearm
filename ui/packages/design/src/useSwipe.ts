import { useRef, type MouseEvent, type PointerEvent } from "react";

type Direction = "left" | "right" | "down";
interface SwipeActions {
  left?: (() => void) | undefined;
  right?: (() => void) | undefined;
  down?: (() => void) | undefined;
  onPull?: ((pixels: number) => void) | undefined;
}

/** Leave taps, vertical scrolling and nested controls to the browser. */
export function useSwipe(actions: SwipeActions) {
  const start = useRef<{ id: number; x: number; y: number; time: number; axis?: "x" | "y" } | null>(
    null,
  );
  const consumed = useRef(false);
  function cancel() {
    start.current = null;
    actions.onPull?.(0);
  }
  function movement(e: PointerEvent<HTMLElement>) {
    const from = start.current;
    if (!from || e.pointerId !== from.id) return;
    const dx = e.clientX - from.x;
    const dy = e.clientY - from.y;
    const x = Math.abs(dx),
      y = Math.abs(dy);
    if (!from.axis && Math.max(x, y) >= 10) {
      if (x > y * 1.3) from.axis = "x";
      else if (y > x * 1.3) from.axis = "y";
    }
    let direction: Direction;
    if (from.axis === "x") direction = dx < 0 ? "left" : "right";
    else if (from.axis === "y" && dy > 0) direction = "down";
    else return;
    const action = actions[direction];
    if (!action) return;
    return {
      action,
      distance: direction === "down" ? y : x,
      down: direction === "down",
      elapsed: e.timeStamp - from.time,
    };
  }
  return {
    onPointerDown(e: PointerEvent<HTMLElement>) {
      if (!e.isPrimary) {
        cancel();
        return;
      }
      consumed.current = false;
      if (
        e.pointerType === "mouse" ||
        e.button !== 0 ||
        (e.target as Element).closest(
          "input, select, textarea, dialog, [role=combobox], [role=listbox], [data-no-swipe]",
        )
      )
        return;
      start.current = { id: e.pointerId, x: e.clientX, y: e.clientY, time: e.timeStamp };
    },
    onPointerMove(e: PointerEvent<HTMLElement>) {
      const move = movement(e);
      if (move?.down) actions.onPull?.(move.distance);
    },
    onPointerUp(e: PointerEvent<HTMLElement>) {
      if (start.current?.id !== e.pointerId) return;
      const move = movement(e);
      cancel();
      if (move && (move.distance >= 52 || (move.distance >= 30 && move.elapsed < 280))) {
        consumed.current = true;
        move.action();
      }
    },
    onPointerCancel: cancel,
    onClickCapture(e: MouseEvent<HTMLElement>) {
      if (consumed.current && e.detail !== 0) {
        e.preventDefault();
        e.stopPropagation();
        consumed.current = false;
      }
    },
  };
}
