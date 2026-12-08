import { useEffect, useId, useRef, type ReactNode, type TouchEvent } from "react";
import { X } from "lucide-react";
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

/**
 * Built on the native <dialog> element, which provides focus trapping,
 * Escape to close and an inert background without extra code.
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
  const start = useRef<{ id: number; x: number; y: number } | null>(null);
  const titleId = useId();
  const release = () => {
    start.current = null;
    ref.current?.style.removeProperty("--sheet-pull");
  };
  const distance = (e: TouchEvent) => {
    const from = start.current;
    const touch = e.changedTouches[0];
    if (!from || !touch || touch.identifier !== from.id) return 0;
    const dx = Math.abs(touch.clientX - from.x);
    const dy = touch.clientY - from.y;
    if (dy < -8 || dx > Math.max(12, dy)) release();
    return start.current && dy > dx * 1.3 ? Math.max(0, dy) : 0;
  };
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (open && !el.open) el.showModal?.();
    if (!open && el.open) el.close?.();
  }, [open]);
  return (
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
                e.currentTarget.scrollTop <= 0 &&
                !(e.target as Element).closest("input, textarea, select, [data-no-swipe]")
              ) {
                start.current = { id: t.identifier, x: t.clientX, y: t.clientY };
              }
            }
          : undefined
      }
      onTouchMove={
        swipeToClose
          ? (e) => {
              const dy = distance(e);
              if (dy > 0) e.currentTarget.style.setProperty("--sheet-pull", `${dy}px`);
            }
          : undefined
      }
      onTouchEnd={
        swipeToClose
          ? (e) => {
              const dy = distance(e);
              release();
              if (dy >= 48) onClose();
            }
          : undefined
      }
      onTouchCancel={release}
      aria-labelledby={titleId}
      onClose={() => {
        release();
        onClose();
      }}
      onCancel={(e) => {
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
  );
}
