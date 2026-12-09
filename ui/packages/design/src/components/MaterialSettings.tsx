import { updateMaterials, useMaterials, useSystemReducedTransparency } from "../materials";
import { Artwork } from "./Artwork";
import { Checkbox } from "./Form";
import { Glass } from "./Glass";
import { Slider } from "./Slider";

function MaterialRange({
  label,
  value,
  disabled,
  onChange,
}: {
  label: string;
  value: number;
  disabled: boolean;
  onChange: (value: number) => void;
}) {
  return (
    <div className="ta-material-settings__range">
      <div>
        <span>{label}</span>
        <span className="ta-data">{value}%</span>
      </div>
      <Slider
        label={label}
        value={value}
        max={100}
        disabled={disabled}
        valueText={value + "%"}
        onChange={onChange}
      />
    </div>
  );
}

export function MaterialSettings({ artUrl }: { artUrl?: string | undefined }) {
  const { glass, grain, grainStrength, transparency } = useMaterials();
  const systemReduced = useSystemReducedTransparency();
  return (
    <Glass as="section" className="ta-material-settings" aria-label="Advanced materials">
      <h2 className="ta-title">Advanced materials</h2>
      <div
        className="ta-material-preview ta-grained"
        role="img"
        aria-label="Preview of overlapping glass over album artwork"
      >
        <Artwork src={artUrl} seed="tonearm-server" alt="" className="ta-material-preview__art" />
        <Glass level="regular" flat />
        <Glass level="thin" flat />
      </div>
      <Checkbox
        label="Glass surfaces"
        checked={glass}
        onChange={(e) => updateMaterials({ glass: e.currentTarget.checked })}
      />
      {systemReduced && (
        <p className="ta-secondary">
          Your system’s reduced transparency setting keeps surfaces opaque.
        </p>
      )}
      <MaterialRange
        label="Glass transparency"
        value={transparency}
        disabled={!glass || systemReduced}
        onChange={(value) => updateMaterials({ transparency: value })}
      />
      <Checkbox
        label="Fine grain"
        hint="Add a fine texture to surfaces and the background."
        checked={grain}
        onChange={(e) => updateMaterials({ grain: e.currentTarget.checked })}
      />
      <MaterialRange
        label="Grain strength"
        value={grainStrength}
        disabled={!grain}
        onChange={(value) => updateMaterials({ grainStrength: value })}
      />
    </Glass>
  );
}
