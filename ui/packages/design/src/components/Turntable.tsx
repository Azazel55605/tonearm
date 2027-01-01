import { useEffect, useState, type ReactNode } from "react";
import { useReducedMotion } from "../motion";
import { cx } from "../util";

/** As long as the arm takes to come down (`motion.duration.art`), plus a moment on the record. */
const LOWER_MS = 850;

/** A record with its tonearm, parked beside it or down on the groove. Decoration only. */
export function Turntable({
  arm = "parked",
  children,
  className,
}: {
  arm?: "parked" | "down";
  /** On the record's label, e.g. an icon. */
  children?: ReactNode;
  className?: string | undefined;
}) {
  return (
    <span className={cx("ta-turntable", className)} data-arm={arm} aria-hidden="true">
      <span className="ta-turntable__record">
        <span className="ta-turntable__label">{children}</span>
      </span>
      <span className="ta-turntable__arm" />
    </span>
  );
}

/**
 * Stands in for the cover while nothing plays. When music starts the arm comes down once, then
 * the cover takes its place.
 */
export function CoverOrRecord({
  idle = false,
  className,
  children,
}: {
  idle?: boolean | undefined;
  className?: string | undefined;
  /** The cover. */
  children: ReactNode;
}) {
  const reduced = useReducedMotion();
  const [was, setWas] = useState(idle);
  const [lowering, setLowering] = useState(false);
  if (was !== idle) {
    setWas(idle);
    setLowering(was && !idle && !reduced);
  }
  useEffect(() => {
    if (!lowering) return;
    const timer = setTimeout(() => setLowering(false), LOWER_MS);
    return () => clearTimeout(timer);
  }, [lowering]);
  if (!idle && !lowering) return children;
  return <Turntable arm={idle ? "parked" : "down"} className={className} />;
}
