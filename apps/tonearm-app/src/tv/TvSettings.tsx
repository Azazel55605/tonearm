import { useEffect, useState, type ReactNode } from "react";
import { Check } from "lucide-react";
import { tvTextField } from "../tvRemote";
import {
  CROSSFADE_SECONDS,
  DEFAULT_NORMALIZATION,
  LightingSettings,
  TARGET_LUFS,
  fadeLength,
  lufs,
  outputSound,
  sleepRemaining,
  smartFadeHint,
  updateMaterials,
  useMaterials,
  type Crossfade,
  type GlowLevel,
  type Normalization,
  type SleepTimerState,
  type SoundStore,
} from "@tonearm/design";
import {
  appInfo,
  lighting,
  errorText,
  outputs,
  sleep,
  sound,
  type ServerInfo,
  type SoundView,
} from "../bridge";
import { speakerHint, speakerOptions, type SpeakerLayout } from "../speakers";
import { RESUME_HINT, useHeadphoneResume } from "../AndroidAudio";
import { connect, type ConnectSettings } from "../connectBridge";
import { receiverText, useReceiverName, useSyncReceiver } from "../Sendspin";
import { useTv } from "./context";
import { useTvLoad } from "./parts";
import { TvDeviceFolders } from "./TvDeviceFolders";
import { TvScenes } from "./TvScenes";
import { updateText, useUpdates, useVersions } from "../versions";

function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section className="tv-settings__section" aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`} className="tv-row__title">
        {title}
      </h2>
      {children}
    </section>
  );
}

/** A full-width choice that shows a tick when selected. */
function Choice({
  id,
  selected,
  label,
  detail,
  onSelect,
  disabled,
  initial,
  kind = "radio",
}: {
  kind?: "radio" | "switch";
  id?: string;
  selected: boolean;
  label: string;
  detail?: string | undefined;
  onSelect: () => void;
  disabled?: boolean;
  initial?: boolean;
}) {
  return (
    <button
      type="button"
      id={id}
      className="tv-choice"
      role={kind}
      aria-checked={selected}
      disabled={disabled}
      data-tv-default={initial || undefined}
      onClick={onSelect}
    >
      <span className="tv-choice__text">
        <span>{label}</span>
        {detail && <span className="tv-choice__detail">{detail}</span>}
      </span>
      {selected && <Check aria-hidden="true" size={22} />}
    </button>
  );
}

// One save at a time for every sound section, each on the latest store so the others stay.
let soundSaves: Promise<unknown> = Promise.resolve();
function saveSound(change: (store: SoundStore, view: SoundView) => SoundStore) {
  const save = soundSaves.then(async () => {
    const view = await sound.get();
    await sound.set(change(view.store, view), true);
  });
  soundSaves = save.catch(() => undefined);
  return save;
}

/** A value the remote's Left and Right step through. */
function Steps({
  id,
  labelledBy,
  range: { min, max },
  value,
  text,
  ends: [low, high],
  onChange,
}: {
  id: string;
  labelledBy: string;
  range: { min: number; max: number };
  value: number;
  text: string;
  ends: [string, string];
  onChange: (value: number) => void;
}) {
  return (
    <div className="tv-seek">
      <span className="tv-seek__time">{low}</span>
      <span className="ta-seek__control tv-seek__control">
        <input
          type="range"
          id={id}
          aria-labelledby={labelledBy}
          aria-valuetext={text}
          min={min}
          max={max}
          step={1}
          value={value}
          onChange={(e) => onChange(Number(e.target.value))}
        />
        <span className="tv-seek__rail" aria-hidden="true">
          <span style={{ inlineSize: `${(100 * (value - min)) / (max - min)}%` }} />
        </span>
      </span>
      <span className="tv-seek__time">{high}</span>
    </div>
  );
}

function Output() {
  const { say } = useTv();
  // Shared by the crossfade choices and the sound summary.
  const [crossfade, setCrossfade] = useState<Crossfade>();
  const [list, setList] = useState<Awaited<ReturnType<typeof outputs.list>> | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    const refresh = () =>
      outputs.list().then(
        (l) => live && setList(l),
        (e: unknown) => live && setError(errorText(e)),
      );
    void refresh();
    const stop = outputs.onAndroidChange(() => void refresh());
    return () => {
      live = false;
      void stop.then((unlisten) => unlisten());
    };
  }, []);
  useEffect(() => {
    let live = true;
    // Another app controlling this TV can change its sound settings.
    const stop = sound.onChange(() => {
      void sound.get().then(
        ({ store }) => live && setCrossfade(store.crossfade),
        () => undefined,
      );
    });
    return () => {
      live = false;
      void stop.then((unlisten) => unlisten());
    };
  }, []);
  return (
    <>
      <Section id="tv-output" title="Output">
        {error && <p className="tv-error">{error}</p>}
        <div className="tv-choices" role="radiogroup" aria-label="Output">
          {list?.devices.map((d, i) => (
            <Choice
              key={d.id}
              id={`tv-output-${i}`}
              selected={d.id === list.selected}
              initial={d.id === list.selected}
              label={d.name}
              detail={d.direct ? "Direct output" : undefined}
              onSelect={() =>
                outputs
                  .select(d.id)
                  .then(() => outputs.list())
                  .then(setList, (e: unknown) => say(errorText(e)))
              }
            />
          ))}
        </div>
        {list && <Resume id={list.selected} />}
      </Section>
      {list && (
        <Sound
          key={list.soundKeys?.[0] ?? list.selected}
          output={list.soundKeys?.[0] ?? list.selected}
          fallback={list.soundKeys?.[1]}
          crossfade={crossfade}
        />
      )}
      <Fades changed={crossfade} setChanged={setCrossfade} />
      <Loudness />
    </>
  );
}

/** Offered for Bluetooth and USB outputs Android can tell apart. */
function Resume({ id }: { id: string }) {
  const { say } = useTv();
  const resume = useHeadphoneResume(id, say);
  if (!resume) return null;
  return (
    <div className="tv-choices">
      <Choice
        kind="switch"
        id="tv-output-resume"
        selected={resume.enabled}
        label="Resume when reconnected"
        detail={RESUME_HINT}
        onSelect={() => resume.set(!resume.enabled)}
      />
    </div>
  );
}

function soundSummary(view: SoundView, output: string, fade: Crossfade) {
  const own = view.store.outputs[output];
  const preset = own?.preset
    ? [...view.store.presets, ...view.builtins].find((p) => p.id === own.preset)?.name
    : undefined;
  const lines = [
    own?.bypass ? "Equalizer bypassed" : preset ? `Equalizer: ${preset}` : "Equalizer off",
    own && own.crossfeed !== "off" ? `Crossfeed: ${own.crossfeed}` : "Crossfeed off",
    !fade.enabled
      ? "Crossfade off"
      : fade.smart
        ? `Smart fades: up to ${fadeLength(fade.seconds)}`
        : `Crossfade: ${fadeLength(fade.seconds)}`,
  ];
  return lines;
}

function Sound({
  output,
  fallback,
  crossfade,
}: {
  output: string;
  fallback: string | undefined;
  /** Set once it changes on this screen. */
  crossfade: Crossfade | undefined;
}) {
  const { say } = useTv();
  const { data, error } = useTvLoad(() => sound.get(), output);
  const [changed, setChanged] = useState<SpeakerLayout>();
  const [busy, setBusy] = useState(false);
  if (error) return <p className="tv-error">{error}</p>;
  if (!data) return null;
  const key = (view: SoundView) => (view.store.outputs[output] ? output : (fallback ?? output));
  const selected = changed ?? outputSound(data.store, key(data)).channels ?? "auto";
  const select = async (channels: SpeakerLayout) => {
    if (busy || channels === selected) return;
    setBusy(true);
    try {
      await saveSound((store, current) => {
        const choice = { ...outputSound(store, key(current)), channels };
        return { ...store, outputs: { ...store.outputs, [output]: choice } };
      });
      setChanged(channels);
    } catch (e) {
      say(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <Section id="tv-channels" title="Maximum channels for this output">
        <div role="radiogroup" aria-labelledby="tv-channels-title" className="tv-choices">
          {speakerOptions.map(({ label, value }) => (
            <Choice
              key={value}
              id={"tv-channels-" + value}
              label={label}
              selected={value === selected}
              onSelect={() => void select(value)}
            />
          ))}
        </div>
        <p className="tv-hint">{speakerHint}</p>
      </Section>
      <Section id="tv-sound" title="Sound">
        <ul className="tv-facts">
          {soundSummary(data, key(data), crossfade ?? data.store.crossfade).map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
        {data.notice && <p className="tv-hint">{data.notice}</p>}
      </Section>
    </>
  );
}

const fadeChoices = [
  { id: "off", label: "Off", detail: "Tracks play one after the other" },
  { id: "fixed", label: "Fixed", detail: "Always overlap by the selected length" },
  { id: "smart", label: "Smart", detail: smartFadeHint },
] as const;

/** Crossfade for this TV, saved once for every output. */
function Fades({
  changed,
  setChanged,
}: {
  changed: Crossfade | undefined;
  setChanged: (value: Crossfade) => void;
}) {
  const { say } = useTv();
  const { data, error } = useTvLoad(() => sound.get(), "crossfade");
  if (error) return <p className="tv-error">{error}</p>;
  if (!data) return null;
  const value = changed ?? data.store.crossfade;
  const change = (patch: Partial<Crossfade>) => {
    const next = { ...value, ...patch };
    setChanged(next);
    saveSound((store) => ({ ...store, crossfade: next })).catch((e: unknown) => {
      say(errorText(e));
      // Go back to what is saved.
      void sound.get().then(
        ({ store }) => setChanged(store.crossfade),
        () => undefined,
      );
    });
  };
  const mode = !value.enabled ? "off" : value.smart ? "smart" : "fixed";
  return (
    <Section id="tv-crossfade" title="Crossfade between tracks">
      <div role="radiogroup" aria-labelledby="tv-crossfade-title" className="tv-choices">
        {fadeChoices.map((c) => (
          <Choice
            key={c.id}
            id={`tv-crossfade-${c.id}`}
            selected={mode === c.id}
            label={c.label}
            detail={c.detail}
            // Off keeps the length for next time.
            onSelect={() =>
              change(
                c.id === "off" ? { enabled: false } : { enabled: true, smart: c.id === "smart" },
              )
            }
          />
        ))}
      </div>
      {value.enabled && (
        <>
          <h3 id="tv-crossfade-length" className="tv-settings__subtitle">
            {value.smart ? "Maximum overlap" : "Crossfade length"}: {fadeLength(value.seconds)}
          </h3>
          <Steps
            id="tv-crossfade-seconds"
            labelledBy="tv-crossfade-length"
            range={CROSSFADE_SECONDS}
            value={value.seconds}
            text={fadeLength(value.seconds)}
            ends={["Shorter", "Longer"]}
            onChange={(seconds) => change({ seconds })}
          />
        </>
      )}
      <p className="tv-hint">
        Never within an album, or between tracks in different formats. Covers this TV and casting
        from it.
      </p>
    </Section>
  );
}

const normalizationChoices: { mode: Normalization["mode"]; label: string; detail: string }[] = [
  { mode: "off", label: "Off", detail: "Every track at its own level" },
  { mode: "track", label: "Track", detail: "Every track at the same loudness" },
  {
    mode: "album",
    label: "Album",
    detail: "Every album at the same loudness, keeping the differences within it",
  },
  {
    mode: "auto",
    label: "Auto",
    detail: "Album levels while an album plays in order, track levels otherwise",
  },
];

/** Loudness normalization for this TV, saved once for every output. */
function Loudness() {
  const { say } = useTv();
  const { data, error } = useTvLoad(() => sound.get(), "loudness");
  const [changed, setChanged] = useState<Normalization>();
  if (error) return <p className="tv-error">{error}</p>;
  if (!data) return null;
  const value = changed ?? data.store.normalization ?? DEFAULT_NORMALIZATION;
  const change = (patch: Partial<Normalization>) => {
    const next = { ...value, ...patch };
    setChanged(next);
    saveSound((store) => ({ ...store, normalization: next })).catch((e: unknown) =>
      say(errorText(e)),
    );
  };
  const on = value.mode !== "off";
  return (
    <Section id="tv-loudness" title="Loudness normalization">
      <div role="radiogroup" aria-labelledby="tv-loudness-title" className="tv-choices">
        {normalizationChoices.map((c) => (
          <Choice
            key={c.mode}
            id={`tv-loudness-${c.mode}`}
            selected={value.mode === c.mode}
            label={c.label}
            detail={c.detail}
            onSelect={() => change({ mode: c.mode })}
          />
        ))}
      </div>
      {on && (
        <>
          <h3 id="tv-loudness-source" className="tv-settings__subtitle">
            Prefer
          </h3>
          <div role="radiogroup" aria-labelledby="tv-loudness-source" className="tv-choices">
            <Choice
              id="tv-loudness-measured"
              selected={value.source === "measured"}
              label="Measured levels"
              detail="ReplayGain tags where there are none"
              onSelect={() => change({ source: "measured" })}
            />
            <Choice
              id="tv-loudness-replaygain"
              selected={value.source === "replayGain"}
              label="ReplayGain tags"
              detail="Measured levels where there are none"
              onSelect={() => change({ source: "replayGain" })}
            />
          </div>
          <h3 id="tv-loudness-target" className="tv-settings__subtitle">
            Target loudness: {lufs(value.targetLufs)}
          </h3>
          <Steps
            id="tv-loudness-level"
            labelledBy="tv-loudness-target"
            range={TARGET_LUFS}
            value={value.targetLufs}
            text={lufs(value.targetLufs)}
            ends={["Quieter", "Louder"]}
            onChange={(targetLufs) => change({ targetLufs })}
          />
          <div className="tv-choices">
            <Choice
              kind="switch"
              id="tv-loudness-peaks"
              selected={value.peakProtection}
              label="Peak protection"
              detail="Keeps the loudest known peak 1 dB below full scale"
              onSelect={() => change({ peakProtection: !value.peakProtection })}
            />
          </div>
          <p className="tv-hint">
            Changing the level changes the samples, so playback is no longer bit-perfect. Signal
            Path shows what is applied.
          </p>
        </>
      )}
    </Section>
  );
}

const glowChoices: { level: GlowLevel; label: string; detail?: string }[] = [
  { level: "off", label: "Off" },
  { level: "subtle", label: "Subtle", detail: "Breathes gently with the beat" },
  { level: "lively", label: "Lively", detail: "Pulses with the bass" },
];

function Glow() {
  const { glow } = useMaterials();
  return (
    <Section id="tv-glow" title="Glow behind the cover">
      <div role="radiogroup" aria-labelledby="tv-glow-title" className="tv-choices">
        {glowChoices.map((c) => (
          <Choice
            key={c.level}
            id={`tv-glow-${c.level}`}
            selected={glow === c.level}
            label={c.label}
            detail={c.detail}
            onSelect={() => updateMaterials({ glow: c.level })}
          />
        ))}
      </div>
    </Section>
  );
}

const sleepChoices: { label: string; mode: SleepTimerState["mode"]; minutes?: number }[] = [
  { label: "Off", mode: "off" },
  { label: "15 minutes", mode: "minutes", minutes: 15 },
  { label: "30 minutes", mode: "minutes", minutes: 30 },
  { label: "45 minutes", mode: "minutes", minutes: 45 },
  { label: "1 hour", mode: "minutes", minutes: 60 },
  { label: "End of track", mode: "track" },
  { label: "End of album", mode: "album" },
];

function Sleep() {
  const { say } = useTv();
  const [state, setState] = useState<SleepTimerState | null>(null);
  const [minutes, setMinutes] = useState<number | null>(null);
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    let live = true;
    sleep.get().then(
      (s) => live && setState(s),
      () => undefined,
    );
    const stop = sleep.listen((s) => live && setState(s));
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => {
      live = false;
      clearInterval(timer);
      void stop.then((unlisten) => unlisten());
    };
  }, []);
  if (!state) return null;
  const remaining = sleepRemaining(state, now);
  return (
    <Section id="tv-sleep" title="Sleep timer">
      {remaining && state.mode !== "off" && <p className="tv-hint">Stops: {remaining}</p>}
      <div className="tv-chips">
        {sleepChoices.map((c) => (
          <button
            key={c.label}
            type="button"
            className="tv-pill"
            aria-pressed={state.mode === c.mode && (c.mode !== "minutes" || minutes === c.minutes)}
            onClick={() =>
              sleep.set(c.mode, c.minutes).then(
                (s) => {
                  setState(s);
                  setMinutes(c.minutes ?? null);
                },
                (e: unknown) => say(errorText(e)),
              )
            }
          >
            {c.label}
          </button>
        ))}
      </div>
    </Section>
  );
}

/** Off unless the user turns it on: other devices can't play here by default. */
function ConnectSharing() {
  const [prefs, setPrefs] = useState<ConnectSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    connect.settings().then(
      (p) => live && setPrefs(p),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  if (!prefs) return null;
  const update = (patch: Partial<ConnectSettings>) => {
    setBusy(true);
    setError(null);
    connect
      .configure({ ...prefs, ...patch })
      .then(setPrefs, (e: unknown) => setError(errorText(e)))
      .finally(() => setBusy(false));
  };
  return (
    <Section id="tv-connect" title="Tonearm Connect">
      <div className="tv-choices">
        <Choice
          kind="switch"
          selected={prefs.enabled}
          label="Use this TV as a player"
          detail="Control playback here from your other devices. Only server music can play here."
          disabled={busy}
          onSelect={() => update({ enabled: !prefs.enabled })}
        />
        {prefs.enabled && (
          <Choice
            kind="switch"
            selected={prefs.shared}
            label="Share with other accounts"
            detail="Everyone signed in to this server can see the queue, control playback and change this player’s output and sound."
            disabled={busy}
            onSelect={() => update({ shared: !prefs.shared })}
          />
        )}
      </div>
      {prefs.enabled && <p className="tv-hint">Shown on your other devices as “{prefs.name}”.</p>}
      {error && <p className="tv-error">{error}</p>}
    </Section>
  );
}

/** This TV as one of several players in time with each other. */
function SyncAudio() {
  const { status, error, busy, configure } = useSyncReceiver();
  const name = useReceiverName(status) || "TV";
  if (!status) return null;
  const problem = error ?? status.error;
  return (
    <Section id="tv-sync" title="Synchronized audio">
      <div className="tv-choices">
        <Choice
          kind="switch"
          id="tv-sync-receive"
          selected={status.enabled}
          label="Receive synchronized audio"
          detail="Plays in time with speakers, browsers and other devices on your account. Playing music here turns it off."
          disabled={busy}
          onSelect={() => configure(!status.enabled, name)}
        />
      </div>
      {status.enabled && (
        <p className="tv-hint" role="status">
          {receiverText(status)}
        </p>
      )}
      {problem && <p className="tv-error">{problem}</p>}
    </Section>
  );
}

export function TvSettings({
  session,
  onSignOut,
  onToggleOffline,
  changingMode,
}: {
  session: ServerInfo | null | undefined;
  onSignOut: () => void;
  onToggleOffline?: () => void;
  changingMode?: boolean;
}) {
  const { data: info } = useTvLoad(() => appInfo(), "info");
  const online = !!session && !session.offlineMode;
  const { server: serverVersion, mismatch } = useVersions(online);
  const news = useUpdates();
  const found = news.error ?? updateText(news.updates, news.busy);
  return (
    <div className="tv-page tv-scroll tv-settings">
      <h1 className="tv-page__title">Settings</h1>
      {session && onToggleOffline && (
        <Section id="tv-connection" title="Connection">
          <div className="tv-choices">
            <Choice
              id="tv-offline"
              kind="switch"
              label="Offline mode"
              detail={
                changingMode
                  ? "Saving…"
                  : "Use downloads and music on this TV. Turn off to reconnect to your server."
              }
              selected={!!session.offlineMode}
              initial
              onSelect={onToggleOffline}
            />
          </div>
        </Section>
      )}
      {(!session || session.offlineMode) && <TvDeviceFolders initial />}
      <TvScenes />
      <Output />
      <Glow />
      <section className="tv-settings__section">
        <LightingSettings
          scope="tv"
          api={lighting}
          editText={tvTextField}
          targets={[{ value: "local", label: "This TV" }]}
        />
      </section>
      <Sleep />
      {session && !session.offlineMode && <ConnectSharing />}
      {session && !session.offlineMode && <SyncAudio />}
      <Section id="tv-account" title={session ? "Server" : "Library"}>
        {session ? (
          <ul className="tv-facts">
            <li>{session.url}</li>
            <li>Signed in as {session.username}</li>
            {!session.checkCertificate && <li>Certificate not checked</li>}
            {serverVersion && <li>Version {serverVersion}</li>}
          </ul>
        ) : (
          <p className="tv-hint">Playing music stored on this TV.</p>
        )}
        <div className="tv-chips">
          <button type="button" className="tv-pill" disabled={changingMode} onClick={onSignOut}>
            {session ? "Sign out" : "Connect to a server"}
          </button>
        </div>
      </Section>
      <Section id="tv-updates" title="New versions">
        <div className="tv-choices">
          <Choice
            id="tv-update-news"
            kind="switch"
            label="Tell me about new versions"
            detail="Asks GitHub once a day which version is the newest. Nothing about you or your music is sent."
            selected={!!news.updates?.enabled}
            disabled={!news.updates || news.busy}
            onSelect={() => void news.toggle(!news.updates?.enabled)}
          />
        </div>
        {mismatch && <p className="tv-hint">{mismatch}</p>}
        {found && (
          <p className="tv-hint" role="status">
            {found}
          </p>
        )}
      </Section>
      {info && (
        <p className="tv-hint tv-settings__about">
          Tonearm {info.version} · {info.os} {info.arch}
        </p>
      )}
    </div>
  );
}
