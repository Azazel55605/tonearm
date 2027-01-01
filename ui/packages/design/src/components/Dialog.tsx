import { useEffect, useId, useRef, type ReactNode, type RefObject, type TouchEvent } from "react";
import { X } from "lucide-react";
import { completesSwipe, finishSwipe } from "../useSwipe";
import { Leaving } from "../leave";
import { cx } from "../util";
import { IconButton } from "./Button";

export interface DialogProps {
  open: boolean;
  onClose: () => void;
  title: string;
  /** dialog: centred, for confirmations and forms. sheet: slides up on phones, in from the right on wide screens. */
  variant?: "dialog" | "sheet";
  children: ReactNode;
  actions?: ReactNode;
  className?: string;
  swipeToClose?: boolean;
}

/** Whether anything between a touch and its dialog is scrolled down, so a pull scrolls it back. */
function scrolled(from: Element, dialog: Element) {
  for (let el: Element | null = from; el; el = el === dialog ? null : el.parentElement)
    if (el.scrollTop > 0) return true;
  return false;
}

/**
 * How much of the window an on-screen keyboard covers, for an open dialog. Web views that
 * resize with the keyboard report none.
 */
function useKeyboardRoom(ref: RefObject<HTMLDialogElement | null>, open: boolean) {
  useEffect(() => {
    const view = window.visualViewport;
    const el = ref.current;
    if (!open || !view || !el) return;
    const measure = () => {
      // Zoomed in, the visible part is smaller without a keyboard.
      const covered = view.scale > 1.01 ? 0 : window.innerHeight - view.height - view.offsetTop;
      if (covered > 40) {
        el.style.setProperty("--ta-keyboard", `${Math.round(covered)}px`);
        const field = document.activeElement;
        if (el.contains(field)) field?.scrollIntoView?.({ block: "nearest" });
      } else el.style.removeProperty("--ta-keyboard");
    };
    measure();
    view.addEventListener("resize", measure);
    view.addEventListener("scroll", measure);
    return () => {
      view.removeEventListener("resize", measure);
      view.removeEventListener("scroll", measure);
      el.style.removeProperty("--ta-keyboard");
    };
  }, [ref, open]);
}

/**
 * Built on the native <dialog> element, which provides focus trapping,
 * Escape to close and an inert background without extra code. React also hands a dialog the
 * events of dialogs inside it, so each one answers only its own. Long content scrolls between
 * the title and the actions, which stay in place.
 */
export function Dialog({
  open,
  onClose,
  title,
  variant = "dialog",
  children,
  actions,
  className,
  swipeToClose = false,
}: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const start = useRef<{ id: number; x: number; y: number; time: number; peak: number } | null>(
    null,
  );
  const titleId = useId();
  const release = () => {
    start.current = null;
    ref.current?.removeAttribute("data-dragging");
    ref.current?.style.removeProperty("--sheet-pull");
  };
  const distance = (e: TouchEvent) => {
    const from = start.current;
    const touch = e.changedTouches[0];
    if (!from || !touch || touch.identifier !== from.id) return 0;
    const dx = Math.abs(touch.clientX - from.x);
    const dy = touch.clientY - from.y;
    if (!from.peak && (dy < -8 || dx > Math.max(12, dy))) release();
    const distance = start.current && (from.peak || dy > dx * 1.3) ? Math.max(0, dy) : 0;
    from.peak = Math.max(from.peak, distance);
    return distance;
  };
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (open && !el.open) {
      el.removeAttribute("data-dismissed");
      el.showModal?.();
    }
    if (!open && el.open) el.close?.();
  }, [open]);
  useKeyboardRoom(ref, open);
  return (
    <Leaving of={ref} open={open}>
      <dialog
        ref={ref}
        className={cx("ta-dialog ta-glass", className)}
        data-level="thick"
        data-variant={variant}
        data-swipe={swipeToClose || undefined}
        onTouchStart={
          swipeToClose
            ? (e) => {
                release();
                const t = e.touches[0];
                if (
                  e.touches.length === 1 &&
                  t &&
                  !scrolled(e.target as Element, e.currentTarget) &&
                  (e.target as Element).closest("dialog") === e.currentTarget &&
                  !(e.target as Element).closest("input, textarea, select, [data-no-swipe]")
                ) {
                  start.current = {
                    id: t.identifier,
                    x: t.clientX,
                    y: t.clientY,
                    time: e.timeStamp,
                    peak: 0,
                  };
                }
              }
            : undefined
        }
        onTouchMove={
          swipeToClose
            ? (e) => {
                const dy = distance(e);
                if (start.current) {
                  e.currentTarget.toggleAttribute("data-dragging", start.current.peak > 0);
                  e.currentTarget.style.setProperty("--sheet-pull", `${dy}px`);
                }
              }
            : undefined
        }
        onTouchEnd={
          swipeToClose
            ? (e) => {
                const dy = distance(e);
                const from = start.current;
                const el = e.currentTarget;
                if (
                  from &&
                  completesSwipe(dy, from.peak, el.clientHeight, e.timeStamp - from.time)
                ) {
                  finishSwipe(el, onClose);
                }
                release();
              }
            : undefined
        }
        onTouchCancel={release}
        aria-labelledby={titleId}
        onClose={(e) => {
          if (e.target !== e.currentTarget) return;
          release();
          ref.current?.removeAttribute("data-dismissed");
          if (open) onClose();
        }}
        onCancel={(e) => {
          if (e.target !== e.currentTarget) return;
          e.preventDefault();
          onClose();
        }}
        onClick={(e) => {
          if (e.target === e.currentTarget) onClose();
        }}
      >
        <div className="ta-dialog__inner">
          <header className="ta-dialog__header">
            <h2 id={titleId} className="ta-title">
              {title}
            </h2>
            <IconButton label="Close" icon={<X size={20} />} onClick={onClose} />
          </header>
          <div className="ta-dialog__body">{children}</div>
          {actions && <footer className="ta-dialog__actions">{actions}</footer>}
        </div>
      </dialog>
    </Leaving>
  );
}
