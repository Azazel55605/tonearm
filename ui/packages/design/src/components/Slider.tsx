import type { CSSProperties, InputHTMLAttributes } from "react";
import { cx } from "../util";

export interface SliderProps extends Pick<
  InputHTMLAttributes<HTMLInputElement>,
  | "onMouseDown"
  | "onPointerDown"
  | "onPointerMove"
  | "onPointerUp"
  | "onPointerCancel"
  | "onLostPointerCapture"
  | "onKeyUp"
  | "onBlur"
> {
  /** Accessible name, e.g. "Seek" or "Volume". */
  label: string;
  value: number;
  min?: number;
  max: number;
  step?: number;
  onChange: (value: number) => void;
  /** Spoken value, e.g. "1:32 of 4:05". */
  valueText?: string;
  className?: string;
  disabled?: boolean | undefined;
}

/** A native range input styled as a thin rail that thickens on interaction. */
export function Slider({
  label,
  value,
  min = 0,
  max,
  step = 1,
  onChange,
  valueText,
  className,
  disabled,
  ...events
}: SliderProps) {
  const pct = max > min ? ((value - min) / (max - min)) * 100 : 0;
  return (
    <input
      {...events}
      type="range"
      className={cx("ta-slider", className)}
      aria-label={label}
      aria-valuetext={valueText}
      min={min}
      max={max}
      step={step}
      value={value}
      disabled={disabled}
      onChange={(e) => onChange(Number(e.currentTarget.value))}
      style={{ "--_fill": `${pct}%` } as CSSProperties}
    />
  );
}
