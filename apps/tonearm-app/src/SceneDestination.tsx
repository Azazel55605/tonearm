/** Where a scene plays from this device. Identifiers stay here and never sync. */
import { useCallback, useEffect, useState } from "react";
import { Button, SelectField } from "@tonearm/design";
import { errorText, outputs } from "./bridge";
import { cast } from "./castBridge";
import { connect } from "./connectBridge";
import { rooms } from "./roomApi";
import { sameEndpoint } from "./sceneStore";
import { scenes, type SceneEndpoint } from "./scenes";

export interface Destination {
  label: string;
  endpoint: SceneEndpoint;
  /** Connecting it can run a scene. */
  trigger: boolean;
}

const words: Record<SceneEndpoint["kind"], { label: string; none: string }> = {
  output: { label: "Output on this device", none: "No output here can be told apart from others." },
  receiver: { label: "Receiver", none: "No receivers are saved on the server." },
  player: { label: "Player", none: "No other Tonearm players are online." },
  room: { label: "Room", none: "No listening room is open. Start one first." },
};

async function load(kind: SceneEndpoint["kind"]): Promise<Destination[]> {
  switch (kind) {
    case "output": {
      const ports = await scenes.outputs();
      return ports.flatMap((p) =>
        // Two ports with one key can't be told apart, so neither can be chosen.
        p.key !== null && ports.filter((o) => o.key === p.key).length === 1
          ? [{ label: p.name, endpoint: { kind, key: p.key }, trigger: p.trigger }]
          : [],
      );
    }
    case "receiver":
      return (await cast.saved()).map((r) => ({
        label: r.status === "offline" ? `${r.device.name} (offline)` : r.device.name,
        endpoint: { kind, id: r.id, uid: r.device.id },
        trigger: false,
      }));
    case "player":
      return (await connect.list()).players
        .filter((p) => !p.here)
        .map((p) => ({ label: p.name, endpoint: { kind, id: p.id }, trigger: false }));
    case "room":
      return (await rooms.list()).map((r) => ({
        label: r.name,
        endpoint: { kind, id: r.id },
        trigger: false,
      }));
  }
}

/** The destinations of one kind, read again when this device's outputs change. */
export function useDestinations(kind: SceneEndpoint["kind"] | null) {
  const [state, setState] = useState<{
    kind: SceneEndpoint["kind"] | null;
    list: Destination[] | null;
    error: string | null;
  }>({ kind: null, list: null, error: null });
  const [round, setRound] = useState(0);
  useEffect(() => {
    if (!kind) return;
    let live = true;
    const read = () =>
      void load(kind).then(
        (list) => live && setState({ kind, list, error: null }),
        (e: unknown) => live && setState({ kind, list: null, error: errorText(e) }),
      );
    read();
    if (kind !== "output")
      return () => {
        live = false;
      };
    const stops = [outputs.onAndroidChange(read), outputs.onDesktopChange(read)];
    return () => {
      live = false;
      for (const stop of stops)
        void stop.then(
          (off) => off(),
          () => undefined,
        );
    };
  }, [kind, round]);
  const reload = useCallback(() => setRound((r) => r + 1), []);
  const current = state.kind === kind;
  return { list: current ? state.list : null, error: current ? state.error : null, reload };
}

export function DestinationPicker({
  kind,
  value,
  onChange,
  disabled = false,
}: {
  kind: SceneEndpoint["kind"];
  value: SceneEndpoint | null;
  onChange: (endpoint: SceneEndpoint) => void;
  disabled?: boolean;
}) {
  const { list, error, reload } = useDestinations(kind);
  const { label, none } = words[kind];
  if (error)
    return (
      <div className="app-scene-row">
        <p role="alert">{error}</p>
        <Button size="sm" onClick={reload}>
          Try again
        </Button>
      </div>
    );
  if (!list)
    return (
      <p className="ta-secondary" role="status">
        Looking for destinations…
      </p>
    );
  const at = list.findIndex((d) => sameEndpoint(d.endpoint, value));
  if (!list.length)
    return (
      <div className="app-scene-row">
        <p className="ta-secondary">{none}</p>
        <Button size="sm" onClick={reload}>
          Look again
        </Button>
      </div>
    );
  return (
    <SelectField
      label={label}
      hint="Kept on this device. Each device chooses its own."
      disabled={disabled}
      value={String(at)}
      options={[
        ...(at < 0
          ? [{ value: "-1", label: value ? "Not available. Choose again." : "Choose one" }]
          : []),
        ...list.map((d, i) => ({ value: String(i), label: d.label })),
      ]}
      onChange={(e) => {
        const chosen = list[Number(e.target.value)];
        if (chosen) onChange(chosen.endpoint);
      }}
    />
  );
}
