import { useId, useLayoutEffect, useRef, useState } from "react";
import { cx } from "../util";

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
}

export interface SegmentedProps<T extends string> {
  /** Accessible name of the group. */
  label: string;
  options: readonly SegmentedOption<T>[];
  value: T;
  onChange: (value: T) => void;
  disabled?: boolean;
  className?: string;
}

/** A few mutually exclusive choices side by side: a radio group that looks like a switch. */
export function Segmented<T extends string>({
  label,
  options,
  value,
  onChange,
  disabled,
  className,
}: SegmentedProps<T>) {
  const name = useId();
  // A pill slides to the chosen option, as in Tabs. Options can wrap, so it moves both ways.
  const group = useRef<HTMLDivElement>(null);
  const items = useRef(new Map<T, HTMLLabelElement>());
  const [pill, setPill] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  useLayoutEffect(() => {
    const measure = () => {
      const el = items.current.get(value);
      setPill(
        el ? { x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth, h: el.offsetHeight } : null,
      );
    };
    measure();
    const list = group.current;
    if (!list || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(list);
    return () => ro.disconnect();
  }, [value, options.length]);
  return (
    <div
      ref={group}
      role="radiogroup"
      aria-label={label}
      className={cx("ta-segmented", className)}
      data-indicator={pill ? "" : undefined}
    >
      {pill && (
        <span
          className="ta-segmented__indicator"
          aria-hidden="true"
          style={{
            transform: `translate(${pill.x}px, ${pill.y}px)`,
            inlineSize: `${pill.w}px`,
            blockSize: `${pill.h}px`,
          }}
        />
      )}
      {options.map((o) => (
        <label
          key={o.value}
          ref={(el) => {
            if (el) items.current.set(o.value, el);
            else items.current.delete(o.value);
          }}
          className="ta-segmented__item"
          data-on={o.value === value || undefined}
        >
          <input
            type="radio"
            name={name}
            value={o.value}
            checked={o.value === value}
            disabled={disabled}
            onChange={() => onChange(o.value)}
          />
          {o.label}
        </label>
      ))}
    </div>
  );
}
