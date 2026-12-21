import { useRef, useState } from "react";
import { Radio as RadioIcon, RotateCw, Square } from "lucide-react";
import { Button } from "./Button";
import { Slider } from "./Slider";

/** The balance a station starts with. */
export const DEFAULT_DISCOVERY = 50;

/** How a radio's balance reads aloud, e.g. "Balanced" or "Mostly discovery". */
export function discoveryText(value: number) {
  if (value <= 15) return "Familiar";
  if (value < 40) return "Mostly familiar";
  if (value <= 60) return "Balanced";
  if (value < 85) return "Mostly discovery";
  return "Discovery";
}

export interface DiscoverySliderProps {
  value: number;
  /** A whole number from 0 to 100, once the slider is let go. */
  onCommit: (value: number) => void;
  label?: string;
  disabled?: boolean;
}

/** Familiar to Discovery. Moves freely and reports the value once it's let go. */
export function DiscoverySlider({
  value,
  onCommit,
  label = "Familiar or discovery",
  disabled,
}: DiscoverySliderProps) {
  const [moving, setMoving] = useState<number | null>(null);
  const latest = useRef<number | null>(null);
  // A new value from outside, e.g. the committed one, replaces the one shown while moving.
  const [seen, setSeen] = useState(value);
  if (seen !== value) {
    setSeen(value);
    setMoving(null);
  }
  const shown = moving ?? value;
  const finish = () => {
    const next = latest.current;
    if (next === null) return;
    latest.current = null;
    if (next !== value) onCommit(Math.round(next));
    else setMoving(null);
  };
  return (
    <div className="ta-discovery">
      <span className="ta-secondary" aria-hidden="true">
        Familiar
      </span>
      <Slider
        label={label}
        min={0}
        max={100}
        step={1}
        value={shown}
        valueText={`${discoveryText(shown)}, ${shown} of 100`}
        disabled={disabled}
        onChange={(v) => {
          latest.current = v;
          setMoving(v);
        }}
        onPointerUp={finish}
        onLostPointerCapture={finish}
        onKeyUp={finish}
        onBlur={finish}
      />
      <span className="ta-secondary" aria-hidden="true">
        Discovery
      </span>
    </div>
  );
}

export interface RadioState {
  discovery: number;
  /** True when it continues a normal queue, false for a station. */
  continuing: boolean;
  pending: boolean;
  exhausted: boolean;
  error: string | null;
}

export interface RadioControlsProps {
  /** Null while radio is off. */
  radio: RadioState | null;
  /** The player isn't ready. */
  disabled?: boolean;
  /** Continue with similar music, at the listener's usual balance. */
  onStart: () => void;
  /** A new balance, or trying again after a problem. */
  onContinue: (discovery: number) => void;
  onStop: () => void;
}

/** Continue a queue with similar music, or the balance and Stop of a playing radio. */
export function RadioControls({
  radio,
  disabled = false,
  onStart,
  onContinue,
  onStop,
}: RadioControlsProps) {
  if (!radio) {
    return (
      <div className="ta-radio">
        <Button
          size="sm"
          variant="ghost"
          icon={<RadioIcon size={16} />}
          disabled={disabled}
          onClick={onStart}
        >
          Continue with similar music
        </Button>
      </div>
    );
  }
  const status = radio.error
    ? null
    : radio.pending
      ? "Finding more music…"
      : radio.exhausted
        ? "Nothing new to add for now. More can come as the queue moves on."
        : radio.continuing
          ? "Adds similar music before the queue runs out."
          : "Adds more music from this station before the queue runs out.";
  return (
    <section className="ta-radio" aria-label="Radio">
      <div className="ta-radio__head">
        <span className="ta-label">
          {radio.continuing ? "Continuing with similar music" : "Station"}
        </span>
        <Button
          size="sm"
          variant="ghost"
          icon={<Square size={14} />}
          disabled={disabled}
          onClick={onStop}
        >
          Stop radio
        </Button>
      </div>
      <DiscoverySlider
        value={radio.discovery}
        disabled={disabled}
        onCommit={(discovery) => onContinue(discovery)}
      />
      {status && (
        <p className="ta-secondary ta-radio__status" role="status">
          {status}
        </p>
      )}
      {radio.error && (
        <div className="ta-radio__problem" role="alert">
          <p>Couldn’t add more music: {radio.error}</p>
          <Button
            size="sm"
            icon={<RotateCw size={14} />}
            disabled={disabled}
            onClick={() => onContinue(radio.discovery)}
          >
            Try again
          </Button>
        </div>
      )}
    </section>
  );
}
