import { cx } from "../util";

/** What a receiver is doing, as reported by the server or this app's own check. */
export type ReceiverStatus = "playing" | "available" | "busy" | "offline" | "unknown";

/**
 * The badge text. `checked` is false until the first check has finished, when an
 * unknown receiver is still being checked rather than unknowable.
 */
export function receiverStatusLabel(status: ReceiverStatus, checked = true): string {
  switch (status) {
    case "playing":
      return "Playing";
    case "available":
      return "Available";
    case "busy":
      return "In use";
    case "offline":
      return "Offline";
    case "unknown":
      return checked ? "Unknown" : "Checking…";
  }
}

const RANK: Record<ReceiverStatus, number> = {
  playing: 0,
  available: 1,
  busy: 2,
  unknown: 3,
  offline: 4,
};

/** Sort key: playing first, offline last. */
export function receiverRank(status: ReceiverStatus): number {
  return RANK[status];
}

export interface ReceiverStatusBadgeProps {
  status: ReceiverStatus;
  checked?: boolean;
  className?: string;
}

/** Receiver availability. Colours are the receiver tokens, never the Signal Path ones. */
export function ReceiverStatusBadge({
  status,
  checked = true,
  className,
}: ReceiverStatusBadgeProps) {
  return (
    <span
      className={cx("ta-status", "ta-receiver-status", className)}
      data-receiver-status={status}
    >
      <span className="ta-status__dot" aria-hidden="true" />
      {receiverStatusLabel(status, checked)}
    </span>
  );
}
