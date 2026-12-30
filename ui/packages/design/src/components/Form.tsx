import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type InputHTMLAttributes,
  type KeyboardEvent,
  type ReactNode,
  type TextareaHTMLAttributes,
} from "react";
import { Check, ChevronDown } from "lucide-react";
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
  /** Keeps the label for assistive tech only, e.g. in a table with column headings. */
  hideLabel?: boolean | undefined;
}

function FieldFrame({ label, hint, error, id, children, className, hideLabel }: FieldFrameProps) {
  return (
    <div className={cx("ta-field", className)} data-invalid={error ? "" : undefined}>
      <label className={cx("ta-field__label", hideLabel && "ta-visually-hidden")} htmlFor={id}>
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
  /** Keeps the label for assistive tech only, e.g. in a table with column headings. */
  hideLabel?: boolean | undefined;
  hint?: ReactNode;
  error?: string | null | undefined;
}

/** A labelled text input on glass. */
export function TextField({ label, hint, error, className, hideLabel, ...rest }: TextFieldProps) {
  const id = useId();
  return (
    <FieldFrame
      label={label}
      hint={hint}
      error={error}
      id={id}
      className={className}
      hideLabel={hideLabel}
    >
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

export interface TextAreaFieldProps extends Omit<
  TextareaHTMLAttributes<HTMLTextAreaElement>,
  "id"
> {
  label: string;
  hint?: ReactNode;
  error?: string | null | undefined;
}

/** A labelled text input with room for a few sentences. */
export function TextAreaField({ label, hint, error, className, ...rest }: TextAreaFieldProps) {
  const id = useId();
  return (
    <FieldFrame label={label} hint={hint} error={error} id={id} className={className}>
      <textarea
        id={id}
        className="ta-input"
        rows={4}
        aria-invalid={error ? true : undefined}
        aria-describedby={error || hint ? `${id}-msg` : undefined}
        {...rest}
      />
    </FieldFrame>
  );
}

export interface SelectOption {
  value: string;
  label: string;
}

export interface SelectFieldProps {
  label: string;
  /** Keeps the label for assistive tech only, e.g. in a table with column headings. */
  hideLabel?: boolean | undefined;
  hint?: ReactNode;
  error?: string | null | undefined;
  options: SelectOption[];
  value?: string | undefined;
  defaultValue?: string | undefined;
  /** Called with the chosen value, shaped like a change event. */
  onChange?: ((e: { target: { value: string } }) => void) | undefined;
  disabled?: boolean | undefined;
  className?: string | undefined;
}

/** The list's tallest size (18rem) at the default root font size. */
const LIST_MAX = 288;

/**
 * Opens the list above the field when the space below, inside the nearest
 * clipping container, is too short and there is more room above.
 */
function placement(el: HTMLElement | null): "below" | "above" {
  if (!el || typeof window === "undefined") return "below";
  const field = el.getBoundingClientRect();
  let top = 0;
  let bottom = window.innerHeight;
  for (let p = el.parentElement; p; p = p.parentElement) {
    const { overflowY } = getComputedStyle(p);
    if (overflowY !== "visible") {
      const box = p.getBoundingClientRect();
      top = Math.max(top, box.top);
      bottom = Math.min(bottom, box.bottom);
    }
  }
  const below = bottom - field.bottom;
  const above = field.top - top;
  return below < LIST_MAX && above > below ? "above" : "below";
}

/** Puts an open list beside its field in the window, on the side with room. */
function fitList(list: HTMLElement, field: HTMLElement) {
  const gap = 4;
  const edge = 8;
  const box = field.getBoundingClientRect();
  const below = window.innerHeight - box.bottom - gap - edge;
  const above = box.top - gap - edge;
  const up = below < Math.min(LIST_MAX, list.scrollHeight) && above > below;
  const { style } = list;
  style.minInlineSize = `${box.width}px`;
  style.maxBlockSize = `${Math.max(80, Math.min(LIST_MAX, up ? above : below))}px`;
  style.top = up ? "auto" : `${box.bottom + gap}px`;
  style.bottom = up ? `${window.innerHeight - box.top + gap}px` : "auto";
  style.right = "auto";
  style.left = `${Math.max(edge, Math.min(box.left, window.innerWidth - list.offsetWidth - edge))}px`;
}

/**
 * A labelled select drawn in the design language: a button that opens a glass
 * list. Keyboard: arrows, Home/End and typing a letter move; Enter or Space
 * choose; Escape closes. Follows the ARIA "select-only combobox" pattern.
 */
export function SelectField({
  label,
  hint,
  error,
  options,
  value,
  defaultValue,
  onChange,
  disabled,
  className,
  hideLabel,
}: SelectFieldProps) {
  const id = useId();
  const listId = `${id}-list`;
  const [own, setOwn] = useState(defaultValue ?? options[0]?.value ?? "");
  const current = value ?? own;
  const selected = Math.max(
    0,
    options.findIndex((o) => o.value === current),
  );
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(selected);
  const root = useRef<HTMLDivElement>(null);
  const typed = useRef({ text: "", at: 0 });

  useEffect(() => {
    if (!open) return;
    const close = (e: PointerEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", close);
    return () => document.removeEventListener("pointerdown", close);
  }, [open]);

  const [place, setPlace] = useState<"below" | "above">("below");
  const list = useRef<HTMLUListElement>(null);
  const show = () => {
    setActive(selected);
    setPlace(placement(root.current));
    setOpen(true);
  };
  useLayoutEffect(() => {
    const el = list.current;
    const field = root.current;
    if (!open || !el || !field) return;
    if (!el.showPopover) {
      // An older web view: bring a list that opened below into view when its container scrolls.
      if (place === "below") el.scrollIntoView?.({ block: "nearest" });
      return;
    }
    // Set here, not in the markup: without popover support the attribute could only hide the list.
    el.popover = "manual";
    el.showPopover();
    fitList(el, field);
    const follow = (e: Event) => {
      if (e.target !== el) fitList(el, field);
    };
    window.addEventListener("scroll", follow, true);
    window.addEventListener("resize", follow);
    return () => {
      window.removeEventListener("scroll", follow, true);
      window.removeEventListener("resize", follow);
      if (el.isConnected && el.matches(":popover-open")) el.hidePopover();
    };
  }, [open, place]);
  // Keep the option the keyboard is on in sight in a long list.
  useEffect(() => {
    const el = list.current;
    const option = open ? el?.children[active] : undefined;
    if (!el || !(option instanceof HTMLElement)) return;
    const top = option.offsetTop;
    const bottom = top + option.offsetHeight;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (bottom > el.scrollTop + el.clientHeight) el.scrollTop = bottom - el.clientHeight;
  }, [open, active]);
  const choose = (i: number) => {
    const o = options[i];
    setOpen(false);
    if (!o) return;
    if (value === undefined) setOwn(o.value);
    if (o.value !== current) onChange?.({ target: { value: o.value } });
  };

  const onKeyDown = (e: KeyboardEvent<HTMLButtonElement>) => {
    const last = options.length - 1;
    const move = (i: number) => {
      e.preventDefault();
      if (open) setActive(Math.min(last, Math.max(0, i)));
      else show();
    };
    switch (e.key) {
      case "ArrowDown":
        return move(active + 1);
      case "ArrowUp":
        return move(active - 1);
      case "Home":
        return move(0);
      case "End":
        return move(last);
      case "Enter":
      case " ":
        e.preventDefault();
        if (open) choose(active);
        else show();
        return;
      case "Escape":
        if (open) {
          e.preventDefault();
          setOpen(false);
        }
        return;
      case "Tab":
        if (open) choose(active);
        return;
      default:
        if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
          // Type-ahead: jump to the first option starting with what was typed.
          const now = Date.now();
          const t = typed.current;
          t.text = now - t.at > 700 ? e.key.toLowerCase() : t.text + e.key.toLowerCase();
          t.at = now;
          const hit = options.findIndex((o) => o.label.toLowerCase().startsWith(t.text));
          if (hit >= 0) {
            if (open) setActive(hit);
            else choose(hit);
          }
        }
    }
  };

  return (
    <FieldFrame
      label={label}
      hint={hint}
      error={error}
      id={id}
      className={className}
      hideLabel={hideLabel}
    >
      <div
        className="ta-select"
        ref={root}
        data-open={open ? "" : undefined}
        data-place={place === "above" ? "above" : undefined}
      >
        <button
          id={id}
          type="button"
          role="combobox"
          className="ta-input ta-select__button"
          aria-haspopup="listbox"
          aria-expanded={open}
          aria-controls={listId}
          aria-activedescendant={open ? `${id}-opt-${active}` : undefined}
          aria-invalid={error ? true : undefined}
          aria-describedby={error || hint ? `${id}-msg` : undefined}
          disabled={disabled}
          onClick={() => (open ? setOpen(false) : show())}
          onKeyDown={onKeyDown}
        >
          <span className="ta-select__value">{options[selected]?.label}</span>
          <ChevronDown size={16} aria-hidden="true" className="ta-select__chevron" />
        </button>
        <ul
          ref={list}
          id={listId}
          role="listbox"
          aria-labelledby={id}
          className="ta-select__list ta-glass"
          data-level="thick"
          hidden={!open}
        >
          {options.map((o, i) => (
            <li
              key={o.value}
              id={`${id}-opt-${i}`}
              role="option"
              aria-selected={i === selected}
              data-active={i === active ? "" : undefined}
              className="ta-select__option"
              onPointerEnter={() => setActive(i)}
              onPointerDown={(e) => e.preventDefault()}
              onClick={() => choose(i)}
            >
              <span>{o.label}</span>
              {i === selected && <Check size={14} aria-hidden="true" />}
            </li>
          ))}
        </ul>
      </div>
    </FieldFrame>
  );
}

export interface CheckboxProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "type"> {
  label: ReactNode;
  /** A sentence under the label. */
  hint?: ReactNode;
}

/** A checkbox drawn in the design language, with a label and optional hint. */
export function Checkbox({ label, hint, className, ...rest }: CheckboxProps) {
  return (
    <label className={cx("ta-check", className)}>
      <input type="checkbox" className="ta-check__input" {...rest} />
      <span className="ta-check__box" aria-hidden="true">
        <Check size={14} />
      </span>
      <span className="ta-check__text">
        <span>{label}</span>
        {hint && <span className="ta-check__hint">{hint}</span>}
      </span>
    </label>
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
