import { useId, useRef, type ReactNode } from "react";
import type { Normalization } from "../sound/types";
import { Checkbox } from "./Form";
import { Segmented } from "./Segmented";
import { Slider } from "./Slider";

export const TARGET_LUFS = { min: -23, max: -10 } as const;

const modes = [
  { value: "off", label: "Off" },
  { value: "track", label: "Track" },
  { value: "album", label: "Album" },
  { value: "auto", label: "Auto" },
] as const;

const sources = [
  { value: "measured", label: "Measured" },
  { value: "replayGain", label: "ReplayGain" },
] as const;

const explained: Record<Normalization["mode"], string> = {
  off: "Plays every track at its own level.",
  track: "Brings every track to the same loudness.",
  album: "Brings every album to the same loudness and keeps the differences within it.",
  auto: "Album levels while an album plays in order, track levels otherwise.",
};

/** A loudness in LUFS with a real minus sign, e.g. "−18 LUFS". */
export const lufs = (value: number) => `${value < 0 ? "−" : ""}${Math.abs(value)} LUFS`;

/** A gain a player applies, e.g. "−6.02 dB, album levels, measured". */
export function appliedGain(gain: {
  mode: "track" | "album";
  source: "measured" | "replayGain";
  gainMilliDb: number;
  peakLimited: boolean;
}) {
  const db = Math.abs(gain.gainMilliDb / 1000).toFixed(2);
  const sign = gain.gainMilliDb > 0 ? "+" : gain.gainMilliDb < 0 ? "−" : "";
  return [
    `${sign}${db} dB`,
    `${gain.mode} levels`,
    gain.source === "replayGain" ? "ReplayGain" : "measured",
    gain.peakLimited && "held back by peak protection",
  ]
    .filter(Boolean)
    .join(", ");
}

export interface NormalizationSettingProps {
  value: Normalization;
  /** A finished change, to save. */
  onChange: (value: Normalization) => void;
  /**
   * While the target slider moves, to hear it before saving. The change is finished
   * with `onChange` once the slider is let go. Without it, every step is `onChange`.
   */
  onPreview?: (value: Normalization) => void;
  /** Where and when a change applies, under the explanation. */
  hint?: ReactNode;
  disabled?: boolean;
  /** Shown while normalization is on, e.g. measuring progress. */
  children?: ReactNode;
}

/** Loudness normalization: the mode, and while it's on, its source, target and peak protection. */
export function NormalizationSetting({
  value,
  onChange,
  onPreview,
  hint,
  disabled = false,
  children,
}: NormalizationSettingProps) {
  const heading = useId();
  // The target being previewed, saved when the slider is let go.
  const moving = useRef<Normalization | null>(null);
  const finish = () => {
    if (moving.current) onChange(moving.current);
    moving.current = null;
  };
  const on = value.mode !== "off";
  return (
    <section className="ta-normalization" aria-labelledby={heading}>
      <div className="ta-normalization__head">
        <div>
          <h3 id={heading} className="ta-label">
            Loudness normalization
          </h3>
          <p className="ta-secondary">{explained[value.mode]}</p>
        </div>
        <Segmented
          label="Loudness normalization"
          options={modes}
          value={value.mode}
          disabled={disabled}
          // Source, target and peak protection stay as they were for next time.
          onChange={(mode) => onChange({ ...value, mode })}
        />
      </div>
      {on && (
        <>
          <div className="ta-room-row">
            <span className="ta-secondary">Prefer</span>
            <Segmented
              label="Preferred levels"
              options={sources}
              value={value.source}
              disabled={disabled}
              onChange={(source) => onChange({ ...value, source })}
            />
          </div>
          <p className="ta-secondary ta-normalization__note">
            {value.source === "measured"
              ? "Uses levels Tonearm measured, or ReplayGain tags where there are none."
              : "Uses ReplayGain tags, or levels Tonearm measured where there are none."}
          </p>
          <div className="ta-room-row">
            <span className="ta-secondary">Target</span>
            <Slider
              label="Target loudness"
              min={TARGET_LUFS.min}
              max={TARGET_LUFS.max}
              value={value.targetLufs}
              valueText={`${lufs(value.targetLufs)}, louder towards ${lufs(TARGET_LUFS.max)}`}
              disabled={disabled}
              onChange={(targetLufs) => {
                const next = { ...value, targetLufs };
                if (onPreview) {
                  moving.current = next;
                  onPreview(next);
                } else onChange(next);
              }}
              onPointerUp={finish}
              onLostPointerCapture={finish}
              onKeyUp={finish}
              onBlur={finish}
            />
            <span className="ta-data">{lufs(value.targetLufs)}</span>
          </div>
          <Checkbox
            label="Peak protection"
            hint="Keeps the loudest known peak 1 dB below full scale. Tracks without a known peak are only turned down."
            checked={value.peakProtection}
            disabled={disabled}
            onChange={(e) => onChange({ ...value, peakProtection: e.currentTarget.checked })}
          />
          <p className="ta-secondary ta-normalization__note">
            Changing the level changes the samples, so playback is no longer bit-perfect and casting
            can need a conversion. Signal Path shows what is applied.
          </p>
          {children}
        </>
      )}
      {hint && <p className="ta-secondary ta-normalization__note">{hint}</p>}
    </section>
  );
}
