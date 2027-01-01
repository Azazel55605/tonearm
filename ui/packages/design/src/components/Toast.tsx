import { useRef, type ReactNode } from "react";
import { CircleAlert, Info, X } from "lucide-react";
import { Leaving } from "../leave";
import { Button, IconButton } from "./Button";

export interface ToastItem {
  id: string;
  message: ReactNode;
  /** `problem` is announced at once; `info` waits for a pause. */
  tone?: "info" | "problem";
  action?: { label: string; onSelect: () => void };
}

export interface ToastRegionProps {
  toasts: ToastItem[];
  onDismiss: (id: string) => void;
  /** Names the region for screen readers. */
  label?: string;
}

function Toast({ t, onDismiss }: { t: ToastItem; onDismiss: (id: string) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  return (
    <Leaving of={ref}>
      <div
        ref={ref}
        className="ta-toast ta-glass"
        data-level="thick"
        data-tone={t.tone ?? "info"}
        role={t.tone === "problem" ? "alert" : "status"}
      >
        <span className="ta-toast__icon" aria-hidden="true">
          {t.tone === "problem" ? <CircleAlert size={18} /> : <Info size={18} />}
        </span>
        <p className="ta-toast__message">{t.message}</p>
        {t.action && (
          <Button size="sm" variant="ghost" onClick={t.action.onSelect}>
            {t.action.label}
          </Button>
        )}
        <IconButton
          size="sm"
          label="Dismiss"
          icon={<X size={16} />}
          onClick={() => onDismiss(t.id)}
        />
      </div>
    </Leaving>
  );
}

/**
 * Short notices in a corner, over the content: they never move the layout.
 * Newest at the bottom, nearest the player.
 */
export function ToastRegion({ toasts, onDismiss, label = "Notifications" }: ToastRegionProps) {
  return (
    <section className="ta-toasts" aria-label={label}>
      {toasts.map((t) => (
        <Toast key={t.id} t={t} onDismiss={onDismiss} />
      ))}
    </section>
  );
}
