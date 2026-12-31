import type { ReactNode } from "react";
import { X } from "lucide-react";
import { cx } from "../util";

export interface ChipProps {
  children: ReactNode;
  icon?: ReactNode;
  /** What selecting the chip does, e.g. opening a tag. Leave out for plain text. */
  onSelect?: (() => void) | undefined;
  /** Shows a remove button at the end. */
  onRemove?: (() => void) | undefined;
  /** The remove button's name, e.g. "Remove tag Late night". */
  removeLabel?: string | undefined;
  disabled?: boolean | undefined;
  /** A dashed outline, for the chip that adds another. */
  dashed?: boolean | undefined;
}

/** A short removable label: a tag on an item, or a filter in use. */
export function Chip({
  children,
  icon,
  onSelect,
  onRemove,
  removeLabel,
  disabled,
  dashed,
}: ChipProps) {
  const text = (
    <>
      {icon && (
        <span className="ta-chip__icon" aria-hidden="true">
          {icon}
        </span>
      )}
      <span className="ta-chip__text">{children}</span>
    </>
  );
  return (
    <span className="ta-chip" data-dashed={dashed || undefined}>
      {onSelect ? (
        <button type="button" className="ta-chip__label" disabled={disabled} onClick={onSelect}>
          {text}
        </button>
      ) : (
        <span className="ta-chip__label">{text}</span>
      )}
      {onRemove && (
        <button
          type="button"
          className="ta-chip__remove"
          aria-label={removeLabel ?? "Remove"}
          title={removeLabel}
          disabled={disabled}
          onClick={onRemove}
        >
          <X size={14} aria-hidden="true" />
        </button>
      )}
    </span>
  );
}

/** Chips in a wrapping row. */
export function ChipRow({
  label,
  children,
  className,
}: {
  label: string;
  children: ReactNode;
  className?: string | undefined;
}) {
  return (
    <div role="group" aria-label={label} className={cx("ta-chips", className)}>
      {children}
    </div>
  );
}
