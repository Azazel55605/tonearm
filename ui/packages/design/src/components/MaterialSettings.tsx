import {
  updateMaterials,
  useMaterials,
  useSystemReducedTransparency,
  type GlowLevel,
  type Theme,
} from "../materials";
import { Advanced } from "./Advanced";
import { Artwork } from "./Artwork";
import { Checkbox, SelectField } from "./Form";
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

export function MaterialSettings({
  artUrl,
  miniPlayer = false,
  playerBar = false,
}: {
  artUrl?: string | undefined;
  /** The app has a desktop mini player, so its glow can be turned off on its own. */
  miniPlayer?: boolean;
  /** The app has the desktop player bar, which can take the glow too. */
  playerBar?: boolean;
}) {
  const {
    theme,
    artworkTheme,
    glass,
    grain,
    grainStrength,
    transparency,
    motionTilt,
    glow,
    miniGlow,
    barGlow,
  } = useMaterials();
  const systemReduced = useSystemReducedTransparency();
  // Only phones and tablets have motion sensors worth offering.
  const touch =
    typeof window !== "undefined" &&
    "DeviceOrientationEvent" in window &&
    !!window.matchMedia?.("(pointer: coarse)").matches;
  return (
    <Glass as="section" className="ta-material-settings" aria-label="Theme and surfaces">
      <h2 className="ta-title">Theme and surfaces</h2>
      <div className="ta-material-settings__groups">
        <div>
          <div
            className="ta-material-preview"
            role="img"
            aria-label="Preview of overlapping glass over album artwork"
          >
            <Artwork
              src={artUrl}
              seed="tonearm-server"
              alt=""
              className="ta-material-preview__art"
            />
            <Glass level="regular" flat />
            <Glass level="thin" flat />
          </div>
          <SelectField
            label="Theme"
            options={[
              { value: "dark", label: "Dark" },
              { value: "light", label: "Light (cream)" },
              { value: "system", label: "Match system" },
            ]}
            value={theme}
            onChange={(e) => updateMaterials({ theme: e.target.value as Theme })}
          />
          <Checkbox
            label="Match theme to album artwork"
            hint="Light or dark to suit the cover. Without a cover, the theme above applies."
            checked={artworkTheme}
            onChange={(e) => updateMaterials({ artworkTheme: e.currentTarget.checked })}
          />
          <SelectField
            label="Glow behind the cover"
            options={[
              { value: "off", label: "Off" },
              { value: "subtle", label: "Subtle" },
              { value: "lively", label: "Lively" },
            ]}
            value={glow}
            onChange={(e) => updateMaterials({ glow: e.target.value as GlowLevel })}
          />
          {miniPlayer && glow !== "off" && (
            <Checkbox
              label="Also in the mini player"
              hint="The cover lights the mini player too."
              checked={miniGlow}
              onChange={(e) => updateMaterials({ miniGlow: e.currentTarget.checked })}
            />
          )}
          {playerBar && glow !== "off" && (
            <Checkbox
              label="Also in the player bar"
              hint="The cover lights the bar at the bottom of the window."
              checked={barGlow}
              onChange={(e) => updateMaterials({ barGlow: e.currentTarget.checked })}
            />
          )}
        </div>
        <Advanced>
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
          {touch && (
            <Checkbox
              label="Tilt the cover with your phone"
              hint="In Now playing, the cover leans as you move your phone."
              checked={motionTilt}
              onChange={(e) => updateMaterials({ motionTilt: e.currentTarget.checked })}
            />
          )}
        </Advanced>
      </div>
    </Glass>
  );
}
