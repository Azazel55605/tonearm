import { useCallback, useEffect, useState } from "react";
import {
  Button,
  Glass,
  ReceiverAddress,
  ReceiverStatusBadge,
  SelectField,
  type CastDisplay,
  protocolName,
  type Receiver,
  type SavedReceiver,
} from "@tonearm/design";
import { api } from "../api";

export function CastDevices() {
  const [saved, setSaved] = useState<SavedReceiver[] | null>(null);
  const [found, setFound] = useState<Receiver[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => api.castDevices().then(setSaved), []);
  useEffect(() => {
    void load().catch((e: Error) => setError(e.message));
  }, [load]);
  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await fn();
      await load();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="admin-stack">
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      <Glass as="section" className="admin-panel">
        <h2 className="ta-title">Saved receivers</h2>
        <p className="ta-secondary">
          These outputs appear in the desktop and mobile apps. Listeners can share control of a
          receiver.
        </p>
        {saved?.length === 0 && <p>No saved receivers.</p>}
        {saved?.map((s) => (
          <div className="admin-cast-saved" key={s.id}>
            <div className="admin-cast-row">
              <div>
                <strong>{s.device.name}</strong>
                <p className="ta-secondary">
                  {protocolName(s.device.protocol)} · {s.device.address}
                </p>
                <ReceiverStatusBadge status={s.status} checked={s.checkedAt !== null} />
              </div>
              <Button
                aria-label={`Remove ${s.device.name}`}
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    await api.removeCastDevice(s.id);
                  })
                }
              >
                Remove
              </Button>
            </div>
            {s.device.protocol === "chromecast" && !s.device.audioOnly && s.display && (
              <DisplaySettings
                name={s.device.name}
                settings={s.display}
                disabled={busy}
                save={(display) =>
                  void run(async () => {
                    await api.setCastDisplay(s.id, display);
                  })
                }
              />
            )}
          </div>
        ))}
      </Glass>
      <Glass as="section" className="admin-panel">
        <h2 className="ta-title">Discover receivers</h2>
        <Button
          disabled={busy}
          onClick={() => void run(async () => setFound(await api.scanCast()))}
        >
          Scan server network
        </Button>
        {busy && <p role="status">Contacting receivers…</p>}
        {found?.length === 0 && <p>No receivers found.</p>}
        {found?.map((d) => (
          <div className="admin-cast-row" key={d.id}>
            <div>
              <strong>{d.name}</strong>
              <p className="ta-secondary">
                {protocolName(d.protocol)} · {d.address}
              </p>
            </div>
            {saved?.some(
              ({ device }) =>
                device.protocol === d.protocol &&
                (device.id === d.id || device.address === d.address),
            ) ? (
              <span className="ta-secondary">Saved</span>
            ) : (
              <Button
                disabled={busy || saved === null}
                onClick={() =>
                  void run(async () => {
                    await api.addCastDevice(d.protocol, d.address);
                  })
                }
              >
                Add
              </Button>
            )}
          </div>
        ))}
        {found !== null && (
          <details>
            <summary>Missing a receiver?</summary>
            <p className="ta-secondary">
              In the desktop or mobile app, sign in as a server admin, open Receivers, choose Scan
              this network, then Save to server. For server scans on Linux, Docker host networking
              lets discovery reach the LAN.
            </p>
          </details>
        )}
      </Glass>
      <Glass as="section" className="admin-panel">
        <h2 className="ta-title">Add by address</h2>
        <ReceiverAddress
          withName
          disabled={busy}
          label="Add receiver"
          onSubmit={(protocol, address, name) =>
            run(async () => {
              await api.addCastDevice(protocol, address, name);
            })
          }
        />
      </Glass>
    </div>
  );
}

function DisplaySettings({
  name,
  settings,
  disabled,
  save,
}: {
  name: string;
  settings: CastDisplay;
  disabled: boolean;
  save: (next: CastDisplay) => void;
}) {
  const video = settings.mode !== "audioOnly";
  return (
    <div role="group" aria-label={`Display for ${name}`}>
      <div className="admin-cast-display">
        <SelectField
          label="TV display"
          value={settings.mode}
          disabled={disabled}
          options={[
            { value: "audioOnly", label: "Audio only" },
            { value: "listeningRoom", label: "Listening Room" },
            { value: "visualizer", label: "Visualizer" },
          ]}
          onChange={(e) => save({ ...settings, mode: e.target.value as CastDisplay["mode"] })}
        />
        {video && (
          <>
            <SelectField
              label="Video quality"
              value={settings.quality}
              disabled={disabled}
              options={[
                { value: "720p30", label: "720p · 30 fps" },
                { value: "1080p30", label: "1080p · 30 fps" },
                { value: "1080p60", label: "1080p · 60 fps" },
              ]}
              onChange={(e) =>
                save({ ...settings, quality: e.target.value as CastDisplay["quality"] })
              }
            />
            <SelectField
              label="Video encoder"
              value={settings.encoder}
              disabled={disabled}
              options={[
                { value: "auto", label: "Auto (prefer hardware)" },
                { value: "software", label: "Software" },
              ]}
              onChange={(e) =>
                save({ ...settings, encoder: e.target.value as CastDisplay["encoder"] })
              }
            />
          </>
        )}
      </div>
      <p className="ta-secondary">
        Changes apply to the next track.{" "}
        {video
          ? "The server renders the video with lossy AAC stereo audio at 48 kHz. If video can’t start, playback switches to audio only."
          : "Choose a video mode to show artwork and synced lyrics or a live spectrum on your TV."}
      </p>
    </div>
  );
}
