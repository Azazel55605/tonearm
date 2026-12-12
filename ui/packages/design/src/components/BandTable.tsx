import { Plus, X } from "lucide-react";
import {
  BAND_KINDS,
  MAX_BANDS,
  clampBand,
  type BandKind,
  type EqBand,
  type EqPreset,
} from "../sound/types";
import { Button, IconButton } from "./Button";
import { SelectField, TextField } from "./Form";

export interface BandTableProps {
  preset: EqPreset;
  selected?: number | undefined;
  onSelect?: ((index: number) => void) | undefined;
  onChange: (preset: EqPreset) => void;
}

function NumberCell(props: {
  label: string;
  value: number;
  step: number;
  onCommit: (v: number) => void;
}) {
  const commit = (raw: string) => {
    const v = Number(raw);
    if (raw.trim() !== "" && Number.isFinite(v) && v !== props.value) props.onCommit(v);
  };
  return (
    <TextField
      // Remount when the value changes elsewhere (dragging a dot), so the field shows it.
      key={props.value}
      label={props.label}
      hideLabel
      type="number"
      inputMode="decimal"
      step={props.step}
      defaultValue={String(props.value)}
      className="ta-band-table__number"
      onBlur={(e) => commit(e.currentTarget.value)}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit(e.currentTarget.value);
      }}
    />
  );
}

/** The parametric EQ as a table: type, frequency, gain and Q per band. */
export function BandTable({ preset, selected, onSelect, onChange }: BandTableProps) {
  const setBand = (i: number, patch: Partial<EqBand>) =>
    onChange({
      ...preset,
      bands: preset.bands.map((b, j) => (j === i ? clampBand({ ...b, ...patch }) : b)),
    });
  return (
    <div className="ta-band-table">
      <table>
        <thead>
          <tr>
            <th scope="col">#</th>
            <th scope="col">Type</th>
            <th scope="col">Frequency (Hz)</th>
            <th scope="col">Gain (dB)</th>
            <th scope="col">Q</th>
            <th scope="col">
              <span className="ta-visually-hidden">Remove</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {preset.bands.map((b, i) => (
            <tr
              key={`band${i}`}
              data-selected={i === selected || undefined}
              onFocus={() => onSelect?.(i)}
            >
              <td className="ta-data">{i + 1}</td>
              <td>
                <SelectField
                  label={`Band ${i + 1} type`}
                  hideLabel
                  value={b.kind}
                  options={[...BAND_KINDS]}
                  onChange={(e) => setBand(i, { kind: e.target.value as BandKind })}
                />
              </td>
              <td>
                <NumberCell
                  label={`Band ${i + 1} frequency in Hz`}
                  value={b.freqHz}
                  step={1}
                  onCommit={(freqHz) => setBand(i, { freqHz })}
                />
              </td>
              <td>
                <NumberCell
                  label={`Band ${i + 1} gain in dB`}
                  value={b.gainDb}
                  step={0.1}
                  onCommit={(gainDb) => setBand(i, { gainDb })}
                />
              </td>
              <td>
                <NumberCell
                  label={`Band ${i + 1} Q`}
                  value={b.q}
                  step={0.01}
                  onCommit={(q) => setBand(i, { q })}
                />
              </td>
              <td>
                <IconButton
                  label={`Remove band ${i + 1}`}
                  icon={<X size={16} />}
                  variant="ghost"
                  size="sm"
                  onClick={() =>
                    onChange({ ...preset, bands: preset.bands.filter((_, j) => j !== i) })
                  }
                />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {preset.bands.length < MAX_BANDS && (
        <Button
          variant="glass"
          size="sm"
          icon={<Plus size={16} />}
          onClick={() =>
            onChange({
              ...preset,
              bands: [...preset.bands, { kind: "peak", freqHz: 1000, gainDb: 0, q: 1 }],
            })
          }
        >
          Add band
        </Button>
      )}
    </div>
  );
}
