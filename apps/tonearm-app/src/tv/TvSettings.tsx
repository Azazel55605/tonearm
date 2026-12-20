import { useEffect, useState, type ReactNode } from "react";
import { Check } from "lucide-react";
import { tvTextField } from "../tvRemote";
import {
  LightingSettings,
  outputSound,
  sleepRemaining,
  updateMaterials,
  useMaterials,
  type GlowLevel,
  type SleepTimerState,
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
import { connect, type ConnectSettings } from "../connectBridge";
import { useTv } from "./context";
import { useTvLoad } from "./parts";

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

function Output() {
  const { say } = useTv();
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
      </Section>
      {list && (
        <Sound
          key={list.soundKeys?.[0] ?? list.selected}
          output={list.soundKeys?.[0] ?? list.selected}
          fallback={list.soundKeys?.[1]}
        />
      )}
    </>
  );
}

function soundSummary(view: SoundView, output: string) {
  const own = view.store.outputs[output];
  const preset = own?.preset
    ? [...view.store.presets, ...view.builtins].find((p) => p.id === own.preset)?.name
    : undefined;
  const lines = [
    own?.bypass ? "Equalizer bypassed" : preset ? `Equalizer: ${preset}` : "Equalizer off",
    own && own.crossfeed !== "off" ? `Crossfeed: ${own.crossfeed}` : "Crossfeed off",
    view.store.crossfade.enabled
      ? `Crossfade: ${view.store.crossfade.seconds} seconds`
      : "Crossfade off",
  ];
  return lines;
}

function Sound({ output, fallback }: { output: string; fallback: string | undefined }) {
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
      const current = await sound.get();
      const { store } = current;
      const choice = { ...outputSound(store, key(current)), channels };
      await sound.set({ ...store, outputs: { ...store.outputs, [output]: choice } }, true);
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
          {soundSummary(data, key(data)).map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
        {data.notice && <p className="tv-hint">{data.notice}</p>}
      </Section>
    </>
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

export function TvSettings({
  session,
  onSignOut,
}: {
  session: ServerInfo | null | undefined;
  onSignOut: () => void;
}) {
  const { data: info } = useTvLoad(() => appInfo(), "info");
  return (
    <div className="tv-page tv-scroll tv-settings">
      <h1 className="tv-page__title">Settings</h1>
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
      <Section id="tv-account" title={session ? "Server" : "Library"}>
        {session ? (
          <ul className="tv-facts">
            <li>{session.url}</li>
            <li>Signed in as {session.username}</li>
            {!session.checkCertificate && <li>Certificate not checked</li>}
          </ul>
        ) : (
          <p className="tv-hint">Playing music stored on this TV.</p>
        )}
        <div className="tv-chips">
          <button type="button" className="tv-pill" onClick={onSignOut}>
            {session ? "Sign out" : "Connect to a server"}
          </button>
        </div>
      </Section>
      {info && (
        <p className="tv-hint tv-settings__about">
          Tonearm {info.version} · {info.os} {info.arch}
        </p>
      )}
    </div>
  );
}
