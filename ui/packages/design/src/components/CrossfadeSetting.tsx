import type { ReactNode } from "react";
import type { Crossfade } from "../sound/types";
import { Checkbox } from "./Form";
import { Slider } from "./Slider";

export const CROSSFADE_SECONDS = { min: 1, max: 15 } as const;

/** What smart fades do, for settings with their own layout. */
export const smartFadeHint =
  "Match the rhythm of the next track when possible. Otherwise use the selected length.";

/** A fade length in words, e.g. "1 second" or "6 seconds". */
export const fadeLength = (seconds: number) => `${seconds} ${seconds === 1 ? "second" : "seconds"}`;

export interface CrossfadeSettingProps {
  value: Crossfade;
  onChange: (value: Crossfade) => void;
  /** Where and when a change applies, under the setting. */
  hint?: ReactNode;
  disabled?: boolean;
  /** Shown while crossfade is on, e.g. why this player can't use it now. */
  children?: ReactNode;
}

/** Crossfade on or off, smart or fixed, and its length. The length and mode stay when it's off. */
export function CrossfadeSetting({
  value,
  onChange,
  hint,
  disabled = false,
  children,
}: CrossfadeSettingProps) {
  return (
    <div className="ta-crossfade">
      <Checkbox
        label="Crossfade between tracks"
        hint="Only between tracks that play on their own. Never within an album, or between tracks in different formats."
        checked={value.enabled}
        disabled={disabled}
        onChange={(e) => onChange({ ...value, enabled: e.currentTarget.checked })}
      />
      {value.enabled && (
        <>
          <Checkbox
            label="Smart fades"
            hint={smartFadeHint}
            checked={value.smart ?? false}
            disabled={disabled}
            onChange={(e) => onChange({ ...value, smart: e.currentTarget.checked })}
          />
          <div className="ta-crossfade__length">
            <span className="ta-secondary">
              {value.smart ? "Maximum overlap" : "Crossfade length"}
            </span>
            <Slider
              label={value.smart ? "Maximum overlap" : "Crossfade length"}
              min={CROSSFADE_SECONDS.min}
              max={CROSSFADE_SECONDS.max}
              step={1}
              value={value.seconds}
              valueText={fadeLength(value.seconds)}
              disabled={disabled}
              onChange={(seconds) => onChange({ ...value, seconds })}
            />
            <span className="ta-data">{value.seconds} s</span>
          </div>
          {children}
        </>
      )}
      {hint && <p className="ta-secondary ta-crossfade__note">{hint}</p>}
    </div>
  );
}
