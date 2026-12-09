import { useRef, type HTMLAttributes, type PointerEvent, type ReactNode } from "react";
import { cx } from "../util";

export type GlassLevel = "thin" | "regular" | "thick";

export interface GlassProps extends HTMLAttributes<HTMLElement> {
  /** Thin for floating chips over art, regular for panels, thick for sheets and dialogs. */
  level?: GlassLevel;
  /** Adds the pointer-following highlight. Use for glass that is itself clickable. */
  interactive?: boolean;
  /** Drops the outer shadow, for glass nested inside other glass. */
  flat?: boolean;
  as?: "div" | "section" | "aside" | "nav" | "header" | "footer" | "article";
  children?: ReactNode;
}

/** A smoked-acrylic surface. Every raised surface in Tonearm is one of these. */
export function Glass({
  level = "regular",
  interactive = false,
  flat = false,
  as: Tag = "div",
  className,
  onPointerMove,
  children,
  ...rest
}: GlassProps) {
  const ref = useRef<HTMLElement>(null);
  const handleMove = (e: PointerEvent<HTMLElement>) => {
    onPointerMove?.(e);
    if (!interactive || !ref.current) return;
    const r = ref.current.getBoundingClientRect();
    ref.current.style.setProperty("--ta-pointer-x", `${e.clientX - r.left}px`);
    ref.current.style.setProperty("--ta-pointer-y", `${e.clientY - r.top}px`);
  };
  return (
    <Tag
      // eslint-disable-next-line @typescript-eslint/no-explicit-any -- polymorphic ref
      ref={ref as any}
      className={cx("ta-glass", className)}
      data-level={level}
      data-interactive={interactive || undefined}
      data-flat={flat || undefined}
      onPointerMove={handleMove}
      {...rest}
    >
      {interactive && <span className="ta-glass__highlight" aria-hidden="true" />}
      {children}
    </Tag>
  );
}
