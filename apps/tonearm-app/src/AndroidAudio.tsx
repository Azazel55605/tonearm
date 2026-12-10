import { Fragment, useEffect, useState } from "react";
import { Button, Glass, SelectField } from "@tonearm/design";
import {
  outputs,
  errorText,
  type AndroidAudioMode,
  type AndroidAudioReport,
  type AndroidAudioSettings,
} from "./bridge";

const modeNames: Record<AndroidAudioMode, string> = {
  auto: "Automatic",
  shared: "Android shared",
  hires: "High-resolution AudioTrack",
  aaudio: "AAudio",
};

const modeDescriptions: Record<AndroidAudioMode, string> = {
  auto: "Uses the shared Android mixer for Bluetooth and built-in outputs. USB uses the formats advertised by the DAC.",
  shared: "Sends 16-bit PCM at the Android mixer rate. Android chooses the Bluetooth codec.",
  hires:
    "Tries the source format and supported device formats. Compatible USB devices can grant a bit-perfect mixer.",
  aaudio:
    "Uses Android’s native AAudio backend. Tonearm requests exclusive access on USB. Diagnostics shows the sharing mode Android granted.",
};

export function AndroidOutputSettings() {
  const [settings, setSettings] = useState<AndroidAudioSettings | null>(null);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    let live = true;
    void outputs.androidSettings().then(
      (s) => {
        if (live) setSettings(s);
      },
      (e: unknown) => {
        if (live) setError(errorText(e));
      },
    );
    return () => {
      live = false;
    };
  }, []);
  const save = async (mode: AndroidAudioMode, maxRate: number) => {
    setSaving(true);
    setError("");
    try {
      setSettings(await outputs.configureAndroid(mode, maxRate));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  };
  return (
    <section className="app-android-output" aria-label="Local playback settings">
      {settings && (
        <>
          <SelectField
            label="Playback mode"
            value={settings.mode}
            disabled={saving}
            options={Object.entries(modeNames)
              .filter(([id]) => id !== "aaudio" || settings.aaudioAvailable)
              .map(([value, label]) => ({ value, label }))}
            onChange={(e) => void save(e.target.value as AndroidAudioMode, settings.maxRate)}
          />
          <p className="ta-secondary">{modeDescriptions[settings.mode]}</p>
          <SelectField
            label="Maximum PCM rate"
            value={String(settings.maxRate)}
            disabled={saving}
            options={[
              { value: "0", label: "No limit" },
              { value: "192000", label: "192 kHz" },
              { value: "96000", label: "96 kHz" },
            ]}
            onChange={(e) => void save(settings.mode, Number(e.target.value))}
          />
        </>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}

function pcm(f: { rate: number; bits: number; floating: boolean; channels: number }) {
  return `${f.rate / 1000} kHz · ${f.bits}-bit${f.floating ? " float" : ""} · ${f.channels} ch`;
}

export function AndroidAudioDiagnostics() {
  const [data, setData] = useState<AndroidAudioReport | null>(null);
  const [error, setError] = useState("");
  const [copy, setCopy] = useState("");
  const [manualCopy, setManualCopy] = useState("");
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const refresh = async () => {
      try {
        if (!document.hidden) {
          const report = await outputs.diagnostics();
          if (live) {
            setData(report);
            setError("");
          }
        }
      } catch (e) {
        if (live) setError(errorText(e));
      }
      if (live) timer = setTimeout(() => void refresh(), 1000);
    };
    void refresh();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, []);
  const rows: [string, string][] = [];
  if (data) {
    const { playback, stream, settings } = data;
    rows.push(
      ["Playback", data.casting ? "Casting" : playback.state],
      ["Selected mode", modeNames[settings.mode]],
      ["Rate limit", settings.maxRate ? `${settings.maxRate / 1000} kHz` : "No limit"],
    );
    if (!data.casting) {
      if (playback.source) rows.push(["Source", playback.source]);
      rows.push(
        ["Audio focus", data.focus],
        ["Media volume", data.muted ? "Muted" : `${data.volume} / ${data.maxVolume}`],
      );
      if (stream) {
        rows.push(
          ["Stream", `${stream.backend} · ${stream.active ? "Open" : "Last closed stream"}`],
          ["Requested output", stream.requested],
          [
            "Routed output",
            [
              stream.name,
              stream.transport,
              stream.deviceId == null ? null : `ID ${stream.deviceId}`,
            ]
              .filter(Boolean)
              .join(" · "),
          ],
          ["Stream PCM", pcm(stream)],
          ["Access", stream.usbMixer ? `${stream.usbMixer} USB mixer` : stream.sharing],
          ["Hardware PCM", stream.hardware ? pcm(stream.hardware) : "Unreported by Android"],
        );
        if (stream.routes && stream.routes.length > 1)
          rows.push([
            "Simultaneous routes",
            stream.routes.map((r) => `${r.name} (ID ${r.id})`).join(", "),
          ]);
        if (stream.transport === "Bluetooth")
          rows.push(["Wireless codec", "See Android developer options while playing"]);
        rows.push(
          [
            "Device queue",
            `${stream.queuedMs} ms queued · ${stream.bufferMs} ms buffer · ${stream.capacityMs} ms capacity`,
          ],
          [
            "Underruns",
            stream.underruns == null ? "Unreported by Android" : String(stream.underruns),
          ],
          ["Longest PCM feed gap", `${stream.maxFeedGapMs} ms`],
          [
            "Frames written / played",
            `${stream.writtenFrames.toLocaleString()} / ${stream.playedFrames.toLocaleString()}`,
          ],
        );
        if (stream.burstFrames) rows.push(["Stream burst", `${stream.burstFrames} frames`]);
      }
      if (playback.networkAheadMs != null)
        rows.push([
          "Server audio buffered ahead",
          `${(playback.networkAheadMs / 1000).toFixed(1)} s`,
        ]);
      if (data.outputError || playback.error)
        rows.push(["Last playback error", data.outputError || playback.error || ""]);
    }
  }
  async function copyReport() {
    const report = JSON.stringify(data, null, 2);
    try {
      await outputs.copyAudioReport(report);
      setManualCopy("");
      setCopy("Copied");
    } catch {
      setManualCopy(report);
      setCopy("Select the report below to copy it.");
    }
  }
  return (
    <Glass level="regular" className="diag-card">
      <h2 className="ta-title">Android audio output</h2>
      {!data && !error && <p className="ta-secondary">Reading audio output…</p>}
      {error && <p role="alert">{error}</p>}
      {data && (
        <>
          {!data.stream && !data.casting && (
            <p className="ta-secondary">Play a track to measure the local output.</p>
          )}
          <dl className="diag-list">
            {rows.map(([key, value]) => (
              <Fragment key={key}>
                <dt>{key}</dt>
                <dd className="ta-data">{value}</dd>
              </Fragment>
            ))}
          </dl>
          <div className="diag-actions">
            <Button onClick={() => void copyReport()}>Copy audio report</Button>
            <span role="status">{copy}</span>
          </div>
          {manualCopy && (
            <textarea
              aria-label="Audio report"
              className="ta-input ta-data"
              readOnly
              rows={6}
              value={manualCopy}
              onFocus={(event) => event.target.select()}
            />
          )}
        </>
      )}
    </Glass>
  );
}
