import { useState } from "react";
import { Minus, Plus } from "lucide-react";
import {
  BAND_KINDS,
  MAX_BANDS,
  clampBand,
  formatDb,
  formatHz,
  type EqBand,
  type EqPreset,
} from "../sound/types";
import { Button, IconButton } from "./Button";
import { Dialog } from "./Dialog";
import { Segmented } from "./Segmented";

const SIXTH_OCTAVE = Math.pow(2, 1 / 6);
const kindLabel = (k: EqBand["kind"]) => BAND_KINDS.find((o) => o.value === k)?.label ?? k;

function Stepper(props: {
  label: string;
  value: string;
  onLower: () => void;
  onRaise: () => void;
}) {
  const name = props.label.toLowerCase();
  return (
    <div className="ta-stepper" role="group" aria-label={props.label}>
      <span className="ta-stepper__label">{props.label}</span>
      <IconButton label={`Lower ${name}`} icon={<Minus size={16} />} onClick={props.onLower} />
      <output className="ta-stepper__value ta-data">{props.value}</output>
      <IconButton label={`Raise ${name}`} icon={<Plus size={16} />} onClick={props.onRaise} />
    </div>
  );
}

export interface BandSheetProps {
  preset: EqPreset;
  onChange: (preset: EqPreset) => void;
}

/** Phones: the parametric bands as a list; a band opens a sheet with steppers. */
export function BandSheet({ preset, onChange }: BandSheetProps) {
  const [open, setOpen] = useState<number | null>(null);
  const band = open === null ? undefined : preset.bands[open];
  const setBand = (patch: Partial<EqBand>) => {
    if (open === null || !band) return;
    onChange({
      ...preset,
      bands: preset.bands.map((b, j) => (j === open ? clampBand({ ...b, ...patch }) : b)),
    });
  };
  const round = (v: number, step: number) => Math.round(v / step) * step;
  return (
    <div className="ta-band-sheet">
      <ul className="ta-band-sheet__list" aria-label="Bands">
        {preset.bands.map((b, i) => (
          <li key={`band${i}`}>
            <button
              type="button"
              className="ta-band-sheet__row"
              aria-label={`${i + 1} · ${kindLabel(b.kind)} · ${formatHz(b.freqHz)} · ${formatDb(b.gainDb)}`}
              onClick={() => setOpen(i)}
            >
              <span className="ta-data">{i + 1}</span>
              <span>{kindLabel(b.kind)}</span>
              <span className="ta-data">{formatHz(b.freqHz)}</span>
              <span className="ta-data">{formatDb(b.gainDb)}</span>
            </button>
          </li>
        ))}
      </ul>
      {preset.bands.length < MAX_BANDS && (
        <Button
          variant="glass"
          size="sm"
          icon={<Plus size={16} />}
          onClick={() => {
            onChange({
              ...preset,
              bands: [...preset.bands, { kind: "peak", freqHz: 1000, gainDb: 0, q: 1 }],
            });
            setOpen(preset.bands.length);
          }}
        >
          Add band
        </Button>
      )}
      <Dialog
        open={band !== undefined}
        onClose={() => setOpen(null)}
        title={`Band ${(open ?? 0) + 1}`}
        variant="sheet"
        actions={
          <>
            <Button
              variant="ghost"
              onClick={() => {
                onChange({ ...preset, bands: preset.bands.filter((_, j) => j !== open) });
                setOpen(null);
              }}
            >
              Remove band
            </Button>
            <Button variant="primary" onClick={() => setOpen(null)}>
              Done
            </Button>
          </>
        }
      >
        {band && (
          <div className="ta-band-sheet__edit">
            <Segmented
              label="Type"
              options={BAND_KINDS}
              value={band.kind}
              onChange={(kind) => setBand({ kind })}
            />
            <Stepper
              label="Frequency"
              value={formatHz(band.freqHz)}
              onLower={() => setBand({ freqHz: Math.round(band.freqHz / SIXTH_OCTAVE) })}
              onRaise={() => setBand({ freqHz: Math.round(band.freqHz * SIXTH_OCTAVE) })}
            />
            <Stepper
              label="Gain"
              value={formatDb(band.gainDb)}
              onLower={() => setBand({ gainDb: round(band.gainDb - 0.5, 0.1) })}
              onRaise={() => setBand({ gainDb: round(band.gainDb + 0.5, 0.1) })}
            />
            <Stepper
              label="Q"
              value={band.q.toFixed(2)}
              onLower={() => setBand({ q: round(band.q - 0.1, 0.01) })}
              onRaise={() => setBand({ q: round(band.q + 0.1, 0.01) })}
            />
          </div>
        )}
      </Dialog>
    </div>
  );
}
