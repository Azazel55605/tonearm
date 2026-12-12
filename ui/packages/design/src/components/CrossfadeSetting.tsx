import type { Crossfade } from "../sound/types";
import { Checkbox } from "./Form";
import { Slider } from "./Slider";

export interface CrossfadeSettingProps {
  value: Crossfade;
  onChange: (value: Crossfade) => void;
}

/** Settings → Playback: crossfade on or off, and its length. */
export function CrossfadeSetting({ value, onChange }: CrossfadeSettingProps) {
  return (
    <div className="ta-crossfade">
      <Checkbox
        label="Crossfade between tracks"
        hint="Only between tracks that play on their own. Never within an album, or between tracks in different formats."
        checked={value.enabled}
        onChange={(e) => onChange({ ...value, enabled: e.currentTarget.checked })}
      />
      {value.enabled && (
        <div className="ta-crossfade__length">
          <Slider
            label="Crossfade length"
            min={1}
            max={15}
            step={1}
            value={value.seconds}
            valueText={`${value.seconds} seconds`}
            onChange={(seconds) => onChange({ ...value, seconds })}
          />
          <span className="ta-data">{value.seconds} s</span>
        </div>
      )}
    </div>
  );
}
