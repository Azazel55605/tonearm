import { updateMaterials, useMaterials, useSystemReducedTransparency } from "../materials";
import { Artwork } from "./Artwork";
import { Checkbox } from "./Form";
import { Glass } from "./Glass";
import { Slider } from "./Slider";

export function MaterialSettings({ artUrl }: { artUrl?: string | undefined }) {
  const { glass, grain, transparency } = useMaterials();
  const systemReduced = useSystemReducedTransparency();
  return (
    <Glass as="section" className="ta-material-settings" aria-label="Advanced materials">
      <h2 className="ta-title">Advanced materials</h2>
      <div
        className="ta-material-preview"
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
      <div className="ta-material-settings__transparency">
        <div>
          <span>Glass transparency</span>
          <span className="ta-data">{transparency}%</span>
        </div>
        <Slider
          label="Glass transparency"
          value={transparency}
          max={100}
          disabled={!glass || systemReduced}
          valueText={transparency + "%"}
          onChange={(value) => updateMaterials({ transparency: value })}
        />
      </div>
      <Checkbox
        label="Fine grain"
        hint="Add a fine texture to surfaces and the background."
        checked={grain}
        onChange={(e) => updateMaterials({ grain: e.currentTarget.checked })}
      />
    </Glass>
  );
}
