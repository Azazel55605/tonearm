import { useEffect, useState } from "react";
import { Cast } from "lucide-react";
import {
  Button,
  ReceiverAddress,
  protocolName,
  type Receiver,
  type SavedReceiver,
} from "@tonearm/design";
import { cast, type Target } from "./castBridge";
import { errorText } from "./bridge";
import { type CastRoute } from "./useCastPlayer";

export function CastOutputs({
  route,
  onChosen,
}: {
  route: CastRoute;
  onChosen?: (id: string) => void;
}) {
  const [saved, setSaved] = useState<SavedReceiver[] | null>(null);
  const [found, setFound] = useState<Receiver[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [manual, setManual] = useState(false);
  const [level, setLevel] = useState("");
  useEffect(() => {
    let live = true;
    const fetch = () => {
      void cast.saved().then(
        (devices) => {
          if (live) setSaved(devices);
        },
        (e: unknown) => {
          if (live) setError(errorText(e));
        },
      );
    };
    fetch();
    const timer = setInterval(fetch, 6000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, []);
  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const disabled = busy || route.busy;
  const choose = async (t: Target) => {
    await route.choose(t);
    onChosen?.(t.device.id);
  };
  function item(t: Target, active: boolean) {
    const selected =
      t.kind === route.target?.kind &&
      (t.kind === "shared" && route.target.kind === "shared"
        ? t.id === route.target.id
        : t.device.id === route.target.device.id);
    return (
      <li key={t.device.id}>
        <button
          type="button"
          className="app-device"
          disabled={disabled}
          aria-pressed={selected}
          onClick={() => void run(() => choose(t))}
        >
          <Cast size={18} aria-hidden="true" />
          <span className="app-device__text">
            <span>{t.device.name}</span>
            <span className="ta-tertiary">{protocolName(t.device.protocol)}</span>
          </span>
          {selected ? (
            <span className="app-device__selected">In use</span>
          ) : active ? (
            <span>Join session</span>
          ) : null}
        </button>
      </li>
    );
  }
  const directReceivers = found ?? [];
  const direct =
    route.target?.kind === "direct" &&
    !directReceivers.some((device) => device.id === route.target?.device.id)
      ? [route.target.device, ...directReceivers]
      : directReceivers;
  return (
    <div className="app-cast">
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
      <section>
        <h2 className="ta-title">Server receivers</h2>
        <p className="ta-secondary">
          Playback stays on the server. Other listeners can join the same queue.
        </p>
        {saved?.length === 0 && (
          <p className="ta-tertiary">Add a receiver in the server admin to see it here.</p>
        )}
        <ul className="app-devices" aria-label="Server receivers">
          {saved?.map((s) => item({ kind: "shared", id: s.id, device: s.device }, s.active))}
        </ul>
      </section>
      <section>
        <h2 className="ta-title">Cast from this app</h2>
        <p className="ta-secondary">This app streams to a receiver on its own network.</p>
        <Button
          disabled={disabled}
          onClick={() => void run(async () => setFound(await cast.discover()))}
        >
          Scan this network
        </Button>
        <Button disabled={disabled} onClick={() => setManual(!manual)} aria-expanded={manual}>
          Enter address
        </Button>
        {busy && <p role="status">Connecting to receivers…</p>}
        {found?.length === 0 && !direct.length && (
          <p className="ta-tertiary">No receivers found on this network.</p>
        )}
        <ul className="app-devices" aria-label="Direct receivers">
          {direct.map((device) => item({ kind: "direct", device }, false))}
        </ul>
        {manual && (
          <ReceiverAddress
            disabled={disabled}
            label="Connect"
            onSubmit={(protocol, address) =>
              run(async () => {
                const device = await cast.probe(protocol, address);
                setFound((list) => [...(list ?? []).filter((d) => d.id !== device.id), device]);
                await choose({ kind: "direct", device });
              })
            }
          />
        )}
      </section>
      {route.target && (
        <section>
          <h2 className="ta-title">{route.target.device.name}</h2>
          <div className="app-cast-actions">
            <label>
              Receiver volume (%){" "}
              <input
                aria-label="Receiver volume (%)"
                className="ta-input"
                type="number"
                min={0}
                max={100}
                value={level}
                placeholder={route.volume?.toString() ?? "0–100"}
                onChange={(e) => setLevel(e.target.value)}
              />
            </label>
            <Button
              disabled={
                disabled ||
                !level.trim() ||
                Number(level) < 0 ||
                Number(level) > 100 ||
                !Number.isInteger(Number(level))
              }
              onClick={() => route.setVolume(Number(level))}
            >
              Set volume
            </Button>
            <Button disabled={disabled} onClick={route.stop}>
              Stop playback
            </Button>
          </div>
        </section>
      )}
    </div>
  );
}
