import { STATUS_LABEL, type StageStatus } from "../types/signalPath";
import { cx } from "../util";

export interface StatusBadgeProps {
  status: StageStatus;
  /** Overrides the default label ("Bit-perfect", "Modified", …). */
  label?: string;
  className?: string;
}

/**
 * Status colour plus a text label, never colour alone. Status colours are
 * reserved for the Signal Path and must not be used for anything else.
 */
export function StatusBadge({ status, label, className }: StatusBadgeProps) {
  return (
    <span className={cx("ta-status", className)} data-status={status}>
      <span className="ta-status__dot" aria-hidden="true" />
      {label ?? STATUS_LABEL[status]}
    </span>
  );
}
