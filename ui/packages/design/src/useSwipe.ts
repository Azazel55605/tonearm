import {
  useCallback,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  type MouseEvent,
  type PointerEvent,
  type TouchEvent,
} from "react";

type Direction = "left" | "right" | "down";
interface SwipeActions {
  /** Changing the viewed item invalidates an unfinished gesture. */
  scope?: string;
  left?: (() => void) | undefined;
  right?: (() => void) | undefined;
  down?: (() => void) | undefined;
  onPull?: ((pixels: number) => void) | undefined;
  onSlide?: ((pixels: number, width: number) => void) | undefined;
  /** Links in a moving pane that should activate on a stationary finger release. */
  tapSelector?: string;
  /**
   * Cancel every touch move of a gesture this hook tracks, through the returned `ref`, from the
   * first one: a quick flick otherwise ends in a fling even where nothing scrolls, and Android
   * spends the next tap on stopping that fling, so it never clicks. Waiting until the swipe
   * locks a direction is too late for a fast flick. Only for areas that don't scroll.
   */
  holdTouch?: boolean;
}

/** A deliberate move back towards the starting point cancels even a long drag. */
export function completesSwipe(distance: number, peak: number, extent: number, elapsed: number) {
  if (peak - distance > Math.max(12, Math.min(32, peak * 0.2))) return false;
  const threshold = Math.max(52, Math.min(96, extent / 4));
  return distance >= threshold || (distance >= 30 && elapsed < 280);
}

/** Complete a dragged pane's CSS slide before relinquishing focus or navigating. */
export function finishSwipe(pane: HTMLElement, finish: () => void) {
  pane.removeAttribute("data-dragging");
  pane.setAttribute("data-dismissed", "");
  const slide = pane
    .getAnimations?.()
    .find((a) => "transitionProperty" in a && a.transitionProperty === "translate");
  const done = () => {
    if (pane.isConnected && pane.hasAttribute("data-dismissed")) finish();
  };
  if (slide) void slide.finished.then(done, done);
  else done();
}

/** Leave taps, vertical scrolling and nested controls to the browser. */
export function useSwipe(actions: SwipeActions) {
  const start = useRef<{
    id: number;
    x: number;
    y: number;
    time: number;
    direction?: Direction | "up";
    peak: number;
    width: number;
    height: number;
    link?: HTMLElement | null;
  } | null>(null);
  const consumed = useRef(false);
  const touching = useRef(false);
  const pending = useRef<(() => void) | null>(null);
  function reset() {
    start.current = null;
    actions.onPull?.(0);
    actions.onSlide?.(0, 0);
  }
  const invalidate = useEffectEvent(() => {
    if (!start.current && !pending.current) return;
    consumed.current = true;
    pending.current = null;
    reset();
  });
  useLayoutEffect(() => {
    invalidate();
  }, [actions.scope]);
  // React's touch listeners are passive, so the cancel needs a native one.
  const hold = useCallback((el: HTMLElement | null) => {
    if (!el) return;
    const cancel = (e: globalThis.TouchEvent) => {
      if (start.current && e.cancelable) e.preventDefault();
    };
    el.addEventListener("touchmove", cancel, { passive: false });
    return () => {
      el.removeEventListener("touchmove", cancel);
    };
  }, []);
  function movement(e: PointerEvent<HTMLElement>) {
    const from = start.current;
    if (!from || e.pointerId !== from.id) return;
    const dx = e.clientX - from.x;
    const dy = e.clientY - from.y;
    const x = Math.abs(dx),
      y = Math.abs(dy);
    if (!from.direction && Math.max(x, y) >= 10) {
      if (x > y * 1.3) from.direction = dx < 0 ? "left" : "right";
      else if (y > x * 1.3) from.direction = dy < 0 ? "up" : "down";
    }
    const direction = from.direction;
    if (!direction || direction === "up" || !actions[direction]) return;
    const distance = Math.max(0, direction === "down" ? dy : direction === "left" ? -dx : dx);
    from.peak = Math.max(from.peak, distance);
    return { direction, distance, width: from.width };
  }
  return {
    ...(actions.holdTouch ? { ref: hold } : {}),
    onTouchStart(e: TouchEvent<HTMLElement>) {
      touching.current = e.touches.length === 1;
      pending.current = null;
      if (!touching.current) reset();
    },
    onTouchEnd(e: TouchEvent<HTMLElement>) {
      touching.current = false;
      const action = pending.current;
      pending.current = null;
      if (action) {
        // Finish on touchend so WebView never clicks a newly exposed control.
        if (e.cancelable) e.preventDefault();
        action();
      }
    },
    onTouchCancel() {
      touching.current = false;
      pending.current = null;
      reset();
    },
    onPointerDown(e: PointerEvent<HTMLElement>) {
      if (!e.isPrimary) {
        reset();
        return;
      }
      consumed.current = false;
      const other = (e.target as Element).closest(
        "input, select, textarea, dialog, [role=combobox], [role=listbox], [data-no-swipe]",
      );
      // Dialogs inside the area keep their gestures; an area inside a dialog has its own.
      const own = other?.matches("dialog") && other.contains(e.currentTarget);
      if (e.pointerType === "mouse" || e.button !== 0 || (other && !own)) return;
      start.current = {
        id: e.pointerId,
        x: e.clientX,
        y: e.clientY,
        time: e.timeStamp,
        peak: 0,
        width: e.currentTarget.clientWidth,
        height: e.currentTarget.clientHeight,
        link: actions.tapSelector
          ? (e.target as Element).closest<HTMLElement>(actions.tapSelector)
          : null,
      };
    },
    onPointerMove(e: PointerEvent<HTMLElement>) {
      const move = movement(e);
      if (!move) return;
      if (move.direction === "down") actions.onPull?.(move.distance);
      else
        actions.onSlide?.(move.direction === "left" ? -move.distance : move.distance, move.width);
    },
    onPointerUp(e: PointerEvent<HTMLElement>) {
      const from = start.current;
      if (!from || from.id !== e.pointerId) return;
      const move = movement(e);
      start.current = null;
      let action: (() => void) | undefined;
      if (move) {
        consumed.current = true;
        const extent = move.direction === "down" ? from.height : from.width;
        if (completesSwipe(move.distance, from.peak, extent, e.timeStamp - from.time))
          action = actions[move.direction];
      } else if (from.direction === "left" || from.direction === "right") {
        consumed.current = true;
      } else if (
        touching.current &&
        from.link &&
        !from.direction &&
        e.timeStamp - from.time < 500 &&
        Math.hypot(e.clientX - from.x, e.clientY - from.y) < 10
      ) {
        const link = from.link;
        consumed.current = true;
        action = () => {
          if (link.isConnected) link.click();
        };
      }
      const finish = () => {
        action?.();
        if (move?.direction === "down") actions.onPull?.(0);
        else if (move) actions.onSlide?.(0, 0);
      };
      if (touching.current && action) pending.current = finish;
      else finish();
    },
    onPointerCancel: reset,
    onClickCapture(e: MouseEvent<HTMLElement>) {
      if (consumed.current && e.detail !== 0) {
        e.preventDefault();
        e.stopPropagation();
        consumed.current = false;
      }
    },
  };
}
