import { useRef, type MouseEvent, type PointerEvent, type TouchEvent } from "react";

type Direction = "left" | "right" | "down";
interface SwipeActions {
  left?: (() => void) | undefined;
  right?: (() => void) | undefined;
  down?: (() => void) | undefined;
  onPull?: ((pixels: number) => void) | undefined;
  onSlide?: ((pixels: number) => void) | undefined;
  /** Links in a moving pane that should activate on a stationary finger release. */
  tapSelector?: string;
}

/** Leave taps, vertical scrolling and nested controls to the browser. */
export function useSwipe(actions: SwipeActions) {
  const start = useRef<{
    id: number;
    x: number;
    y: number;
    time: number;
    axis?: "x" | "y";
    link?: HTMLElement | null;
  } | null>(null);
  const consumed = useRef(false);
  const touching = useRef(false);
  const pending = useRef<(() => void) | null>(null);
  function cancel() {
    start.current = null;
    actions.onPull?.(0);
    actions.onSlide?.(0);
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
      dx,
      elapsed: e.timeStamp - from.time,
    };
  }
  return {
    onTouchStart(e: TouchEvent<HTMLElement>) {
      touching.current = e.touches.length === 1;
      pending.current = null;
    },
    onTouchEnd(e: TouchEvent<HTMLElement>) {
      touching.current = false;
      const action = pending.current;
      pending.current = null;
      if (action) {
        // WebView can omit the compatibility click just after a swipe.
        // Activate once, after the native touch sequence has finished.
        if (e.cancelable) e.preventDefault();
        action();
      }
    },
    onTouchCancel() {
      touching.current = false;
      pending.current = null;
      cancel();
    },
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
      start.current = {
        id: e.pointerId,
        x: e.clientX,
        y: e.clientY,
        time: e.timeStamp,
        link: actions.tapSelector
          ? (e.target as Element).closest<HTMLElement>(actions.tapSelector)
          : null,
      };
    },
    onPointerMove(e: PointerEvent<HTMLElement>) {
      const move = movement(e);
      if (move?.down) actions.onPull?.(move.distance);
      else if (move) actions.onSlide?.(move.dx);
    },
    onPointerUp(e: PointerEvent<HTMLElement>) {
      const from = start.current;
      if (!from || from.id !== e.pointerId) return;
      const move = movement(e);
      cancel();
      if (move && (move.distance >= 52 || (move.distance >= 30 && move.elapsed < 280))) {
        consumed.current = true;
        if (touching.current) pending.current = move.action;
        else move.action();
      } else if (
        touching.current &&
        from.link &&
        !from.axis &&
        e.timeStamp - from.time < 500 &&
        Math.hypot(e.clientX - from.x, e.clientY - from.y) < 10
      ) {
        const link = from.link;
        consumed.current = true;
        pending.current = () => {
          if (link.isConnected) link.click();
        };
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
