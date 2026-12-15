import { Minus, Plus, Volume, Volume1, Volume2, VolumeX } from "lucide-react";
import { cx } from "../util";
import { IconButton } from "./Button";
import { Slider } from "./Slider";

export interface VolumeControlProps {
  /** 0–100. Show the value being dragged, not only the confirmed one. */
  level: number;
  onLevel: (level: number) => void;
  /** Leave out when the output can't mute: the speaker icon is then only decoration. */
  muted?: boolean | undefined;
  onMuted?: ((muted: boolean) => void) | undefined;
  /** Accessible name of the slider, e.g. "Volume" or "Group volume". */
  label?: string | undefined;
  disabled?: boolean | undefined;
  /** Shows the percentage after the slider. */
  showValue?: boolean | undefined;
  className?: string | undefined;
}

/** The speaker icon for a level, crossed out when muted. */
export function VolumeIcon({
  level,
  muted,
  size = 18,
}: {
  level: number;
  muted?: boolean | undefined;
  size?: number;
}) {
  if (muted) return <VolumeX size={size} />;
  if (level === 0) return <Volume size={size} />;
  return level < 50 ? <Volume1 size={size} /> : <Volume2 size={size} />;
}

function spoken(level: number, muted: boolean | undefined) {
  return muted ? `Muted, ${level} percent` : `${level} percent`;
}

/** Inline volume: a mute toggle and a slider. Used in the player bar and the Listening Room. */
export function VolumeControl({
  level,
  onLevel,
  muted,
  onMuted,
  label = "Volume",
  disabled,
  showValue,
  className,
}: VolumeControlProps) {
  return (
    <span className={cx("ta-volume", className)} data-muted={muted || undefined}>
      {onMuted && muted !== undefined ? (
        <IconButton
          label="Mute"
          size="sm"
          pressed={muted}
          disabled={disabled}
          icon={<VolumeIcon level={level} muted={muted} />}
          onClick={() => onMuted(!muted)}
        />
      ) : (
        <span className="ta-volume__icon ta-tertiary" aria-hidden="true">
          <VolumeIcon level={level} muted={muted} />
        </span>
      )}
      <Slider
        label={label}
        value={level}
        max={100}
        disabled={disabled}
        onChange={onLevel}
        valueText={spoken(level, muted)}
      />
      {showValue && (
        <span className="ta-volume__value ta-data ta-secondary" aria-hidden="true">
          {level}%
        </span>
      )}
    </span>
  );
}

export interface VolumeButtonProps {
  level: number;
  muted?: boolean | undefined;
  /** What the button adjusts, e.g. "Living room". */
  name: string;
  onOpen: () => void;
  disabled?: boolean | undefined;
  /** Only the speaker, for the compact player. */
  compact?: boolean | undefined;
  className?: string | undefined;
}

/** Phones: a speaker with the current level that opens the volume sheet. */
export function VolumeButton({
  level,
  muted,
  name,
  onOpen,
  disabled,
  compact,
  className,
}: VolumeButtonProps) {
  return (
    <button
      type="button"
      className={cx("ta-volume-button", className)}
      data-compact={compact || undefined}
      aria-haspopup="dialog"
      aria-label={`Volume on ${name}: ${muted ? "muted" : `${level}%`}. Change`}
      disabled={disabled}
      onClick={onOpen}
    >
      <VolumeIcon level={level} muted={muted} size={20} />
      {!compact && (
        <span className="ta-data" aria-hidden="true">
          {muted ? "Muted" : `${level}%`}
        </span>
      )}
    </button>
  );
}

export interface VolumePanelProps extends VolumeControlProps {
  /** Steps the level, e.g. by ±2. Leave out to hide the step buttons. */
  onStep?: ((delta: number) => void) | undefined;
  step?: number;
}

/** The body of the phone volume sheet: a large readout, slider, step buttons and mute. */
export function VolumePanel({
  onStep,
  step = 2,
  label = "Volume",
  className,
  ...control
}: VolumePanelProps) {
  const { level, muted, onMuted, disabled } = control;
  return (
    <div className={cx("ta-volume-panel", className)} data-muted={muted || undefined}>
      <div className="ta-volume-panel__readout">
        <span className="ta-label">{label}</span>
        <span className="ta-volume-panel__value ta-data" aria-hidden="true">
          {muted ? "Muted" : `${level}%`}
        </span>
      </div>
      <div className="ta-volume-panel__row">
        {onStep && (
          <IconButton
            label="Turn down"
            variant="glass"
            icon={<Minus size={20} />}
            disabled={disabled || level <= 0}
            onClick={() => onStep(-step)}
          />
        )}
        <Slider
          label={label}
          value={level}
          max={100}
          disabled={disabled}
          onChange={control.onLevel}
          valueText={spoken(level, muted)}
        />
        {onStep && (
          <IconButton
            label="Turn up"
            variant="glass"
            icon={<Plus size={20} />}
            disabled={disabled || level >= 100}
            onClick={() => onStep(step)}
          />
        )}
      </div>
      {onMuted && muted !== undefined && (
        <IconButton
          label="Mute"
          variant="glass"
          size="lg"
          pressed={muted}
          disabled={disabled}
          icon={<VolumeIcon level={level} muted={muted} size={22} />}
          onClick={() => onMuted(!muted)}
          className="ta-volume-panel__mute"
        />
      )}
    </div>
  );
}
