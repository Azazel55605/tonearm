import { useEffect, useId, useRef, type ReactNode } from "react";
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
}: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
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
      aria-labelledby={titleId}
      onClose={onClose}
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
