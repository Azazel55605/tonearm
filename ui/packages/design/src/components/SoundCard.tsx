import { useId } from "react";
import { CROSSFEED_LEVELS, type EqPreset, type OutputSound } from "../sound/types";
import { Button } from "./Button";
import { SelectField } from "./Form";
import { Glass } from "./Glass";
import { Segmented } from "./Segmented";

export interface SoundCardProps {
  outputName: string;
  builtins: EqPreset[];
  presets: EqPreset[];
  value: OutputSound;
  onChange: (value: OutputSound) => void;
  onEdit: () => void;
  /** True when this output's settings change the sound. */
  modified: boolean;
  /** Why the settings don't apply right now, e.g. "Not applied while casting". */
  unavailable?: string | null | undefined;
}

/** EQ and crossfeed for one output, on the Output screen. */
export function SoundCard(props: SoundCardProps) {
  const titleId = useId();
  const options = [
    { value: "", label: "None" },
    ...props.builtins.map((p) => ({ value: p.id, label: p.name })),
    ...props.presets.map((p) => ({ value: p.id, label: p.name })),
  ];
  return (
    <Glass as="section" className="ta-sound-card" aria-labelledby={titleId}>
      <div className="ta-sound-card__head">
        <h2 id={titleId} className="ta-title">
          Sound on {props.outputName}
        </h2>
        {props.modified && <span className="ta-sound-card__state">Modified</span>}
      </div>
      {props.unavailable && <p className="ta-secondary">{props.unavailable}</p>}
      <div className="ta-sound-card__eq">
        <SelectField
          label="EQ"
          value={props.value.preset ?? ""}
          options={options}
          onChange={(e) => props.onChange({ ...props.value, preset: e.target.value || null })}
        />
        <Button variant="glass" disabled={props.value.preset === null} onClick={props.onEdit}>
          Edit
        </Button>
      </div>
      <div className="ta-sound-card__crossfeed">
        <span className="ta-field__label" aria-hidden="true">
          Crossfeed
        </span>
        <Segmented
          label="Crossfeed"
          options={CROSSFEED_LEVELS}
          value={props.value.crossfeed}
          onChange={(crossfeed) => props.onChange({ ...props.value, crossfeed })}
        />
        <p className="ta-field__hint">
          For headphones: blends a little of each channel into the other, so the music sounds less
          like it's inside your head.
        </p>
      </div>
    </Glass>
  );
}
