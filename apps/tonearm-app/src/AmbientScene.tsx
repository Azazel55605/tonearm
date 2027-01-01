import { useId, useState, type PointerEvent, type ReactNode } from "react";
import { ChevronDown, RotateCcw } from "lucide-react";
import { Button, SelectField } from "@tonearm/design";
import { speakerOptions } from "./speakers";
import { Amount } from "./AmbientControls";
import { defaultPosition, sceneOf, withPosition, withScene } from "./ambientMix";
import type { AmbientPosition, AmbientScene, AmbientSettings } from "./bridge";

/** Advanced controls stay out of the way until the listener opens a group. */
export function SceneGroup({
  label,
  detail,
  children,
}: {
  label: string;
  detail: string;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const id = useId();
  return (
    <div className="app-ambient-scene">
      <Button
        variant="ghost"
        className="app-ambient__disclosure"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        icon={<ChevronDown size={16} />}
        onClick={() => setOpen(!open)}
      >
        {label} <span className="ta-tertiary">{detail}</span>
      </Button>
      {open && (
        <div className="app-ambient__panel" role="group" aria-label={label} id={id}>
          {children}
        </div>
      )}
    </div>
  );
}

interface EditorProps {
  settings: AmbientSettings;
  onChange: (settings: AmbientSettings) => void;
}

const rooms = { dry: "Dry", studio: "Studio", hall: "Hall", cavern: "Cavern" };

export function SceneEditor({
  settings,
  onChange,
  cue = false,
}: EditorProps & {
  /** A change in a timeline: the speaker layout belongs to the start. */
  cue?: boolean;
}) {
  const scene = sceneOf(settings.scene);
  const moving = scene.evolution > 0 || Object.values(scene.positions).some((p) => p.motion > 0);
  const layout = speakerOptions.find((o) => o.value === scene.layout)?.label;
  const change = (patch: Partial<AmbientScene>) =>
    onChange(withScene(settings, { ...scene, ...patch }));
  return (
    <SceneGroup
      label="Room and motion"
      detail={cue ? rooms[scene.room] : `${rooms[scene.room]} · ${layout}`}
    >
      <div className="app-ambient__options">
        {!cue && (
          <SelectField
            label="Speaker layout"
            value={scene.layout}
            options={speakerOptions}
            onChange={(e) => change({ layout: e.target.value as AmbientScene["layout"] })}
          />
        )}
        <SelectField
          label="Acoustic space"
          value={scene.room}
          options={Object.entries(rooms).map(([value, label]) => ({ value, label }))}
          onChange={(e) => change({ room: e.target.value as AmbientScene["room"] })}
        />
      </div>
      {scene.room !== "dry" && (
        <Amount
          label="Reverb"
          unit="%"
          value={scene.reverb}
          onChange={(reverb) => change({ reverb })}
        />
      )}
      <Amount
        label="Evolution"
        value={scene.evolution}
        text={scene.evolution ? `${scene.evolution}%` : "Off"}
        onChange={(evolution) => change({ evolution })}
      />
      {moving && (
        <Amount
          label="Cycle length"
          min={15}
          max={600}
          unit="s"
          value={scene.period}
          onChange={(period) => change({ period })}
        />
      )}
      <p className="ta-tertiary app-ambient__note">
        Evolution varies sound levels over time. Open a sound’s settings to position it or add
        motion.{!cue && " Auto renders up to 7.1, within the current output’s channel limit."}
      </p>
    </SceneGroup>
  );
}

function direction(degrees: number) {
  if (!degrees) return "Front";
  if (Math.abs(degrees) === 180) return "Behind";
  return `${Math.abs(degrees)}° ${degrees > 0 ? "right" : "left"}`;
}

/** Drag around the listener. The sliders below do the same with keyboard or touch. */
function Placement({
  position,
  onChange,
}: {
  position: AmbientPosition;
  onChange: (change: Partial<AmbientPosition>) => void;
}) {
  const move = (event: PointerEvent<SVGSVGElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    const x = ((event.clientX - rect.left) / rect.width - 0.5) * 100;
    const y = (0.5 - (event.clientY - rect.top) / rect.height) * 100;
    const radius = Math.hypot(x, y);
    onChange({
      azimuth: radius < 6 ? 0 : Math.round((Math.atan2(x, y) * 180) / Math.PI),
      distance: Math.round(Math.max(0, Math.min(100, (radius - 12) / 0.3))),
    });
  };
  return (
    <svg
      className="app-ambient-scene__dial"
      aria-hidden="true"
      data-no-swipe
      viewBox="0 0 100 100"
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        move(e);
      }}
      onPointerMove={(e) => {
        if (e.currentTarget.hasPointerCapture(e.pointerId)) move(e);
      }}
    >
      <g fill="none" stroke="currentColor">
        <circle cx="50" cy="50" r="42" />
        <circle cx="50" cy="50" r="27" strokeDasharray="2 3" />
        <path d="M50 8v84M8 50h84" strokeDasharray="1 3" />
      </g>
      <path d="M50 44l5 11-5-2-5 2Z" fill="currentColor" />
      <g transform={`rotate(${position.azimuth} 50 50)`} className="app-ambient-scene__point">
        <circle cx="50" cy={38 - position.distance * 0.3} r="5" fill="currentColor" />
      </g>
    </svg>
  );
}

export function PositionEditor({ settings, onChange, id }: EditorProps & { id: string }) {
  const current = sceneOf(settings.scene).positions[id];
  const position = current ?? defaultPosition;
  const change = (next: Partial<AmbientPosition>) =>
    onChange(withPosition(settings, id, { ...position, ...next }));
  return (
    <SceneGroup label="Position" detail={direction(position.azimuth)}>
      <div className="app-ambient-scene__placement">
        <Placement position={position} onChange={change} />
        <div>
          <p className="ta-secondary app-ambient__note">
            Drag the dot around you. The top is straight ahead.
          </p>
          <Button
            size="sm"
            variant="ghost"
            icon={<RotateCcw size={16} />}
            disabled={!current}
            onClick={() => change(defaultPosition)}
          >
            Reset position
          </Button>
        </div>
      </div>
      <Amount
        label="Direction"
        min={-180}
        max={180}
        value={position.azimuth}
        text={direction(position.azimuth)}
        onChange={(azimuth) => change({ azimuth })}
      />
      <Amount
        label="Listener distance"
        unit="%"
        value={position.distance}
        onChange={(distance) => change({ distance })}
      />
      <Amount
        label="Motion"
        unit="%"
        value={position.motion}
        onChange={(motion) => change({ motion })}
      />
    </SceneGroup>
  );
}
