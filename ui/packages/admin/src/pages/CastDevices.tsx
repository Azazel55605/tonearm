import { useCallback, useEffect, useRef, useState } from "react";
import { Settings2 } from "lucide-react";
import {
  Button,
  Dialog,
  Glass,
  LightingSettings,
  ReceiverAddress,
  ReceiverStatusBadge,
  SelectField,
  type CastDisplay,
  castVideoLabel,
  castAudioLabel,
  ReceiverControls,
  Checkbox,
  CrossfadeSetting,
  NormalizationSetting,
  TextField,
  type Crossfade,
  type Normalization,
  type UpnpOptions,
  protocolName,
  type Receiver,
  type SavedReceiver,
} from "@tonearm/design";
import { api, errorMessage } from "../api";
import { SendspinSection } from "./Sendspin";
import { TraceDialog, type Trace } from "./TraceDialog";

export function CastDevices() {
  const [trace, setTrace] = useState<Trace | null>(null);
  const [saved, setSaved] = useState<SavedReceiver[] | null>(null);
  const [found, setFound] = useState<Receiver[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [opened, setOpened] = useState<number | null>(null);
  const [removing, setRemoving] = useState(false);
  const load = useCallback(() => api.castDevices().then(setSaved), []);
  useEffect(() => {
    void load().catch((e: Error) => setError(e.message));
  }, [load]);
  // Refresh only while this page is visible and a network renderer is configured. Ignore
  // an older response if an admin edit has started in the meantime.
  const followReceivers = saved?.some(
    (s) =>
      s.device.protocol === "upnp" ||
      s.activeVideo ||
      (s.display && s.display.mode !== "audioOnly"),
  );
  useEffect(() => {
    if (busy || !followReceivers) return;
    let cancelled = false;
    let pending = false;
    const timer = window.setInterval(() => {
      if (document.hidden || pending) return;
      pending = true;
      void api
        .castDevices()
        .then((rows) => {
          if (!cancelled) setSaved(rows);
        })
        .catch(() => {
          // Keep the last known state during a transient outage.
        })
        .finally(() => {
          pending = false;
        });
    }, 5000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [busy, followReceivers]);
  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await fn();
      await load();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const current = saved?.find((s) => s.id === opened);
  const close = () => {
    setOpened(null);
    setRemoving(false);
  };
  const problem = error && (
    <p className="admin-error" role="alert">
      {error}
    </p>
  );
  return (
    <div className="admin-stack">
      {!current && problem}
      <TraceDialog trace={trace} onClose={() => setTrace(null)} />
      <Glass as="section" className="admin-panel" aria-labelledby="saved-receivers">
        <h2 id="saved-receivers" className="ta-title">
          Saved receivers
        </h2>
        <p className="ta-secondary">
          These outputs appear in the desktop and mobile apps. Listeners can share control of a
          receiver.
        </p>
        {!saved && !error && <p className="ta-secondary">Loading…</p>}
        {saved?.length === 0 && <p>No saved receivers.</p>}
        {saved && saved.length > 0 && (
          <ul className="admin-tiles" role="list">
            {saved.map((s) => (
              <li className="admin-tile" key={s.id}>
                <div className="admin-tile__text">
                  <strong>{s.device.name}</strong>
                  <p className="ta-secondary">
                    {protocolName(s.device.protocol)} · {s.device.address}
                  </p>
                  <ReceiverStatusBadge status={s.status} checked={s.checkedAt !== null} />
                  <Playing receiver={s} />
                </div>
                <div className="admin-tile__actions">
                  <Button
                    size="sm"
                    icon={<Settings2 size={16} />}
                    aria-label={`Settings for ${s.device.name}`}
                    onClick={() => {
                      setError(null);
                      setOpened(s.id);
                    }}
                  >
                    Settings
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={`Timeline of ${s.device.name}`}
                    onClick={() => setTrace({ session: `rx-${s.id}`, name: s.device.name })}
                  >
                    Timeline
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </Glass>
      <div className="admin-columns">
        <div className="admin-stack">
          <SendspinSection />
          {saved && (
            <Glass as="section" className="admin-panel">
              <LightingSettings
                api={api.lighting}
                scope="server"
                targets={saved.map((s) => ({ value: `receiver:${s.id}`, label: s.device.name }))}
              />
            </Glass>
          )}
        </div>
        <div className="admin-stack">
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
                  In the desktop or mobile app, sign in as a server admin, open Receivers, choose
                  Scan this network, then Save to server. For server scans on Linux, Docker host
                  networking lets discovery reach the LAN.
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
      </div>
      <Dialog
        open={current !== undefined}
        onClose={close}
        title={current?.device.name ?? "Receiver"}
        className="ta-dialog--wide admin-dialog"
        actions={
          current &&
          (removing ? (
            <>
              <Button disabled={busy} onClick={() => setRemoving(false)}>
                Keep receiver
              </Button>
              <Button
                variant="primary"
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    await api.removeCastDevice(current.id);
                    close();
                  })
                }
              >
                Remove receiver
              </Button>
            </>
          ) : (
            <>
              <Button
                variant="ghost"
                aria-label={`Remove ${current.device.name}`}
                disabled={busy}
                onClick={() => setRemoving(true)}
              >
                Remove
              </Button>
              <Button onClick={close}>Done</Button>
            </>
          ))
        }
      >
        {current && (
          <div className="admin-stack admin-receiver">
            {problem}
            {removing && (
              <p role="status">Listeners can’t play on this receiver until you add it again.</p>
            )}
            <div className="admin-receiver__about">
              <p className="ta-secondary">
                {protocolName(current.device.protocol)} · {current.device.address}
              </p>
              <ReceiverStatusBadge status={current.status} checked={current.checkedAt !== null} />
              <Playing receiver={current} />
            </div>
            {current.device.protocol === "upnp" && current.display && saved && (
              <UpnpSettings
                receiver={current}
                settings={current.display}
                saved={saved}
                busy={busy}
                run={run}
              />
            )}
            {current.device.protocol === "chromecast" &&
              !current.device.audioOnly &&
              current.display && (
                <DisplaySettings
                  chromecast
                  name={current.device.name}
                  settings={current.display}
                  disabled={busy}
                  save={(display) =>
                    void run(async () => {
                      await api.setCastDisplay(current.id, display);
                    })
                  }
                />
              )}
            <AudioSettings key={current.id} receiver={current} />
          </div>
        )}
      </Dialog>
    </div>
  );
}

/** What a receiver is playing, and any note about it. */
function Playing({ receiver: s }: { receiver: SavedReceiver }) {
  return (
    <>
      {s.activeAudio && <p className="ta-secondary">Streaming · {castAudioLabel(s.activeAudio)}</p>}
      {s.activeVideo && <p className="ta-secondary">Streaming · {castVideoLabel(s.activeVideo)}</p>}
      {s.playbackNote && <p className="ta-secondary">{s.playbackNote}</p>}
    </>
  );
}

const bitrateSteps = ["low", "standard", "high", "ultra", "maximum"] as const;
const videoBitrates = {
  "720p30": [1.5, 2.5, 4, 6, 8],
  "1080p30": [3, 4.2, 8, 12, 20],
  "1080p60": [4.5, 6.5, 12, 18, 30],
  "2160p60": [12, 16, 24, 32, 40],
} as const;

function DisplaySettings({
  chromecast = false,
  name,
  settings,
  disabled,
  save,
}: {
  chromecast?: boolean;
  name: string;
  settings: CastDisplay;
  disabled: boolean;
  save: (next: CastDisplay) => void;
}) {
  const video = settings.mode !== "audioOnly";
  const rates = videoBitrates[settings.quality];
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
        {settings.mode === "visualizer" && (
          <SelectField
            label="Visualizer style"
            value={settings.visualizer ?? "bars"}
            disabled={disabled}
            options={[
              { value: "bars", label: "Spectrum · Bars" },
              { value: "curve", label: "Spectrum · Curve" },
              { value: "segments", label: "Spectrum · Segments" },
              { value: "spectrogram", label: "Spectrum · Spectrogram" },
              { value: "meterBars", label: "Meters · Bars" },
              { value: "needles", label: "Meters · Needles" },
              { value: "waveform", label: "Scope · Waveform" },
              { value: "stereo", label: "Scope · Stereo field" },
            ]}
            onChange={(e) =>
              save({
                ...settings,
                visualizer: e.target.value as NonNullable<CastDisplay["visualizer"]>,
              })
            }
          />
        )}
        {video && (
          <>
            <SelectField
              label="Ambient sound"
              value={settings.ambient ?? "cover"}
              disabled={disabled}
              options={[
                { value: "cover", label: "Show its cover" },
                { value: "screen", label: "Fill the screen" },
              ]}
              onChange={(e) =>
                save({ ...settings, ambient: e.target.value === "screen" ? "screen" : "cover" })
              }
            />
            <SelectField
              label="Video quality"
              value={settings.quality}
              disabled={disabled}
              options={[
                { value: "720p30", label: "720p · 30 fps" },
                { value: "1080p30", label: "1080p · 30 fps" },
                { value: "1080p60", label: "1080p · 60 fps" },
                { value: "2160p60", label: "4K · 60 fps" },
              ]}
              onChange={(e) =>
                save({ ...settings, quality: e.target.value as CastDisplay["quality"] })
              }
            />
            {chromecast && settings.quality === "2160p60" && (
              <SelectField
                label="4K streaming format"
                value={settings.chromecast4k ?? "hls"}
                disabled={disabled}
                options={[
                  { value: "hls", label: "HEVC · HLS" },
                  { value: "dash", label: "HEVC · DASH" },
                ]}
                onChange={(e) =>
                  save({ ...settings, chromecast4k: e.target.value === "dash" ? "dash" : "hls" })
                }
              />
            )}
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
            <SelectField
              label="Video bitrate"
              value={settings.bitrate ?? "high"}
              disabled={disabled}
              options={bitrateSteps.map((value, i) => ({
                value,
                label: `${value.charAt(0).toUpperCase()}${value.slice(1)} · ${rates[i]} Mbps`,
              }))}
              onChange={(e) =>
                save({
                  ...settings,
                  bitrate: e.target.value as NonNullable<CastDisplay["bitrate"]>,
                })
              }
            />
            <SelectField
              label="Cover glow"
              value={settings.glow ?? "subtle"}
              disabled={disabled}
              options={[
                { value: "off", label: "Off" },
                { value: "subtle", label: "Subtle" },
                { value: "lively", label: "Lively" },
              ]}
              onChange={(e) =>
                save({ ...settings, glow: e.target.value as NonNullable<CastDisplay["glow"]> })
              }
            />
          </>
        )}
      </div>
      <p className="ta-secondary">
        Changes apply to the next track.{" "}
        {chromecast &&
          video &&
          settings.quality === "2160p60" &&
          "If 4K cannot start, the server retries at 1080p60. You can try the other 4K streaming format on the next track. "}
        {video &&
          settings.quality === "2160p60" &&
          (settings.encoder === "auto"
            ? "4K needs a compatible TV. If hardware encoding is unavailable, Auto uses 1080p at 60 fps. "
            : "4K at 60 fps needs a compatible TV and a fast CPU. ")}
        {video
          ? "The server renders the video with lossy AAC stereo audio at 48 kHz. If video can’t start, playback switches to audio only."
          : "Choose a video mode to show artwork and synced lyrics or a visualizer on your TV."}
      </p>
    </div>
  );
}

/** Why this receiver changes tracks without a fade for now. The preference stays saved. */
function fadeNote({ device, display, info }: SavedReceiver) {
  if (info?.sonos && info.sonos.coordinator !== info.sonos.id)
    return "This speaker follows a group. The group uses the crossfade of its coordinator.";
  if (!device.audioOnly && display && display.mode !== "audioOnly")
    return "Available with audio-only playback. Listening Room and visualizer video change tracks one at a time.";
  const format = device.protocol === "upnp" ? display?.upnp?.audio.format : undefined;
  if (format && format !== "auto" && format !== "wav")
    return "Available with the Auto or PCM WAV audio format. The selected format changes tracks one at a time.";
  return null;
}

/** A server may leave out `smart` when it's false. */
const wholeFade = ({ enabled, seconds, smart = false }: Crossfade): Crossfade => ({
  enabled,
  seconds,
  smart,
});

const differs = (a: unknown, b: unknown) => JSON.stringify(a) !== JSON.stringify(b);

/**
 * Crossfade and loudness normalization for one saved receiver, loaded when opened. Edits stay
 * here, apart from the receiver list that refreshes in the background, until they're saved.
 */
function AudioSettings({ receiver }: { receiver: SavedReceiver }) {
  const {
    id,
    device: { name },
  } = receiver;
  const [open, setOpen] = useState(false);
  // Each loads and saves on its own, so a problem with one leaves the other usable.
  const [levels, setLevels] = useState<Edit<Normalization> | null>(null);
  const [fades, setFades] = useState<Edit<Crossfade> | null>(null);
  const loadVersion = useRef(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const editor = `cast-audio-${id}`;
  const failed = (e: unknown) => setError(errorMessage(e));
  const toggle = () => {
    // Closing or reopening the editor invalidates both outstanding reads.
    const version = ++loadVersion.current;
    const next = !open;
    setOpen(next);
    setError(null);
    if (!next) return;
    setLevels(null);
    setFades(null);
    const loadFailed = (e: unknown) => {
      if (version === loadVersion.current) failed(e);
    };
    api.castNormalization(id).then((v) => {
      if (version === loadVersion.current) setLevels({ saved: v, draft: v });
    }, loadFailed);
    api.castCrossfade(id).then((v) => {
      if (version !== loadVersion.current) return;
      const saved = wholeFade(v);
      setFades({ saved, draft: saved });
    }, loadFailed);
  };
  const levelsChanged = levels !== null && differs(levels.draft, levels.saved);
  const fadesChanged = fades !== null && differs(fades.draft, fades.saved);
  const changed = levelsChanged || fadesChanged;
  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      if (fadesChanged) {
        const stored = wholeFade(await api.setCastCrossfade(id, fades.draft));
        setFades({ saved: stored, draft: stored });
      }
      if (levelsChanged) {
        const stored = await api.setCastNormalization(id, levels.draft);
        setLevels({ saved: stored, draft: stored });
      }
    } catch (e) {
      failed(e);
    } finally {
      setBusy(false);
    }
  };
  const undo = () => {
    setLevels(levels && { ...levels, draft: levels.saved });
    setFades(fades && { ...fades, draft: fades.saved });
    setError(null);
  };
  const note = fadeNote(receiver);
  return (
    <div className="admin-cast-audio">
      <Button
        variant="ghost"
        aria-expanded={open}
        aria-controls={editor}
        aria-label={`Audio settings for ${name}`}
        disabled={busy}
        onClick={toggle}
      >
        {open ? "Hide audio settings" : "Audio settings"}
      </Button>
      {open && (
        <div id={editor} role="group" aria-label={`Audio for ${name}`}>
          {fades && (
            <CrossfadeSetting
              value={fades.draft}
              onChange={(draft) => setFades({ ...fades, draft })}
              disabled={busy}
              hint="For everyone controlling this receiver. Music that is already playing keeps its timing, so start a new queue to hear a change. For a Sonos group, set it on the group’s coordinator."
            >
              {note && <p className="ta-crossfade__note">{note}</p>}
            </CrossfadeSetting>
          )}
          {levels && (
            <NormalizationSetting
              value={levels.draft}
              onChange={(draft) => setLevels({ ...levels, draft })}
              disabled={busy}
              hint="Applies the next time this receiver loads a track, for everyone controlling it. For a Sonos group, set it on the group’s coordinator. Receiver volume stays as it is."
            />
          )}
          {!levels && !fades && !error && <p className="ta-secondary">Loading…</p>}
          {error && (
            <p className="admin-error" role="alert">
              {error}
            </p>
          )}
          {(levels || fades) && (
            <div className="admin-cast-audio__actions">
              <Button disabled={busy || !changed} onClick={() => void save()}>
                Save audio settings
              </Button>
              {changed && (
                <Button variant="ghost" disabled={busy} onClick={undo}>
                  Undo changes
                </Button>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/** A setting as the server has it, and as edited here. */
interface Edit<T> {
  saved: T;
  draft: T;
}

type Run = (job: () => Promise<void>) => Promise<void>;
const initialOptions: UpnpOptions = {
  audio: { format: "auto", maxRate: null, maxDepth: null },
  delivery: null,
  preload: false,
};
function UpnpSettings({
  receiver,
  settings,
  saved,
  busy,
  run,
}: {
  receiver: SavedReceiver;
  settings: CastDisplay;
  saved: SavedReceiver[];
  busy: boolean;
  run: Run;
}) {
  const { id, info } = receiver;
  const options = settings.upnp ?? initialOptions;
  const audio = options.audio;
  const save = (display: CastDisplay) =>
    void run(async () => {
      await api.setCastDisplay(id, display);
    });
  const update = (patch: Partial<UpnpOptions>) =>
    save({ ...settings, upnp: { ...options, ...patch } });
  const limits = (patch: Partial<UpnpOptions["audio"]>) =>
    update({ audio: { ...audio, ...patch } });
  const hasVideo = info?.video.some((v) =>
    ["video/mpeg", "video/mp2t", "video/mp4", "video/*"].includes(v),
  );
  const rooms = saved.flatMap((s) =>
    s.status !== "offline" && s.info?.sonos ? [s.info.sonos] : [],
  );
  const member = info?.sonos && info.sonos.coordinator !== info.sonos.id;
  return (
    <>
      {info && (
        <ReceiverControls
          info={info}
          rooms={rooms}
          canJoin={receiver.status === "available"}
          disabled={busy || receiver.status === "offline"}
          onAction={(a) =>
            void run(async () => {
              await api.updateRoom(id, a);
            })
          }
        />
      )}
      {!info?.sonos && (hasVideo || options.delivery || settings.mode !== "audioOnly") && (
        <DisplaySettings
          name={receiver.device.name}
          settings={settings}
          disabled={busy}
          save={save}
        />
      )}
      <details className="admin-receiver-options">
        <summary>Compatibility and diagnostics</summary>
        <div className="ta-room-controls">
          <div className="admin-cast-row">
            <strong>{info?.model ?? "UPnP / DLNA"}</strong>
            <Button
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  await api.checkCast(id);
                })
              }
            >
              Check receiver
            </Button>
          </div>
          {info && (
            <div className="ta-secondary">
              {info.sonos && info.sonos.members.length > 1 && (
                <p>Rooms · {info.sonos.members.join(" + ")}</p>
              )}
              <p>Audio · {info.audio.join(", ") || "Formats not reported"}</p>
              <p>
                Video · {info.video.join(", ") || "Formats not reported"}
                {info.hevc ? " · HEVC advertised" : ""}
              </p>
            </div>
          )}
          {member ? (
            <p className="ta-secondary">Change playback settings on the group coordinator.</p>
          ) : (
            <>
              <div className="admin-cast-display">
                <SelectField
                  label="Audio format"
                  disabled={busy}
                  value={audio.format}
                  options={[
                    { value: "auto", label: "Auto" },
                    { value: "original", label: "Original file" },
                    { value: "flac", label: "FLAC" },
                    { value: "wav", label: "PCM WAV" },
                    { value: "mp3", label: "MP3 · 320 kbps" },
                  ]}
                  onChange={(e) => limits({ format: e.target.value as typeof audio.format })}
                />
                <SelectField
                  label="Maximum sample rate"
                  disabled={busy || audio.format === "original"}
                  value={String(audio.maxRate ?? 0)}
                  options={[
                    { value: "0", label: info?.sonos ? "Auto · 48 kHz" : "Auto" },
                    ...[44100, 48000, 88200, 96000, 176400, 192000, 352800, 384000].map((rate) => ({
                      value: String(rate),
                      label: `${rate / 1000} kHz`,
                    })),
                  ]}
                  onChange={(e) => limits({ maxRate: Number(e.target.value) || null })}
                />
                <SelectField
                  label="Maximum bit depth"
                  disabled={busy || audio.format === "original" || audio.format === "mp3"}
                  value={String(audio.maxDepth ?? 0)}
                  options={[
                    { value: "0", label: info?.sonos ? "Auto · 24-bit" : "Auto" },
                    { value: "16", label: "16-bit" },
                    { value: "24", label: "24-bit" },
                  ]}
                  onChange={(e) => limits({ maxDepth: Number(e.target.value) || null })}
                />
                <SelectField
                  label="Maximum channels"
                  disabled={busy || !!info?.sonos || audio.format === "mp3"}
                  value={String(
                    info?.sonos || audio.format === "mp3" ? 2 : (audio.maxChannels ?? 0),
                  )}
                  options={[
                    { value: "0", label: "Auto" },
                    { value: "2", label: "Stereo" },
                    { value: "6", label: "5.1" },
                    { value: "8", label: "7.1" },
                  ]}
                  onChange={(e) => limits({ maxChannels: Number(e.target.value) || null })}
                />
              </div>
              <p className="ta-secondary">
                Auto keeps compatible files unchanged. Original file still respects the channel
                limit. Changes apply when the next track loads.
              </p>
              {info?.nextUri && (
                <Checkbox
                  label="Preload the next track"
                  hint="For gapless audio on compatible receivers."
                  disabled={busy}
                  checked={options.preload}
                  onChange={(e) => update({ preload: e.target.checked })}
                />
              )}
              {!info?.sonos && (
                <SelectField
                  label="UPnP video format"
                  hint="Choose a format manually if your TV omits video support. HEVC and 4K require a compatible decoder. Seeking depends on the receiver."
                  disabled={busy}
                  value={options.delivery ?? "auto"}
                  options={[
                    { value: "auto", label: "Auto" },
                    { value: "ts", label: "H.264 / MPEG-TS" },
                    { value: "mp2t", label: "H.264 / MPEG-TS (video/mp2t)" },
                    { value: "mp4", label: "H.264 / MP4" },
                    { value: "hevcTs", label: "HEVC / MPEG-TS (experimental)" },
                    { value: "hevcMp4", label: "HEVC / MP4 (experimental)" },
                  ]}
                  onChange={(e) => {
                    const delivery =
                      e.target.value === "auto"
                        ? null
                        : (e.target.value as UpnpOptions["delivery"]);
                    save({
                      ...settings,
                      mode: !delivery && !hasVideo ? "audioOnly" : settings.mode,
                      upnp: { ...options, delivery },
                    });
                  }}
                />
              )}
              <TestPlayback receiver={receiver} busy={busy} run={run} />
            </>
          )}
        </div>
      </details>
    </>
  );
}

function TestPlayback({
  receiver,
  busy,
  run,
}: {
  receiver: SavedReceiver;
  busy: boolean;
  run: Run;
}) {
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<
    Awaited<ReturnType<typeof api.castSearch>>["tracks"] | null
  >(null);
  const [selected, setSelected] = useState("");
  const [test, setTest] = useState<Awaited<ReturnType<typeof api.castTest>> | null>(null);
  const id = receiver.id;
  const track = matches?.find((t) => String(t.id) === selected) ?? matches?.[0];
  return (
    <div className="ta-room-controls">
      <strong>Test playback</strong>
      <p className="ta-secondary">
        Play one library track at the current volume without adding it to history. This replaces the
        stopped queue and turns repeat off.
      </p>
      <form
        className="ta-room-row"
        onSubmit={(e) => {
          e.preventDefault();
          if (query.trim())
            void run(async () => {
              setMatches((await api.castSearch(query.trim())).tracks);
              setSelected("");
            });
        }}
      >
        <TextField label="Find a track" value={query} onChange={(e) => setQuery(e.target.value)} />
        <Button type="submit" disabled={busy || !query.trim()}>
          Search
        </Button>
      </form>
      {matches?.length === 0 && <p>No tracks found.</p>}
      {track && matches && (
        <SelectField
          label="Test track"
          value={String(track.id)}
          options={matches.map((t) => ({
            value: String(t.id),
            label: `${t.title} · ${t.artist.name}`,
          }))}
          onChange={(e) => setSelected(e.target.value)}
        />
      )}
      <div className="ta-room-row">
        {track && (
          <Button
            disabled={busy || receiver.active}
            onClick={() =>
              void run(async () => {
                const check = await api.checkCast(id);
                const session = await api.castSession(id);
                if (check.status !== "available" || session.state !== "stopped")
                  throw new Error("Choose an idle receiver for the test.");
                setTest(await api.castTest(id, session, track.id));
              })
            }
          >
            Play test track
          </Button>
        )}
        {test && receiver.active && (
          <Button
            disabled={busy}
            onClick={() =>
              void run(async () => {
                const current = await api.castSession(id);
                if (
                  current.sessionId !== test.sessionId ||
                  current.loadId !== test.loadId ||
                  current.queue.length !== 1 ||
                  current.queue[0] !== test.queue[0]
                ) {
                  setTest(null);
                  throw new Error("Playback has changed. The new session is still playing.");
                }
                await api.castTest(id, current);
                setTest(null);
              })
            }
          >
            Stop test
          </Button>
        )}
      </div>
    </div>
  );
}
