import { useRef } from "react";
import { GRAPHIC_RANGE_DB, formatDb, formatHz, type EqPreset } from "../sound/types";

export interface GraphicEqProps {
  preset: EqPreset;
  onChange: (preset: EqPreset) => void;
}

/** Ten vertical sliders, ±12 dB in 0.5 dB steps. Double-click or double-tap resets one to 0. */
export function GraphicEq({ preset, onChange }: GraphicEqProps) {
  const lastTap = useRef(new Map<number, number>());
  const set = (i: number, gainDb: number) =>
    onChange({
      ...preset,
      bands: preset.bands.map((b, j) => (j === i ? { ...b, gainDb } : b)),
    });
  return (
    <div className="ta-graphic-eq" role="group" aria-label="Graphic EQ">
      {preset.bands.map((b, i) => (
        <div key={`band${b.freqHz}`} className="ta-graphic-eq__band">
          <span className="ta-graphic-eq__gain ta-data" aria-hidden="true">
            {formatDb(b.gainDb, false).replace(/\.0$/, "")}
          </span>
          <input
            type="range"
            className="ta-graphic-eq__slider"
            min={-GRAPHIC_RANGE_DB}
            max={GRAPHIC_RANGE_DB}
            step={0.5}
            value={b.gainDb}
            aria-label={formatHz(b.freqHz)}
            aria-valuetext={`${formatHz(b.freqHz)}, ${formatDb(b.gainDb)}`}
            onChange={(e) => set(i, Number(e.currentTarget.value))}
            onDoubleClick={() => set(i, 0)}
            onPointerUp={(e) => {
              if (e.pointerType !== "touch") return;
              const last = lastTap.current.get(i) ?? -Infinity;
              if (e.timeStamp - last < 300) set(i, 0);
              lastTap.current.set(i, e.timeStamp);
            }}
          />
          <span className="ta-graphic-eq__freq ta-data" aria-hidden="true">
            {formatHz(b.freqHz).replace(" Hz", "").replace(" kHz", "k")}
          </span>
        </div>
      ))}
    </div>
  );
}
