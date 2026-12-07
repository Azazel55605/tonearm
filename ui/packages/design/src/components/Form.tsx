import { useId, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes } from "react";
import { cx } from "../util";

interface FieldFrameProps {
  label: string;
  /** Help shown under the field. */
  hint?: ReactNode;
  /** Error shown under the field; marks it invalid. */
  error?: string | null | undefined;
  id: string;
  children: ReactNode;
  className?: string | undefined;
}

function FieldFrame({ label, hint, error, id, children, className }: FieldFrameProps) {
  return (
    <div className={cx("ta-field", className)} data-invalid={error ? "" : undefined}>
      <label className="ta-field__label" htmlFor={id}>
        {label}
      </label>
      {children}
      {error ? (
        <p className="ta-field__error" id={`${id}-msg`} role="alert">
          {error}
        </p>
      ) : (
        hint && (
          <p className="ta-field__hint" id={`${id}-msg`}>
            {hint}
          </p>
        )
      )}
    </div>
  );
}

export interface TextFieldProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "id"> {
  label: string;
  hint?: ReactNode;
  error?: string | null | undefined;
}

/** A labelled text input on glass. */
export function TextField({ label, hint, error, className, ...rest }: TextFieldProps) {
  const id = useId();
  return (
    <FieldFrame label={label} hint={hint} error={error} id={id} className={className}>
      <input
        id={id}
        className="ta-input"
        aria-invalid={error ? true : undefined}
        aria-describedby={error || hint ? `${id}-msg` : undefined}
        {...rest}
      />
    </FieldFrame>
  );
}

export interface SelectFieldProps extends Omit<SelectHTMLAttributes<HTMLSelectElement>, "id"> {
  label: string;
  hint?: ReactNode;
  error?: string | null | undefined;
  options: { value: string; label: string }[];
}

/** A labelled native select. */
export function SelectField({ label, hint, error, options, className, ...rest }: SelectFieldProps) {
  const id = useId();
  return (
    <FieldFrame label={label} hint={hint} error={error} id={id} className={className}>
      <select
        id={id}
        className="ta-input ta-select"
        aria-invalid={error ? true : undefined}
        aria-describedby={error || hint ? `${id}-msg` : undefined}
        {...rest}
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </FieldFrame>
  );
}

export interface ProgressProps {
  /** 0–1; omit for an indeterminate bar. */
  value?: number | undefined;
  label: string;
  className?: string;
}

/** A thin progress rail. */
export function Progress({ value, label, className }: ProgressProps) {
  const pct = value === undefined ? undefined : Math.round(Math.min(1, Math.max(0, value)) * 100);
  return (
    <div
      className={cx("ta-progress", className)}
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={pct}
      data-indeterminate={pct === undefined ? "" : undefined}
    >
      <span style={pct === undefined ? undefined : { inlineSize: `${pct}%` }} />
    </div>
  );
}
