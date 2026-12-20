/** Controls for one ambient sound: its three presets, its settings and Reset. */
import { useState } from "react";
import { RotateCcw, SlidersHorizontal, Volume2, VolumeX, X } from "lucide-react";
import { Button, Checkbox, IconButton, SelectField, Slider } from "@tonearm/design";
import { soundCover } from "./AmbientPicker";
import type { AmbientCatalogue, AmbientSettings, NoiseSettings, SoundDefinition } from "./bridge";
import {
  CONTROLS,
  NOISE_CONTROLS,
  canonical,
  colourText,
  complete,
  cutHz,
  cutPosition,
  cutText,
  layerName,
  omit,
  valuesOf,
  type Control,
  type Layer,
  type SoundEntry,
} from "./ambientMix";

export const HEADPHONES_NOTE = "Use headphones to hear separate tones in each ear.";

/** A value with its unit: "54%", "12 s", "220 Hz". */
export const withUnit = (value: number, unit?: string) =>
  !unit ? String(value) : unit === "%" ? `${value}%` : `${value} ${unit}`;

/** A labelled slider with its value. */
export function Amount({
  label,
  value,
  min = 0,
  max = 100,
  unit,
  text,
  onChange,
  disabled,
}: {
  label: string;
  value: number;
  min?: number | undefined;
  max?: number | undefined;
  unit?: string | undefined;
  text?: string | undefined;
  onChange: (v: number) => void;
  disabled?: boolean | undefined;
}) {
  const shown = text ?? withUnit(value, unit);
  return (
    <div className="app-ambient__control">
      <span className="app-ambient__control-name">{label}</span>
      <Slider
        label={label}
        min={min}
        max={max}
        value={value}
        valueText={shown}
        disabled={disabled}
        onChange={(v) => onChange(Math.round(v))}
      />
      <span className="ta-data app-ambient__value">{shown}</span>
    </div>
  );
}

export function Controls({
  controls,
  values,
  onChange,
}: {
  controls: Control[];
  values: Record<string, unknown>;
  onChange: (key: string, value: number | string) => void;
}) {
  return (
    <>
      {controls.map((c) =>
        c.kind === "choice" ? (
          <SelectField
            key={c.key}
            label={c.label}
            // Wire values stay strings, e.g. a record speed of "33".
            value={String(values[c.key])}
            options={c.options.map(([value, label]) => ({ value, label }))}
            onChange={(e) => onChange(c.key, e.target.value)}
          />
        ) : c.when && !c.when(values) ? null : (
          <Amount
            key={c.key}
            label={c.label}
            value={Number(values[c.key])}
            min={c.min}
            max={c.max}
            unit={c.unit}
            onChange={(v) => onChange(c.key, v)}
          />
        ),
      )}
    </>
  );
}

function NoiseControls({
  layer,
  value,
  onChange,
}: {
  layer: "white" | "pink" | "brown";
  value: NoiseSettings;
  onChange: (next: NoiseSettings) => void;
}) {
  const set = (change: Partial<NoiseSettings>) => onChange({ ...value, ...change });
  // The colour slider remembers where it was while the layer's own colour is used.
  const natural = { white: 0, pink: 50, brown: 100 }[layer];
  const [lastColour, setLastColour] = useState(value.colour ?? natural);
  const both = value.lowCutHz > 0 && value.highCutHz > 0;
  return (
    <>
      <Checkbox
        label="Use its own colour"
        hint={`${layerName[layer]} as it is. Turn off to make it brighter or darker.`}
        checked={value.colour === null}
        onChange={(e) => set({ colour: e.target.checked ? null : lastColour })}
      />
      {value.colour !== null && (
        <Amount
          label="Colour"
          value={value.colour}
          text={colourText(value.colour)}
          onChange={(colour) => {
            setLastColour(colour);
            set({ colour });
          }}
        />
      )}
      <Amount
        label="Low cut"
        value={cutPosition(value.lowCutHz)}
        text={cutText(value.lowCutHz)}
        onChange={(p) => set({ lowCutHz: cutHz(p) })}
      />
      <Amount
        label="High cut"
        value={cutPosition(value.highCutHz)}
        text={cutText(value.highCutHz)}
        onChange={(p) => set({ highCutHz: cutHz(p) })}
      />
      {both && value.lowCutHz >= value.highCutHz && (
        <p className="app-error" role="alert">
          The low cut must be lower than the high cut.
        </p>
      )}
      <Controls
        controls={NOISE_CONTROLS}
        values={value as unknown as Record<string, unknown>}
        onChange={(key, v) => set({ [key]: v })}
      />
    </>
  );
}

/** Values without the level, which the mix row owns. */
const controlsOnly = (values: Record<string, unknown>) =>
  canonical(Object.fromEntries(Object.entries(values).filter(([k]) => k !== "level")));

/** One sound's settings as stored in the draft, to put back on Cancel. */
export function soundSettings(settings: AmbientSettings, id: string): unknown {
  return id in layerName ? settings[id as Layer] : settings.layers?.[id];
}

/** The draft with one sound's settings put back. */
export function withSoundSettings(
  settings: AmbientSettings,
  id: string,
  value: unknown,
): AmbientSettings {
  if (id in layerName) return { ...settings, [id]: value } as AmbientSettings;
  const rest = omit(settings.layers ?? {}, id);
  const layers =
    value === undefined
      ? rest
      : { ...rest, [id]: value as NonNullable<AmbientSettings["layers"]>[string] };
  return { ...settings, layers };
}

/**
 * One sound's presets, controls and Reset. Presets and Reset change only this
 * sound's settings; its level, including a muted one, and every other sound stay.
 */
export function SoundEditor({
  entry,
  settings,
  defaults,
  catalogue,
  onChange,
}: {
  entry: SoundEntry;
  settings: AmbientSettings;
  defaults: AmbientSettings;
  catalogue: AmbientCatalogue;
  onChange: (next: AmbientSettings) => void;
}) {
  const presetGroup = (presets: { name: string; on: boolean; apply: () => void }[]) =>
    presets.length > 0 && (
      <div className="app-filter-options" role="group" aria-label={`${entry.name} presets`}>
        {presets.map((p) => (
          <Button key={p.name} size="sm" variant="ghost" aria-pressed={p.on} onClick={p.apply}>
            {p.name}
          </Button>
        ))}
      </div>
    );
  const reset = (isDefault: boolean, apply: () => void) => (
    <div>
      <Button
        variant="ghost"
        size="sm"
        icon={<RotateCcw size={16} />}
        disabled={isDefault}
        onClick={apply}
      >
        Reset {entry.name.toLowerCase()}
      </Button>
    </div>
  );
  const note = entry.headphones && <p className="ta-secondary">{HEADPHONES_NOTE}</p>;

  if (entry.legacy) {
    const layer = entry.id as Layer;
    const value = settings[layer];
    const set = (next: unknown) => onChange({ ...settings, [layer]: next } as AmbientSettings);
    return (
      <div className="app-ambient__panel">
        {note}
        {presetGroup(
          (catalogue.layerPresets?.[layer] ?? []).map((p) => {
            const next = complete(defaults, p.mix.settings)[layer];
            return {
              name: p.name,
              on: canonical(next) === canonical(value),
              apply: () => set({ ...next }),
            };
          }),
        )}
        {layer === "white" || layer === "pink" || layer === "brown" ? (
          <NoiseControls key={layer} layer={layer} value={settings[layer]} onChange={set} />
        ) : (
          <Controls
            controls={CONTROLS[layer]}
            values={value as unknown as Record<string, unknown>}
            onChange={(key, v) => set({ ...value, [key]: v })}
          />
        )}
        {reset(canonical(value) === canonical(defaults[layer]), () => set(defaults[layer]))}
      </div>
    );
  }

  const definition = entry.definition as SoundDefinition;
  const values = valuesOf(definition, settings.layers?.[entry.id]);
  const set = (next: Record<string, unknown>) =>
    onChange(withSoundSettings(settings, entry.id, next));
  return (
    <div className="app-ambient__panel">
      {note}
      {presetGroup(
        definition.presets.map((p) => ({
          name: p.name,
          on: controlsOnly(p.values) === controlsOnly(values),
          // The row owns the level, so a preset keeps it.
          apply: () => set({ ...p.values, level: values.level }),
        })),
      )}
      <Controls
        controls={definition.controls}
        values={values}
        onChange={(key, v) => set({ ...values, [key]: v })}
      />
      {reset(controlsOnly(values) === controlsOnly(definition.defaults), () =>
        set({ level: values.level }),
      )}
    </div>
  );
}

/** One sound in the mix: name, level, mute, settings and remove. */
export function MixRow({
  id,
  name,
  level,
  editing,
  editable,
  notice,
  onLevel,
  onMute,
  onEdit,
  onRemove,
  rowRef,
}: {
  id: string;
  name: string;
  level: number;
  editing: boolean;
  editable: boolean;
  notice?: string | undefined;
  onLevel: (v: number) => void;
  onMute: () => void;
  onEdit: () => void;
  /** Left out where sounds can't be removed, e.g. while one plays. */
  onRemove?: (() => void) | undefined;
  rowRef?: ((el: HTMLLIElement | null) => void) | undefined;
}) {
  const muted = level === 0;
  return (
    <li
      className="app-ambient__row"
      data-muted={muted || undefined}
      data-notice={notice ? "" : undefined}
      ref={rowRef}
    >
      <img className="app-ambient__row-art" src={soundCover(id)} alt="" />
      <span className="app-ambient__row-name">{name}</span>
      {notice ? (
        <span className="ta-tertiary app-ambient__row-notice">{notice}</span>
      ) : (
        <>
          <Slider
            label={`${name} level`}
            min={0}
            max={100}
            value={level}
            valueText={muted ? "Muted" : `${level}%`}
            onChange={(v) => onLevel(Math.round(v))}
          />
          <span className="ta-data app-ambient__value">{muted ? "Muted" : level}</span>
          <IconButton
            label={muted ? `Unmute ${name}` : `Mute ${name}`}
            icon={muted ? <VolumeX size={18} /> : <Volume2 size={18} />}
            pressed={muted}
            onClick={onMute}
          />
          {editable && (
            <IconButton
              label={`${name} settings`}
              icon={<SlidersHorizontal size={18} />}
              pressed={editing}
              onClick={onEdit}
            />
          )}
        </>
      )}
      {onRemove && (
        <IconButton label={`Remove ${name}`} icon={<X size={18} />} onClick={onRemove} />
      )}
    </li>
  );
}
