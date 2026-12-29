import { Fragment, useEffect, useRef, useState } from "react";
import { Button, Checkbox, Glass, SelectField } from "@tonearm/design";
import { headphoneResume } from "./continuity";
import {
  outputs,
  errorText,
  type AndroidAudioMode,
  type AndroidBluetoothSettings,
  type BluetoothPolicy,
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

function BluetoothSettings({ id }: { id: string }) {
  const [config, setConfig] = useState<AndroidBluetoothSettings | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    const refresh = () => {
      void outputs.androidBluetoothSettings(id).then(
        (next) => {
          if (live) setConfig(next);
        },
        (e: unknown) => {
          if (live) setError(errorText(e));
        },
      );
    };
    const off = outputs.onAndroidChange(refresh);
    refresh();
    return () => {
      live = false;
      void off.then((f) => f());
    };
  }, [id]);
  const change = async (value: BluetoothPolicy) => {
    setSaving(true);
    setError("");
    try {
      setConfig(await outputs.configureBluetooth(id, value));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  };
  return (
    <>
      {config?.available && (
        <>
          <SelectField
            label="Bluetooth codec profile"
            value={config.policy || "system"}
            disabled={saving}
            options={[
              { value: "system", label: "Android chooses" },
              { value: "match", label: "Match the track" },
              { value: "highest", label: "Highest supported" },
            ]}
            onChange={(e) => void change(e.target.value as BluetoothPolicy)}
          />
          <p className="ta-secondary">
            {saving
              ? "Finish the headphone prompt in Android."
              : `Tonearm saves this profile for ${config.device || "these headphones"} and reapplies it during playback. Diagnostics shows the codec Android confirms.`}
          </p>
        </>
      )}
      {error && <p role="alert">{error}</p>}
    </>
  );
}

/**
 * Whether playback resumes when this output comes back. Null where it isn't offered: Android
 * has to identify the device, which can need permission first.
 */
export function useHeadphoneResume(id: string, onError: (message: string) => void) {
  const [state, setState] = useState<{ id: string; enabled: boolean } | null>(null);
  const version = useRef(0);
  const named = /^(bluetooth|usb|usb-host):/.test(id);
  useEffect(() => {
    if (!named) return;
    const refresh = () => {
      const v = ++version.current;
      headphoneResume.get(id).then(
        (r) => {
          if (v === version.current) setState(r.available ? { id, enabled: r.enabled } : null);
        },
        () => undefined,
      );
    };
    const off = outputs.onAndroidChange(refresh).catch(() => undefined);
    refresh();
    return () => {
      void off.then((f) => f?.());
    };
  }, [id, named]);
  if (!named || state?.id !== id) return null;
  return {
    enabled: state.enabled,
    set: (enabled: boolean) => {
      // A refresh that is still on its way has the old value.
      const v = ++version.current;
      setState({ id, enabled });
      headphoneResume.set(id, enabled).catch((e: unknown) => {
        if (v === version.current) setState({ id, enabled: !enabled });
        onError(errorText(e));
      });
    },
  };
}

export const RESUME_HINT =
  "If this device disconnects while music plays, playback continues when it’s back within 60 seconds.";

function ResumeSetting({ id }: { id: string }) {
  const [error, setError] = useState("");
  const resume = useHeadphoneResume(id, setError);
  if (!resume) return null;
  return (
    <>
      <Checkbox
        label="Resume when reconnected"
        hint={RESUME_HINT}
        checked={resume.enabled}
        onChange={(e) => {
          setError("");
          resume.set(e.currentTarget.checked);
        }}
      />
      {error && <p role="alert">{error}</p>}
    </>
  );
}

export function AndroidOutputSettings({
  selectedId = "android",
}: {
  selectedId?: string | undefined;
}) {
  return <DeviceSettings key={selectedId} selectedId={selectedId} />;
}

function DeviceSettings({ selectedId }: { selectedId: string }) {
  const exclusiveUsb = selectedId?.startsWith("usb-host:") === true;
  const [settings, setSettings] = useState<AndroidAudioSettings | null>(null);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    let live = true;
    void outputs.androidSettings(selectedId).then(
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
  }, [selectedId]);
  const save = async (mode: AndroidAudioMode, maxRate: number) => {
    setSaving(true);
    setError("");
    try {
      setSettings(await outputs.configureAndroid(selectedId, mode, maxRate));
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
          {exclusiveUsb ? (
            <p className="ta-secondary">
              USB exclusive sends PCM directly to the DAC. The phone’s media volume controls
              playback.
            </p>
          ) : (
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
            </>
          )}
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
      {(selectedId === "android" || selectedId.startsWith("bluetooth:")) && (
        <BluetoothSettings key={selectedId} id={selectedId} />
      )}
      <ResumeSetting id={selectedId} />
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
      [
        "Selected mode",
        stream?.active && stream.mode === "usb" ? "USB exclusive" : modeNames[settings.mode],
      ],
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
        if (stream.transport === "Bluetooth") {
          const format = (f: { name: string; rate?: number; bits?: number }) =>
            [f.name, f.rate && `${f.rate / 1000} kHz`, f.bits && `${f.bits}-bit`]
              .filter(Boolean)
              .join(" · ");
          rows.push([
            "Wireless codec",
            stream.wireless?.active ? format(stream.wireless.active) : "Unreported by Android",
          ]);
          if (stream.wireless?.requested)
            rows.push(["Requested wireless format", format(stream.wireless.requested)]);
          if (stream.wireless?.status) rows.push(["Codec profile", stream.wireless.status]);
          if (stream.wireless?.selectable?.length)
            rows.push([
              "Selectable wireless formats",
              stream.wireless.selectable
                .map((codec) =>
                  [
                    codec.name,
                    codec.rates.length ? codec.rates.map((hz) => hz / 1000).join("/") + " kHz" : "",
                    codec.bits.length ? codec.bits.join("/") + "-bit" : "",
                  ]
                    .filter(Boolean)
                    .join(" · "),
                )
                .join(" / "),
            ]);
        }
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
        if (stream.usbUnityGain != null)
          rows.push(["USB volume", stream.usbUnityGain ? "Unity gain" : "Media volume applied"]);
        if (stream.burstFrames) rows.push(["Stream burst", `${stream.burstFrames} frames`]);
      }
      if (playback.networkAheadMs != null)
        rows.push([
          "Server audio buffered ahead",
          `${(playback.networkAheadMs / 1000).toFixed(1)} s`,
        ]);
      if (!stream?.active && data.wirelessSetup?.status)
        rows.push(["Wireless setup", data.wirelessSetup.status]);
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
