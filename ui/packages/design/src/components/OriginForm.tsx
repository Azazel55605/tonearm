/** Placing an artist by hand: a place, its coordinates and where that comes from. */
import { useState, type ReactNode } from "react";
import type { OriginPin } from "../types/exploration";
import { Button } from "./Button";
import { TextField } from "./Form";

export interface OriginDraft {
  label: string;
  latitude: string;
  longitude: string;
  source: string;
}
export const originDraft = (pin: Partial<OriginPin> | null): OriginDraft => ({
  label: pin?.label ?? "",
  latitude: pin?.latitude?.toString() ?? "",
  longitude: pin?.longitude?.toString() ?? "",
  source: pin?.source ?? "",
});

const degrees = (text: string, limit: number) => {
  const t = text.trim().replace(",", ".").replace("−", "-");
  const v = /^-?\d+(\.\d+)?$/.test(t) ? Number(t) : NaN;
  return Math.abs(v) <= limit ? v : null;
};

/** The pin a draft describes, or null while something is missing. */
export function originOf(draft: OriginDraft): OriginPin | null {
  const label = draft.label.trim();
  const source = draft.source.trim();
  const latitude = degrees(draft.latitude, 90);
  const longitude = degrees(draft.longitude, 180);
  if (!label || !source || label.length > 192 || source.length > 192) return null;
  return latitude === null || longitude === null ? null : { label, source, latitude, longitude };
}

export function OriginForm({
  value,
  onChange,
  busy = false,
  onSave,
  onReset,
  children,
}: {
  value: OriginDraft;
  onChange: (next: OriginDraft) => void;
  busy?: boolean;
  onSave: (pin: OriginPin) => void;
  /** Clears a saved place. Left out when there is none. */
  onReset?: (() => void) | undefined;
  /** Shown above the buttons, e.g. an error. */
  children?: ReactNode;
}) {
  const [tried, setTried] = useState(false);
  const pin = originOf(value);
  const missing = (bad: boolean, text: string) => (tried && bad ? text : undefined);
  const field = (key: keyof OriginDraft) => ({
    value: value[key],
    disabled: busy,
    onChange: (e: { target: { value: string } }) => onChange({ ...value, [key]: e.target.value }),
  });
  return (
    <form
      className="ta-origin-form"
      onSubmit={(e) => {
        e.preventDefault();
        setTried(true);
        if (pin) onSave(pin);
      }}
    >
      <TextField
        label="Place"
        maxLength={192}
        placeholder="Vienna, Austria"
        error={missing(!value.label.trim(), "Enter the place’s name.")}
        {...field("label")}
      />
      <div className="ta-origin-form__at">
        <TextField
          label="Latitude"
          inputMode="text"
          placeholder="48.21"
          error={missing(degrees(value.latitude, 90) === null, "Enter a number from −90 to 90.")}
          {...field("latitude")}
        />
        <TextField
          label="Longitude"
          inputMode="text"
          placeholder="16.37"
          error={missing(
            degrees(value.longitude, 180) === null,
            "Enter a number from −180 to 180.",
          )}
          {...field("longitude")}
        />
      </div>
      <TextField
        label="Source"
        maxLength={192}
        placeholder="Album booklet"
        hint="Where this comes from. It’s shown with the place."
        error={missing(!value.source.trim(), "Say where this comes from.")}
        {...field("source")}
      />
      {children}
      <div className="ta-origin-form__actions">
        <Button type="submit" variant="primary" disabled={busy}>
          Save place
        </Button>
        {onReset && (
          <Button variant="ghost" disabled={busy} onClick={onReset}>
            Remove place
          </Button>
        )}
      </div>
    </form>
  );
}
