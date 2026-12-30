/** Editing a listening scene, and choosing when this device starts it on its own. */
import { useMemo, useState, type ReactNode } from "react";
import { ChevronDown } from "lucide-react";
import {
  Button,
  Checkbox,
  CrossfadeSetting,
  CROSSFEED_LEVELS,
  DEFAULT_CROSSFADE,
  DEFAULT_NORMALIZATION,
  Dialog,
  NormalizationSetting,
  Segmented,
  SelectField,
  TextField,
} from "@tonearm/design";
import { Amount } from "./AmbientControls";
import { useAmbientCatalogue, useInspection } from "./ambientHooks";
import { DEFAULT_MINUTES, mixOf, sameMix, soundsOf } from "./ambientMix";
import { errorText, type AmbientMix, type AmbientPreset } from "./bridge";
import { DAYS, HOURS, MINUTES, alarmTime, dayLabel, hourLabel } from "./Connect";
import { DestinationPicker, useDestinations } from "./SceneDestination";
import {
  SCENE_NAME_LENGTH,
  SHORTCUTS_MAX,
  cleanScene,
  dayName,
  describeScene,
  isArmed,
  isMapped,
  isShared,
  liveSetup,
  presetName,
  sameEndpoint,
  sameScene,
  sceneStore,
  startsSound,
  targetLabels,
  timerLabel,
  useEqPresets,
  useScenePreview,
  withEndpoint,
} from "./sceneStore";
import type { Scene, SceneEndpoint, SceneLibrary, ScenePreview, SceneSetup } from "./scenes";

type Part = "target" | "volume" | "sound" | "lights" | "ambient" | "timer" | "playback";

/** Which section an issue belongs beside. The rest is shown above the sections. */
const issuePart: Partial<Record<string, Part>> = {
  target: "target",
  setup: "target",
  volume: "volume",
  eq: "sound",
  lighting: "lights",
  ambient: "ambient",
  transport: "playback",
};

const KEEP = "Leave unchanged";

function Issues({ list }: { list: ScenePreview["issues"] }) {
  if (!list.length) return null;
  return (
    <ul className="app-scene-issues">
      {list.map((i) => (
        <li key={i.component + i.message}>{i.message}</li>
      ))}
    </ul>
  );
}

/** A choice with its name above it, for settings that can stay as they are. */
function Pick<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: readonly { value: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
}) {
  return (
    <div className="app-scene-pick">
      <span className="ta-label" aria-hidden="true">
        {label}
      </span>
      <Segmented label={label} options={options} value={value} onChange={onChange} />
    </div>
  );
}

const keepOrSet = [
  { value: "keep", label: KEEP },
  { value: "set", label: "Set" },
] as const;
const keepOffSet = [
  { value: "keep", label: KEEP },
  { value: "off", label: "Off" },
  { value: "set", label: "Set" },
] as const;

/** Ready-made mixes and single sounds a scene can play. */
function MixField({ mix, onChange }: { mix: AmbientMix; onChange: (mix: AmbientMix) => void }) {
  const { catalogue, error } = useAmbientCatalogue();
  const inspection = useInspection(mix);
  const mixes = useMemo<AmbientPreset[]>(() => {
    if (!catalogue) return [];
    const { defaults, sounds } = catalogue;
    return [
      ...(catalogue.soundscapes ?? []),
      ...catalogue.saved,
      ...soundsOf(catalogue).map((s) => ({
        name: s.name,
        mix: mixOf({ [s.id]: s.level }, DEFAULT_MINUTES, defaults, defaults, sounds),
      })),
    ];
  }, [catalogue]);
  const at = catalogue
    ? mixes.findIndex((m) => sameMix(m.mix, mix, catalogue.defaults, catalogue.sounds))
    : -1;
  return (
    <>
      <SelectField
        label="Sound"
        hint="Mixes you save under Ambient sound appear here."
        error={error}
        value={String(at)}
        options={[
          ...(at < 0
            ? [{ value: "-1", label: catalogue ? "The mix saved in this scene" : "Loading…" }]
            : []),
          ...mixes.map((m, i) => ({ value: String(i), label: m.name })),
        ]}
        onChange={(e) => {
          const chosen = mixes[Number(e.target.value)];
          if (chosen) onChange(chosen.mix);
        }}
      />
      {inspection?.warning && <p className="ta-secondary">{inspection.warning}</p>}
    </>
  );
}

const STARTER_MIX: AmbientMix = { rain: 40 };

/** Edits what a scene changes. Nothing plays or changes until it is run. */
export function SceneEditor({
  view,
  scene: original,
  isNew,
  narrow,
  onClose,
  onSaved,
}: {
  view: SceneLibrary;
  scene: Scene;
  isNew: boolean;
  narrow: boolean;
  onClose: () => void;
  onSaved: (scene: Scene, disarmed: boolean) => void;
}) {
  const presets = useEqPresets();
  // The version being edited. Another device can change it while this is open.
  const [base, setBase] = useState({ scope: view.scope, scene: original });
  const [draft, setDraft] = useState(original);
  const savedEndpoint = view.bindings[original.id]?.endpoint ?? null;
  const [endpoint, setEndpoint] = useState<SceneEndpoint | null>(savedEndpoint);
  const [open, setOpen] = useState<ReadonlySet<Part>>(new Set<Part>(isNew ? ["target"] : []));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [leaving, setLeaving] = useState(false);

  const set = (change: Partial<Scene>) => setDraft((d) => ({ ...d, ...change }));
  const shared = isShared(draft.target);
  const mapping = endpoint?.kind === draft.target ? endpoint : null;
  const scene = cleanScene(draft);
  const now = view.scenes.find((s) => s.id === original.id);
  const switched = view.scope !== base.scope;
  const deleted = !isNew && !now;
  const changedElsewhere = !isNew && !!now && !sameScene(now, base.scene);
  const dirty = !sameScene(draft, base.scene) || !sameEndpoint(mapping, savedEndpoint);
  const {
    preview,
    error: failed,
    checking,
  } = useScenePreview({ ...scene, name: scene.name || "Scene" }, { endpoint: mapping });
  const issues = preview?.issues ?? [];
  const issuesOf = (part?: Part) => issues.filter((i) => issuePart[i.component] === part);

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      let next = view;
      if (!now || !sameScene(scene, base.scene)) {
        next = await sceneStore.save(
          view,
          now ? view.scenes.map((s) => (s.id === scene.id ? scene : s)) : [...view.scenes, scene],
        );
        setBase({ scope: next.scope, scene: next.scenes.find((s) => s.id === scene.id) ?? scene });
      }
      const binding = next.bindings[scene.id];
      if (isMapped(scene.target) && mapping && !sameEndpoint(binding?.endpoint, mapping))
        next = await sceneStore.configure(next, scene.id, withEndpoint(binding, mapping));
      // The app fills in what a definition left out, so go on with its version.
      const saved = next.scenes.find((s) => s.id === scene.id) ?? scene;
      onSaved(saved, isArmed(view.bindings[scene.id]) && !isArmed(next.bindings[scene.id]));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  };

  const section = (part: Part, label: string, summary: string, children: ReactNode) => {
    const shown = open.has(part);
    const mine = issuesOf(part);
    return (
      <section className="app-scene-part" key={part}>
        <button
          type="button"
          className="app-scene-part__head"
          aria-expanded={shown}
          onClick={() =>
            setOpen((was) => {
              // Phones have room for one section at a time.
              const next = new Set(narrow ? [] : was);
              if (shown) next.delete(part);
              else next.add(part);
              return next;
            })
          }
        >
          <span className="app-scene-text">
            <span>{label}</span>
            <span className="ta-secondary">{summary || KEEP}</span>
          </span>
          <ChevronDown size={18} aria-hidden="true" />
        </button>
        <Issues list={mine} />
        {shown && (
          <div className="app-scene-part__body" role="group" aria-label={label}>
            {children}
          </div>
        )}
      </section>
    );
  };
  // A section's summary is what the whole scene would say about it alone.
  const says = (...keys: (keyof Scene)[]) =>
    describeScene(
      {
        ...Object.fromEntries(keys.map((key) => [key, scene[key]])),
        id: scene.id,
        name: scene.name,
        target: scene.target,
      },
      presets,
    ).join(" · ");
  const { volume, ceiling, normalization, crossfade, lighting, ambient, timer } = draft;
  const ambientMode = ambient?.mode ?? "keep";

  return (
    <Dialog
      open
      onClose={() => (dirty && !busy ? setLeaving(true) : onClose())}
      title={isNew ? "New scene" : `Edit ${base.scene.name}`}
      variant={narrow ? "sheet" : "dialog"}
      className="app-scene-dialog"
    >
      <form
        className="app-scene-editor"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <TextField
          label="Name"
          value={draft.name}
          maxLength={SCENE_NAME_LENGTH}
          placeholder="Evening"
          onChange={(e) => set({ name: e.target.value })}
        />
        <Issues list={issuesOf(undefined)} />
        <div className="app-scene-parts">
          {section(
            "target",
            "Where it plays",
            targetLabels[draft.target],
            <>
              <SelectField
                label="Destination"
                value={draft.target}
                options={(Object.keys(targetLabels) as Scene["target"][]).map((value) => ({
                  value,
                  label: targetLabels[value],
                }))}
                hint={
                  shared
                    ? "Controls that player. It doesn't move your music there."
                    : draft.target === "current"
                      ? "The output or receiver in use when the scene runs."
                      : undefined
                }
                onChange={(e) => set({ target: e.target.value as Scene["target"] })}
              />
              {isMapped(draft.target) && (
                <DestinationPicker
                  key={draft.target}
                  kind={draft.target}
                  value={mapping}
                  onChange={setEndpoint}
                />
              )}
            </>,
          )}
          {section(
            "volume",
            "Volume",
            says("volume", "ceiling"),
            <>
              <Pick
                label="Starting volume"
                options={keepOrSet}
                value={volume == null ? "keep" : "set"}
                onChange={(v) =>
                  set({ volume: v === "keep" ? null : Math.min(25, ceiling ?? 100) })
                }
              />
              {volume != null && (
                <Amount
                  label="Start at"
                  value={volume}
                  unit="%"
                  max={ceiling ?? 100}
                  disabled={ceiling === 0}
                  onChange={(v) => set({ volume: Math.min(v, ceiling ?? 100) })}
                />
              )}
              <Pick
                label="Highest volume"
                options={keepOrSet}
                value={ceiling == null ? "keep" : "set"}
                onChange={(v) => set({ ceiling: v === "keep" ? null : Math.max(40, volume ?? 0) })}
              />
              {ceiling != null && (
                <Amount
                  label="No louder than"
                  value={ceiling}
                  unit="%"
                  onChange={(v) =>
                    set({ ceiling: v, ...(volume != null && { volume: Math.min(v, volume) }) })
                  }
                />
              )}
              <p className="ta-tertiary">
                {shared
                  ? "The limit applies to this app. Other remotes and the device's own buttons can still go higher."
                  : "Changes Tonearm's own volume. Your system volume stays as it is."}
              </p>
            </>,
          )}
          {!shared &&
            section(
              "sound",
              "Sound",
              says("eq", "crossfeed", "normalization", "crossfade"),
              <>
                <SelectField
                  label="EQ"
                  value={draft.eq ?? "keep"}
                  options={[
                    { value: "keep", label: KEEP },
                    { value: "off", label: "Off" },
                    ...(presets ?? []).map((p) => ({ value: p.id, label: p.name })),
                    ...(draft.eq && draft.eq !== "off" && !presets?.some((p) => p.id === draft.eq)
                      ? [{ value: draft.eq, label: presetName(draft.eq) }]
                      : []),
                  ]}
                  onChange={(e) => set({ eq: e.target.value === "keep" ? null : e.target.value })}
                />
                <SelectField
                  label="Crossfeed"
                  value={draft.crossfeed ?? "keep"}
                  options={[{ value: "keep", label: KEEP }, ...CROSSFEED_LEVELS]}
                  onChange={(e) =>
                    set({
                      crossfeed:
                        CROSSFEED_LEVELS.find((l) => l.value === e.target.value)?.value ?? null,
                    })
                  }
                />
                <Pick
                  label="Loudness"
                  options={keepOffSet}
                  value={!normalization ? "keep" : normalization.mode === "off" ? "off" : "set"}
                  onChange={(v) =>
                    set({
                      normalization:
                        v === "keep"
                          ? null
                          : {
                              ...(normalization ?? DEFAULT_NORMALIZATION),
                              mode: v === "off" ? "off" : "auto",
                            },
                    })
                  }
                />
                {normalization && normalization.mode !== "off" && (
                  <NormalizationSetting
                    value={normalization}
                    onChange={(next) => set({ normalization: next })}
                  />
                )}
                <Pick
                  label="Crossfade"
                  options={keepOffSet}
                  value={!crossfade ? "keep" : crossfade.enabled ? "set" : "off"}
                  onChange={(v) =>
                    set({
                      crossfade:
                        v === "keep"
                          ? null
                          : { ...(crossfade ?? DEFAULT_CROSSFADE), enabled: v === "set" },
                    })
                  }
                />
                {crossfade?.enabled && (
                  <CrossfadeSetting
                    value={crossfade}
                    onChange={(next) => set({ crossfade: next })}
                  />
                )}
              </>,
            )}
          {!shared &&
            section(
              "lights",
              "Lights",
              says("lighting"),
              <>
                <Pick
                  label="Lights"
                  options={[
                    { value: "keep", label: KEEP },
                    { value: "off", label: "Off" },
                    { value: "ambient", label: "Ambient" },
                    { value: "reactive", label: "Reactive" },
                  ]}
                  value={lighting?.mode ?? "keep"}
                  onChange={(mode) =>
                    set({ lighting: mode === "keep" ? null : { ...lighting, mode } })
                  }
                />
                {lighting && lighting.mode !== "off" && (
                  <>
                    <Pick
                      label="Brightness"
                      options={keepOrSet}
                      value={lighting.brightness == null ? "keep" : "set"}
                      onChange={(v) =>
                        set({ lighting: { ...lighting, brightness: v === "keep" ? null : 50 } })
                      }
                    />
                    {lighting.brightness != null && (
                      <Amount
                        label="Light level"
                        min={1}
                        value={lighting.brightness}
                        unit="%"
                        onChange={(brightness) => set({ lighting: { ...lighting, brightness } })}
                      />
                    )}
                  </>
                )}
                <p className="ta-tertiary">
                  Changes lights that already follow this output. Add them in Settings, under
                  Playback.
                </p>
              </>,
            )}
          {draft.target !== "room" &&
            section(
              "ambient",
              "Ambient sound",
              says("ambient"),
              <>
                <Pick
                  label="Ambient sound"
                  options={[
                    { value: "keep", label: KEEP },
                    ...(shared
                      ? []
                      : ([
                          { value: "off", label: "Off" },
                          { value: "overlay", label: "Under the music" },
                        ] as const)),
                    { value: "source", label: "Instead of music" },
                  ]}
                  value={shared && ambientMode !== "source" ? "keep" : ambientMode}
                  onChange={(mode) => {
                    const mix = ambient && "mix" in ambient ? ambient.mix : STARTER_MIX;
                    if (mode === "keep") set({ ambient: null });
                    else if (mode === "off") set({ ambient: { mode } });
                    else if (mode === "source") set({ ambient: { mode, mix } });
                    else set({ ambient: { mode, mix, level: 15 } });
                  }}
                />
                {scene.ambient && "mix" in scene.ambient && (
                  <MixField
                    mix={scene.ambient.mix}
                    onChange={(mix) =>
                      ambient && "mix" in ambient && set({ ambient: { ...ambient, mix } })
                    }
                  />
                )}
                {scene.ambient?.mode === "overlay" && (
                  <>
                    <Amount
                      label="Background level"
                      value={scene.ambient.level}
                      unit="%"
                      onChange={(level) =>
                        ambient?.mode === "overlay" && set({ ambient: { ...ambient, level } })
                      }
                    />
                    <p className="ta-tertiary">
                      Mixing a sound under your music means playback is no longer bit-perfect.
                    </p>
                  </>
                )}
                {scene.ambient?.mode === "source" && (
                  <p className="ta-tertiary">
                    {shared
                      ? "Replaces that player's queue. Restore can pause the soundscape but can't bring the queue back."
                      : "Replaces the queue. Restore brings the queue back paused if playback is on this device."}
                  </p>
                )}
              </>,
            )}
          {section(
            "timer",
            "Sleep timer",
            says("timer"),
            <SelectField
              label="Sleep timer"
              value={
                !timer ? "keep" : timer.mode === "minutes" ? String(timer.minutes) : timer.mode
              }
              options={[
                { value: "keep", label: KEEP },
                { value: "off", label: "Off" },
                ...([15, 30, 45, 60] as const).map((minutes) => ({
                  value: String(minutes),
                  label: timerLabel({ mode: "minutes", minutes }),
                })),
                { value: "track", label: timerLabel({ mode: "track" }) },
                { value: "album", label: timerLabel({ mode: "album" }) },
              ]}
              onChange={(e) => {
                const v = e.target.value;
                if (v === "keep") set({ timer: null });
                else if (v === "off" || v === "track" || v === "album") set({ timer: { mode: v } });
                else set({ timer: { mode: "minutes", minutes: Number(v) as 15 | 30 | 45 | 60 } });
              }}
            />,
          )}
          {section(
            "playback",
            "Playback",
            scene.ambient?.mode === "source" ? "The soundscape starts playing" : says("transport"),
            scene.ambient?.mode === "source" ? (
              <p className="ta-secondary">
                The soundscape starts when the scene runs, so there is nothing to choose here.
              </p>
            ) : (
              <>
                <Pick
                  label="Playback"
                  options={[
                    { value: "keep", label: KEEP },
                    { value: "play", label: "Play" },
                    { value: "pause", label: "Pause" },
                  ]}
                  value={draft.transport ?? "keep"}
                  onChange={(v) => set({ transport: v === "keep" ? null : v })}
                />
                <p className="ta-tertiary">
                  Plays or pauses the queue that is already there. Restore doesn't start music
                  again.
                </p>
              </>
            ),
          )}
        </div>
        {!!preview?.warnings.length && (
          <ul className="app-scene-warnings ta-secondary" aria-label="Good to know">
            {preview.warnings.map((w) => (
              <li key={w}>{w}</li>
            ))}
          </ul>
        )}
        {!checking && issues.length > 0 && (
          <p className="ta-secondary">It can't run here yet. You can still save it.</p>
        )}
        {(switched || deleted || changedElsewhere) && !busy && (
          <div className="app-scene-row" role="alert">
            <p>
              {switched
                ? "You switched accounts. Close this and open the scene again."
                : deleted
                  ? "This scene was deleted on another device."
                  : "This scene changed on another device."}
            </p>
            {changedElsewhere && !switched && (
              <Button
                type="button"
                size="sm"
                onClick={() => {
                  setBase({ scope: view.scope, scene: now });
                  setDraft(now);
                  setEndpoint(savedEndpoint);
                }}
              >
                Load the new version
              </Button>
            )}
          </div>
        )}
        {(error ?? failed) && (
          <p className="app-error" role="alert">
            {error ?? failed}
          </p>
        )}
        {leaving ? (
          <div className="app-scene-row">
            <p>Close without saving?</p>
            <Button type="button" onClick={() => setLeaving(false)}>
              Keep editing
            </Button>
            <Button type="button" variant="ghost" onClick={onClose}>
              Discard changes
            </Button>
          </div>
        ) : (
          <div className="app-scene-row">
            <Button
              type="submit"
              variant="primary"
              disabled={
                busy || !scene.name || !(isNew || dirty) || switched || deleted || changedElsewhere
              }
            >
              {busy ? "Saving…" : "Save scene"}
            </Button>
            {!isNew && isArmed(view.bindings[original.id]) && !sameScene(scene, base.scene) && (
              <p className="ta-secondary">
                Saving turns off this scene's schedule and shortcuts here until you set them again.
              </p>
            )}
          </div>
        )}
      </form>
    </Dialog>
  );
}

const weekdays = Array.from({ length: DAYS }, (_, i) => i + 1);

/** Chooses where this device plays a scene and when it starts on its own. */
export function SceneSetupEditor({
  view,
  scene,
  narrow,
  onClose,
  onSaved,
}: {
  view: SceneLibrary;
  scene: Scene;
  narrow: boolean;
  onClose: () => void;
  onSaved: (setup: SceneSetup) => void;
}) {
  const [initial] = useState(() => ({ view, setup: liveSetup(view.bindings[scene.id]) }));
  const { setup: saved } = initial;
  const [endpoint, setEndpoint] = useState(saved.endpoint ?? null);
  const [onConnect, setOnConnect] = useState(!!saved.onConnect);
  const [shortcut, setShortcut] = useState(!!saved.shortcut);
  const [when, setWhen] = useState<"never" | "once" | "weekly">(saved.schedule?.kind ?? "never");
  const [now] = useState(() => new Date());
  const [once] = useState(() =>
    saved.schedule?.kind === "once" ? new Date(saved.schedule.atMs) : null,
  );
  const weekly = saved.schedule?.kind === "weekly" ? saved.schedule : null;
  const [offset, setOffset] = useState(() =>
    once
      ? Math.max(
          0,
          Array.from({ length: DAYS }, (_, i) => i).findIndex(
            (i) =>
              new Date(now.getFullYear(), now.getMonth(), now.getDate() + i).toDateString() ===
              once.toDateString(),
          ),
        )
      : 1,
  );
  const [hour, setHour] = useState(
    once ? once.getHours() : weekly ? Math.floor(weekly.minute / 60) : 21,
  );
  const [minute, setMinute] = useState(once ? once.getMinutes() : weekly ? weekly.minute % 60 : 0);
  const [days, setDays] = useState<number[]>(weekly?.days ?? weekdays);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const mapped = isMapped(scene.target);
  const { list } = useDestinations(scene.target === "output" ? "output" : null);
  const port = list?.find((d) => sameEndpoint(d.endpoint, endpoint));
  const key = endpoint?.kind === "output" ? endpoint.key : null;
  const others = view.scenes.filter((s) => s.id !== scene.id);
  const rival = key && others.find((s) => view.bindings[s.id]?.onConnect === key);
  const connectProblem = !endpoint
    ? "Choose an output first."
    : startsSound(scene)
      ? "Not for scenes that start playback."
      : rival
        ? `${rival.name} already runs when this output connects.`
        : !port && key !== saved.onConnect
          ? "Connect the output before enabling this trigger."
          : port && !port.trigger && key !== saved.onConnect
            ? "This output doesn't report when it connects."
            : null;
  const shortcutsUsed = others.filter((s) => view.bindings[s.id]?.shortcut).length;
  const shortcutProblem =
    mapped && !endpoint
      ? "Choose a destination first."
      : shortcutsUsed >= SHORTCUTS_MAX
        ? `${SHORTCUTS_MAX} scenes already have a shortcut.`
        : null;

  const schedule: SceneSetup["schedule"] =
    when === "once"
      ? { kind: "once", atMs: alarmTime(offset, hour, minute, now) }
      : when === "weekly"
        ? { kind: "weekly", days: [...days].sort((a, b) => a - b), minute: hour * 60 + minute }
        : null;
  const setup: SceneSetup = {
    ...(mapped && endpoint && { endpoint }),
    ...(schedule && { schedule }),
    ...(onConnect && !connectProblem && key && { onConnect: key }),
    ...(shortcut && !shortcutProblem && { shortcut: true }),
  };
  const { preview, error: failed } = useScenePreview(scene, setup);
  const current = view.scenes.find((s) => s.id === scene.id);
  const changed =
    view.scope !== initial.view.scope || !current || !sameScene(current, scene)
      ? "This scene changed. Close this and open it again."
      : null;
  const blocked =
    changed ??
    (when === "weekly" && !days.length
      ? "Choose at least one day."
      : when !== "never" && mapped && !endpoint
        ? "Choose a destination before setting a schedule."
        : null);

  return (
    <Dialog
      open
      onClose={onClose}
      title={`${scene.name} on this device`}
      variant={narrow ? "sheet" : "dialog"}
      className="app-scene-dialog"
    >
      <form
        className="app-scene-editor"
        onSubmit={(e) => {
          e.preventDefault();
          if (schedule?.kind === "once" && schedule.atMs <= Date.now()) {
            setError("Choose a time later than now.");
            return;
          }
          setBusy(true);
          setError(null);
          sceneStore.configure(view, scene.id, setup).then(
            () => onSaved(setup),
            (e: unknown) => {
              setError(errorText(e));
              setBusy(false);
            },
          );
        }}
      >
        <p className="ta-secondary">
          These choices stay on this device. Changing the scene, here or elsewhere, turns off
          everything but the destination.
        </p>
        {isMapped(scene.target) && (
          <DestinationPicker
            kind={scene.target}
            value={endpoint}
            onChange={(next) => {
              if (!sameEndpoint(next, endpoint)) setOnConnect(false);
              setEndpoint(next);
            }}
          />
        )}
        <Issues list={(preview?.issues ?? []).filter((i) => i.component === "target")} />
        <Pick
          label="Run on a schedule"
          options={[
            { value: "never", label: "Off" },
            { value: "once", label: "Once" },
            { value: "weekly", label: "Every week" },
          ]}
          value={when}
          onChange={setWhen}
        />
        {when === "once" && (
          <SelectField
            label="Day"
            options={Array.from({ length: DAYS }, (_, i) => ({
              value: String(i),
              label: dayLabel(i, now),
            }))}
            value={String(offset)}
            onChange={(e) => setOffset(Number(e.target.value))}
          />
        )}
        {when === "weekly" && (
          <div className="app-scene-days" role="group" aria-label="Days">
            {weekdays.map((d) => (
              <Button
                key={d}
                type="button"
                size="sm"
                variant={days.includes(d) ? "glass" : "ghost"}
                aria-pressed={days.includes(d)}
                aria-label={dayName(d, "long")}
                onClick={() =>
                  setDays(days.includes(d) ? days.filter((o) => o !== d) : [...days, d])
                }
              >
                {dayName(d)}
              </Button>
            ))}
          </div>
        )}
        {when !== "never" && (
          <>
            <div className="app-connect-time">
              <SelectField
                label="Hour"
                options={HOURS.map((h) => ({ value: String(h), label: hourLabel(h) }))}
                value={String(hour)}
                onChange={(e) => setHour(Number(e.target.value))}
              />
              <SelectField
                label="Minute"
                options={[...new Set([...MINUTES, minute])]
                  .sort((a, b) => a - b)
                  .map((m) => ({ value: String(m), label: String(m).padStart(2, "0") }))}
                value={String(minute)}
                onChange={(e) => setMinute(Number(e.target.value))}
              />
            </div>
            <p className="ta-tertiary">
              Runs only while Tonearm is running, and won't wake a sleeping device. It's skipped if
              something is playing.
            </p>
          </>
        )}
        {scene.target === "output" && (
          <Checkbox
            label={`Run when ${port?.label ?? "this output"} connects`}
            hint={connectProblem ?? "Skipped if something is playing."}
            checked={onConnect && !connectProblem}
            disabled={!!connectProblem}
            onChange={(e) => setOnConnect(e.target.checked)}
          />
        )}
        {view.shortcuts && (
          <Checkbox
            label="Add to shortcuts and the Listening scenes widget"
            hint={
              shortcutProblem ??
              "Pressing it runs the scene at once, even if something else is playing."
            }
            checked={shortcut && !shortcutProblem}
            disabled={!!shortcutProblem}
            onChange={(e) => setShortcut(e.target.checked)}
          />
        )}
        {(error ?? blocked ?? failed) && (
          <p className="app-error" role="alert">
            {error ?? blocked ?? failed}
          </p>
        )}
        <div className="app-scene-row">
          <Button type="submit" variant="primary" disabled={busy || !!blocked}>
            Save for this device
          </Button>
          <Button type="button" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
