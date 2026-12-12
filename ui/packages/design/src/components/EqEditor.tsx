import { useRef, useState } from "react";
import { Download, Upload } from "lucide-react";
import { toGraphic } from "../sound/graphic";
import { effectivePreampDb } from "../sound/response";
import { clampPreamp, formatDb, newPresetId, type EqPreset } from "../sound/types";
import { cx } from "../util";
import { BandSheet } from "./BandSheet";
import { BandTable } from "./BandTable";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { EqCurve } from "./EqCurve";
import { Checkbox, TextField } from "./Form";
import { GraphicEq } from "./GraphicEq";
import { Segmented } from "./Segmented";
import { Slider } from "./Slider";

type Mode = "graphic" | "parametric";
const MODES = [
  { value: "graphic", label: "Graphic" },
  { value: "parametric", label: "Parametric" },
] as const;

export interface EqEditorProps {
  preset: EqPreset;
  /** Built-in presets can't change; editing one asks for a name and saves a copy. */
  builtin: boolean;
  /** Phones: a band list with steppers instead of the table, and no dragging. */
  compact?: boolean;
  /** Negotiated PCM rate, when the engine has opened an output. */
  sampleRate?: number | undefined;
  bypass: boolean;
  onBypass: (bypass: boolean) => void;
  /** Every edit of a user preset, as it happens. */
  onChange: (preset: EqPreset) => void;
  /** A new preset (new id and name) to save and select. */
  onSaveAs: (preset: EqPreset) => void;
  onImport: (file: File) => void;
  onExport: () => void;
}

export function EqEditor(props: EqEditorProps) {
  const { preset, builtin, compact = false } = props;
  const [mode, setMode] = useState<Mode>(preset.graphic ? "graphic" : "parametric");
  const [converting, setConverting] = useState(false);
  const [naming, setNaming] = useState<EqPreset | null>(null);
  const [name, setName] = useState("");
  const [selected, setSelected] = useState<number>();
  const file = useRef<HTMLInputElement>(null);

  const askName = (pending: EqPreset) => {
    setName(builtin ? `${preset.name} (my version)` : `${preset.name} copy`);
    setNaming(pending);
  };
  const edit = (next: EqPreset) => (builtin ? askName(next) : props.onChange(next));
  const switchMode = (m: Mode) => {
    if (m === "graphic" && !preset.graphic) setConverting(true);
    else setMode(m);
  };
  const applied = effectivePreampDb(preset, props.sampleRate);

  return (
    <div className={cx("ta-eq-editor", compact && "ta-eq-editor--compact")}>
      <div className="ta-eq-editor__bar">
        <Segmented label="Editor" options={MODES} value={mode} onChange={switchMode} />
        <div className="ta-eq-editor__actions">
          <Button
            variant="glass"
            size="sm"
            icon={<Upload size={16} />}
            onClick={() => file.current?.click()}
          >
            Import…
          </Button>
          <Button variant="glass" size="sm" icon={<Download size={16} />} onClick={props.onExport}>
            Export…
          </Button>
          <Button variant="glass" size="sm" onClick={() => askName(preset)}>
            Save as…
          </Button>
        </div>
        <input
          ref={file}
          type="file"
          accept=".txt,text/plain"
          hidden
          onChange={(e) => {
            const f = e.currentTarget.files?.[0];
            if (f) props.onImport(f);
            e.currentTarget.value = "";
          }}
        />
      </div>
      <EqCurve
        sampleRate={props.sampleRate}
        preset={preset}
        selected={selected}
        onSelect={setSelected}
        onBandChange={
          !compact && mode === "parametric"
            ? (i, band) =>
                edit({ ...preset, bands: preset.bands.map((b, j) => (j === i ? band : b)) })
            : undefined
        }
      />
      {mode === "graphic" ? (
        <GraphicEq preset={preset} onChange={edit} />
      ) : compact ? (
        <BandSheet preset={preset} onChange={edit} />
      ) : (
        <BandTable preset={preset} selected={selected} onSelect={setSelected} onChange={edit} />
      )}
      <div className="ta-eq-editor__preamp">
        <span className="ta-field__label" aria-hidden="true">
          Preamp
        </span>
        <Slider
          label="Preamp"
          min={-24}
          max={24}
          step={0.5}
          value={preset.preampDb}
          valueText={formatDb(preset.preampDb)}
          onChange={(v) => edit({ ...preset, preampDb: clampPreamp(v) })}
        />
        <span className="ta-data">{formatDb(preset.preampDb)}</span>
        <Checkbox
          label="Auto headroom"
          hint="Lowers the preamp by the largest boost, so boosts can't clip."
          checked={preset.autoHeadroom}
          onChange={(e) => edit({ ...preset, autoHeadroom: e.currentTarget.checked })}
        />
        <span className="ta-secondary ta-data">Applied: {formatDb(applied)}</span>
      </div>
      <div className="ta-eq-editor__footer">
        <Button
          variant="ghost"
          size="sm"
          onClick={() =>
            edit({ ...preset, preampDb: 0, bands: preset.bands.map((b) => ({ ...b, gainDb: 0 })) })
          }
        >
          Reset to flat
        </Button>
        <Checkbox
          label="Bypass"
          checked={props.bypass}
          onChange={(e) => props.onBypass(e.currentTarget.checked)}
        />
      </div>

      <Dialog
        open={converting}
        onClose={() => setConverting(false)}
        title="Convert to 10 bands?"
        actions={
          <>
            <Button variant="ghost" onClick={() => setConverting(false)}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={() => {
                props.onSaveAs(toGraphic(preset, props.sampleRate));
                setMode("graphic");
                setConverting(false);
              }}
            >
              Convert
            </Button>
          </>
        }
      >
        <p>The curve will be approximated. The original preset stays as it is.</p>
      </Dialog>

      <Dialog
        open={naming !== null}
        onClose={() => setNaming(null)}
        title="Save preset"
        actions={
          <>
            <Button variant="ghost" onClick={() => setNaming(null)}>
              Cancel
            </Button>
            <Button
              variant="primary"
              disabled={name.trim() === ""}
              onClick={() => {
                if (naming) props.onSaveAs({ ...naming, id: newPresetId(), name: name.trim() });
                setNaming(null);
              }}
            >
              Save
            </Button>
          </>
        }
      >
        {builtin && (
          <p className="ta-secondary">
            Built-in presets stay as they are. Save your changes under a new name.
          </p>
        )}
        <TextField label="Name" value={name} onChange={(e) => setName(e.currentTarget.value)} />
      </Dialog>
    </div>
  );
}
