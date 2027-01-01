/**
 * The ambient sound mixer. "Your mix" lists only the sounds added to it;
 * Add sound opens a searchable picker of every sound the app can make, and
 * each sound's settings open on their own. Saved mixes, length, quality,
 * variation, live preview and the sleep timer sit around that. It works
 * offline and without a server. Play makes a track on this device; the cast
 * player swaps in a server track for shared receivers and other players.
 * See docs/ambient-mixer-ui-plan.md.
 */
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  ArrowLeft,
  ChevronDown,
  FolderOpen,
  Play,
  Plus,
  Save,
  Shuffle,
  Trash2,
  Undo2,
  Waves,
} from "lucide-react";
import {
  Button,
  Dialog,
  EmptyState,
  Glass,
  IconButton,
  SelectField,
  Tabs,
  TextField,
} from "@tonearm/design";
import {
  ambient,
  errorText,
  inTauri,
  type AmbientCatalogue,
  type AmbientMix,
  type AmbientPosition,
  type AmbientPreset,
  type AmbientQuality,
  type AmbientSettings,
  type Track,
} from "./bridge";
import { ambientCover } from "./ambientArt";
import {
  DEFAULT_MINUTES,
  bytesText,
  canonical,
  complete,
  layerName,
  levelsOf,
  minutesOf,
  mixOf,
  nameProblem,
  newSeed,
  omit,
  pcmText,
  qualityLabel,
  qualityName,
  rateText,
  chosenSeed,
  sameMix,
  sceneOf,
  withScene,
  settingsProblem,
  soundsOf,
  startLevel,
  starterNamed,
  totalLevel,
  unknownLayers,
  withPosition,
  type Layer,
} from "./ambientMix";
import {
  appliedMix,
  setApplied,
  useInspection,
  usePreview,
  type PreviewTarget,
} from "./ambientHooks";
import {
  HEADPHONES_NOTE,
  MixRow,
  SoundEditor,
  soundSettings,
  withSoundSettings,
} from "./AmbientControls";
import { AmbientPicker, type CategoryFilter } from "./AmbientPicker";
import { AmbientSounds } from "./AmbientSounds";
import { PositionEditor, SceneEditor } from "./AmbientScene";
import { TimelineEditor } from "./TimelineEditor";
import { WeatherPanel, useWeather } from "./AmbientWeather";
import { changesText, cueProblems } from "./ambientCues";
import { forgetPlain, plainOf, rememberPlain } from "./ambientPlain";
import { destination } from "./ambientTimeline";
import { MusicOverlay } from "./AmbientOverlay";
import { Head } from "./screens";

export { minutesOf, mixOf, nameProblem, presetOf } from "./ambientMix";
export type { PreviewTarget } from "./ambientHooks";

/** The sounds in a saved mix and its length, for lists. */
function summary(mix: AmbientMix, catalogue: AmbientCatalogue | null): string {
  const names = new Map(soundsOf(catalogue).map((s) => [s.id, s.name]));
  const ids = [
    ...Object.keys(levelsOf(mix, catalogue?.defaults, catalogue?.sounds)),
    ...unknownLayers(mix, catalogue?.sounds),
  ];
  const sounds = ids.map((id) => names.get(id) ?? id).join(", ");
  const changes = mix.timeline?.length ? ` · ${changesText(mix.timeline.length)}` : "";
  return `${sounds || "No sounds"} · ${mix.minutes ?? DEFAULT_MINUTES} min${changes}`;
}

export function AmbientMixer({
  initial,
  sleepTimer,
  onPlay,
  playing,
  castingTo,
  overlayWaiting = false,
  narrow = false,
}: {
  /** A mix or a single sound to start from. A new mix starts empty. */
  initial?: AmbientPreset | undefined;
  /** The app's sleep timer button. */
  sleepTimer?: ReactNode;
  onPlay: (tracks: Track[], start: number) => void;
  /** The local ambient track loaded on this device, for live preview. */
  playing?: PreviewTarget | null | undefined;
  /** The receiver or player music goes to, when it isn't this device. */
  castingTo?: string | null | undefined;
  /** Music overlays wait for the next local PCM track. */
  overlayWaiting?: boolean;
  /** Phones: one column, with the picker and settings in sheets. */
  narrow?: boolean | undefined;
}) {
  const available = inTauri();
  const [catalogue, setCatalogue] = useState<AmbientCatalogue | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const start = initial ?? null;
  const [name, setName] = useState(start?.name ?? "");
  // The sounds in the mix, in order, with their levels. Muted ones are 0.
  const [levels, setLevels] = useState<Record<string, number>>(() => levelsOf(start?.mix ?? {}));
  // A muted sound's last level, to come back to.
  const [remembered, setRemembered] = useState<Record<string, number>>({});
  const [timeline, setTimeline] = useState(start?.mix.timeline);
  const [minutesText, setMinutesText] = useState(String(start?.mix.minutes ?? DEFAULT_MINUTES));
  // Null until the catalogue says what the defaults are, or with an older app backend.
  const [settings, setSettings] = useState<AmbientSettings | null>(null);
  // On wide screens a sound's settings replace the picker in the side pane.
  const [editing, setEditing] = useState<{
    id: string;
    before: unknown;
    position: AmbientPosition | undefined;
  } | null>(null);
  const [picking, setPicking] = useState(false);
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<CategoryFilter>("all");
  const pickerScroll = useRef(0);
  const [showSaved, setShowSaved] = useState(false);
  const [saveAs, setSaveAs] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [optionsOpen, setOptionsOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const rows = useRef(new Map<string, HTMLLIElement>());
  const focusRow = useRef<string | null>(null);
  const preview = usePreview(castingTo ? null : (playing ?? null));

  const load = (c: AmbientCatalogue, p: AmbientPreset) => {
    setName(p.name);
    setLevels(levelsOf(p.mix, c.defaults, c.sounds));
    setRemembered({});
    setTimeline(p.mix.timeline);
    setMinutesText(String(p.mix.minutes ?? DEFAULT_MINUTES));
    if (c.defaults) setSettings(complete(c.defaults, p.mix.settings, c.sounds));
    setEditing(null);
  };
  useEffect(() => {
    if (!available) return;
    let live = true;
    ambient.get().then(
      (c) => {
        if (!live) return;
        setCatalogue(c);
        // The first built-in is White noise. Only include it when chosen.
        if (start) load(c, start);
        else if (c.defaults)
          setSettings(c.soundscapes ? withScene(c.defaults, { layout: "auto" }) : c.defaults);
      },
      (e: unknown) => {
        if (live) setLoadError(errorText(e));
      },
    );
    return () => {
      live = false;
    };
    // Loaded once; `start` only matters for the first load.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [available]);

  // A sound added from the phone sheet gets focus once its row is there.
  useEffect(() => {
    const id = focusRow.current;
    const row = id ? rows.current.get(id) : undefined;
    if (!row) return;
    focusRow.current = null;
    row.querySelector<HTMLElement>("input, [role=slider]")?.focus();
  });

  const sounds = useMemo(() => soundsOf(catalogue), [catalogue]);
  const entries = useMemo(() => new Map(sounds.map((s) => [s.id, s])), [sounds]);
  const defs = catalogue?.sounds;
  const defaults = catalogue?.defaults ?? null;
  const minutes = minutesOf(minutesText);
  const settingsError = settingsProblem(settings);
  const trimmed = name.trim();
  const problem = nameProblem(name);
  const saved = catalogue?.saved.find((p) => p.name === trimmed);
  const builtin = starterNamed(catalogue, trimmed);
  const draft = mixOf(levels, minutes ?? DEFAULT_MINUTES, settings, defaults, defs);
  if (timeline?.length) draft.timeline = timeline;
  const unknown = unknownLayers(draft, defs);
  const total = totalLevel(draft);
  const empty = Object.keys(levels).length === 0 && unknown.length === 0;
  const silent = total === 0;
  const cues = timeline ?? [];
  const cueError = cueProblems(cues, minutes ?? DEFAULT_MINUTES, catalogue).some(Boolean)
    ? "A change in the timeline needs fixing first."
    : null;
  const playable = !!minutes && !settingsError && !silent && !cueError;
  const mix = playable ? draft : null;
  // The weather only ever changes a copy: the draft, and what's saved, stay as they are.
  const weather = useWeather(mix, !!castingTo, castingTo ?? null);
  const weathered = weather.preview;
  const [takenOut, setTakenOut] = useState<number | null>(null);
  const plainPlaying = playing && !castingTo && !appliedMix(playing.id) && plainOf(playing.id);
  const changed = (p: AmbientPreset | undefined) =>
    !!p && !!minutes && !sameMix(p.mix, draft, defaults, defs);
  const inspection = useInspection(mix);
  const headphones =
    inspection?.headphonesRecommended ??
    Object.entries(levels).some(([id, l]) => l > 0 && entries.get(id)?.headphones);

  // Live preview follows every valid edit; length and quality wait for Play.
  // A silent draft is never sent: the queued mix plays until a sound is back.
  const previewKey = !preview.active
    ? ""
    : silent
      ? "silent"
      : settingsError || cueError
        ? "hold"
        : canonical(weathered ?? draft);
  const sendPreview = useRef(preview.send);
  const draftRef = useRef(weathered ?? draft);
  useEffect(() => {
    sendPreview.current = preview.send;
    draftRef.current = weathered ?? draft;
  });
  useEffect(() => {
    if (previewKey && previewKey !== "hold")
      sendPreview.current(previewKey === "silent" ? null : draftRef.current);
  }, [previewKey]);

  if (!available)
    return <p className="ta-secondary">Ambient sound is made by the Tonearm app on this device.</p>;

  const changes = () => {
    setStatus(null);
    setError(null);
  };
  const setLevel = (id: string, level: number) => {
    setLevels((l) => ({ ...l, [id]: level }));
    if (level > 0) setRemembered((r) => ({ ...r, [id]: level }));
    changes();
  };
  const toggleMute = (id: string) => {
    const level = levels[id] ?? 0;
    if (level > 0) {
      setRemembered((r) => ({ ...r, [id]: level }));
      setLevels((l) => ({ ...l, [id]: 0 }));
    } else setLevels((l) => ({ ...l, [id]: remembered[id] ?? startLevel(id, defs) }));
    changes();
  };
  const add = (id: string) => {
    const entry = entries.get(id);
    if (!entry || id in levels) return;
    setLevels((l) => ({ ...l, [id]: entry.level }));
    if (!entry.legacy)
      setSettings((s) => (s && !s.layers?.[id] ? withSoundSettings(s, id, {}) : s));
    changes();
    setStatus(`Added ${entry.name}.`);
    if (narrow) {
      setPicking(false);
      focusRow.current = id;
    }
  };
  const remove = (id: string) => {
    setLevels((l) => omit(l, id));
    setSettings((s) => {
      if (!s) return s;
      const rest = withPosition(s, id);
      // A removed original sound goes back to its defaults, so it doesn't come back muted.
      if (id in layerName)
        return defaults ? withSoundSettings(rest, id, defaults[id as Layer]) : rest;
      return withSoundSettings(rest, id, undefined);
    });
    if (editing?.id === id) setEditing(null);
    changes();
    setStatus(`Removed ${entries.get(id)?.name ?? id}.`);
  };
  const edit = (id: string) => {
    if (!settings) return;
    if (editing?.id === id) {
      setEditing(null);
      return;
    }
    setPicking(false);
    setEditing({
      id,
      before: soundSettings(settings, id),
      position: sceneOf(settings.scene).positions[id],
    });
  };
  const cancelEdit = () => {
    if (editing && settings) {
      const restored = withSoundSettings(settings, editing.id, editing.before);
      setSettings(withPosition(restored, editing.id, editing.position));
    }
    setEditing(null);
  };
  const choose = (p: AmbientPreset) => {
    if (catalogue) load(catalogue, p);
    setShowSaved(false);
    changes();
  };
  const run = (work: () => Promise<void>) => {
    setBusy(true);
    changes();
    work()
      .catch((e: unknown) => setError(errorText(e)))
      .finally(() => setBusy(false));
  };
  const play = () => {
    if (!mix) return;
    run(async () => {
      const title = trimmed || "Ambient mix";
      const { mix: heard, changed, note } = await weather.prepare(mix);
      if (!weather.isCurrent(changed)) return;
      const track = await ambient.track({ name: title, mix: heard });
      if (!weather.isCurrent(changed)) return;
      if (changed) rememberPlain(track.id, { name: title, mix });
      else forgetPlain(track.id);
      preview.end();
      onPlay([track], 0);
      if (note) setStatus(note);
    });
  };
  const save = (as: string) => {
    if (!catalogue || !mix) return;
    run(async () => {
      const list = await ambient.save({ name: as, mix });
      setCatalogue((c) => (c ? { ...c, saved: list } : c));
      setName(as);
      setSaveAs(null);
      setStatus(`Saved ${as}.`);
    });
  };
  const removeSaved = (n: string) => {
    setDeleting(null);
    run(async () => {
      const list = await ambient.remove(n);
      setCatalogue((c) => (c ? { ...c, saved: list } : c));
      setStatus(`Deleted ${n}.`);
    });
  };
  const setOption = (change: Partial<AmbientSettings>) => {
    setSettings((s) => (s ? { ...s, ...change } : s));
    changes();
  };

  const editingEntry = editing ? entries.get(editing.id) : undefined;
  const updateSettings = (next: AmbientSettings) => {
    setSettings(next);
    changes();
  };
  const editor = editingEntry && settings && defaults && catalogue && (
    <div key={editingEntry.id} className="app-ambient__panel">
      <SoundEditor
        entry={editingEntry}
        settings={settings}
        defaults={defaults}
        catalogue={catalogue}
        onChange={updateSettings}
      />
      {catalogue.soundscapes && !editingEntry.headphones && (
        <PositionEditor id={editingEntry.id} settings={settings} onChange={updateSettings} />
      )}
    </div>
  );
  const picker = (
    <AmbientPicker
      sounds={sounds}
      inMix={new Set([...Object.keys(levels), ...unknown])}
      query={query}
      category={category}
      onQuery={setQuery}
      onCategory={setCategory}
      onAdd={add}
      onEdit={edit}
      scroll={pickerScroll}
    />
  );
  const addButton = (
    <div className="app-ambient__actions">
      <Button
        icon={<Plus size={16} />}
        disabled={!catalogue}
        onClick={() => (narrow ? setPicking(true) : setEditing(null))}
      >
        Add sound
      </Button>
    </div>
  );

  const quality = settings?.quality;
  const options = (
    <div className="app-ambient__options" id="ambient-options">
      <TextField
        label="Length in minutes"
        inputMode="numeric"
        value={minutesText}
        hint={minutes ? "From 1 to 360 minutes." : undefined}
        error={minutes ? undefined : "Enter whole minutes from 1 to 360."}
        onChange={(e) => {
          setMinutesText(e.target.value);
          changes();
        }}
      />
      {settings && catalogue && quality && (
        <SelectField
          label="Quality"
          value={quality}
          options={catalogue.qualities.map((q) => ({ value: q, label: qualityLabel(q) }))}
          onChange={(e) => setOption({ quality: e.target.value as AmbientQuality })}
        />
      )}
      {settings && catalogue && quality === "custom" && (
        <>
          <SelectField
            label="Sample rate"
            value={String(settings.sampleRate)}
            options={catalogue.rates.map((r) => ({ value: String(r), label: rateText(r) }))}
            onChange={(e) => setOption({ sampleRate: Number(e.target.value) })}
          />
          <SelectField
            label="Bit depth"
            value={String(settings.bitDepth)}
            options={catalogue.bitDepths.map((b) => ({ value: String(b), label: `${b}-bit` }))}
            onChange={(e) => setOption({ bitDepth: Number(e.target.value) })}
          />
        </>
      )}
      {settings && (
        <div className="app-ambient__variation">
          <Button
            size="sm"
            icon={<Shuffle size={16} />}
            onClick={() => setOption({ seed: newSeed(settings.seed) })}
          >
            New variation
          </Button>
          <span className="ta-tertiary">
            {chosenSeed(settings.seed)
              ? `Always plays variation ${settings.seed.toLocaleString()}`
              : "Starts differently each time you play it"}
          </span>
        </div>
      )}
      {narrow && sleepTimer && <div className="app-ambient__sleep">{sleepTimer}</div>}
    </div>
  );

  const help = empty
    ? "Add a sound to start a mix."
    : silent
      ? "Unmute or turn up a sound to play the mix."
      : (settingsError ??
        cueError ??
        status ??
        (castingTo
          ? `Changes play on ${castingTo} when you press Play.`
          : preview.active
            ? "You’re hearing your changes. Length and quality change when you press Play. Revert goes back to the playing mix."
            : builtin
              ? "Starter mixes can’t be changed. Use Save as to keep your version."
              : playing
                ? `Turn on live preview to hear changes on ${playing.title} as you make them.`
                : "Press Play to hear the mix."));

  const presetList = (list: AmbientPreset[], removable: boolean) => (
    <ul className="app-ambient-saved">
      {list.map((p) => (
        <li key={p.name}>
          <img src={ambientCover(p.mix)} alt="" />
          <span className="app-ambient-saved__text">
            <span>{p.name}</span>
            <span className="ta-tertiary">{summary(p.mix, catalogue)}</span>
          </span>
          <Button size="sm" aria-label={`Open ${p.name}`} onClick={() => choose(p)}>
            Open
          </Button>
          {removable && (
            <IconButton
              label={`Delete ${p.name}`}
              icon={<Trash2 size={18} />}
              onClick={() => setDeleting(p.name)}
            />
          )}
        </li>
      ))}
    </ul>
  );

  const saveAsProblem =
    saveAs === null
      ? null
      : (nameProblem(saveAs) ??
        (starterNamed(catalogue, saveAs.trim())
          ? "Starter mixes keep their names. Choose another."
          : null));

  return (
    <div className="app-ambient" data-layout={narrow ? "narrow" : "wide"}>
      <div className="app-ambient__main">
        {loadError && (
          <p className="app-error" role="alert">
            {loadError}
          </p>
        )}
        <div className="app-ambient__head">
          {/* The cover follows the draft, so it changes as the mix does. */}
          <img className="app-ambient__cover" src={ambientCover(draft)} alt="" />
          <div className="app-ambient__name">
            <TextField
              label="Name"
              value={name}
              maxLength={128}
              onChange={(e) => {
                setName(e.target.value);
                changes();
              }}
            />
            {(changed(saved) || (!saved && changed(builtin))) && (
              <span className="ta-tertiary">Unsaved changes</span>
            )}
          </div>
          <div className="app-ambient__files">
            <Button icon={<FolderOpen size={16} />} onClick={() => setShowSaved(true)}>
              Saved
            </Button>
            <Button
              icon={<Save size={16} />}
              disabled={!catalogue || busy || !mix || !!problem || !!builtin}
              onClick={() => save(trimmed)}
            >
              {saved ? "Save changes" : "Save mix"}
            </Button>
            <Button
              variant="ghost"
              disabled={!catalogue || busy || !mix}
              onClick={() => setSaveAs(trimmed)}
            >
              Save as
            </Button>
          </div>
        </div>

        <section className="app-ambient__mix" aria-labelledby="ambient-mix">
          <h2 id="ambient-mix" className="ta-label">
            Your mix
          </h2>
          {empty ? (
            <EmptyState
              icon={<Waves size={22} />}
              title="No sounds yet"
              body="Add a sound to start a mix. Nothing plays until you press Play."
              action={addButton}
            />
          ) : (
            <>
              <ul className="app-ambient__rows">
                {Object.entries(levels).map(([id, level]) => {
                  const entry = entries.get(id);
                  return (
                    <MixRow
                      key={id}
                      id={id}
                      name={entry?.name ?? id}
                      level={level}
                      editing={editing?.id === id}
                      editable={!!settings && !!entry}
                      onLevel={(v) => setLevel(id, v)}
                      onMute={() => toggleMute(id)}
                      onEdit={() => edit(id)}
                      onRemove={() => remove(id)}
                      rowRef={(el) => {
                        if (el) rows.current.set(id, el);
                        else rows.current.delete(id);
                      }}
                    />
                  );
                })}
                {unknown.map((id) => (
                  <MixRow
                    key={id}
                    id={id}
                    name={id}
                    level={0}
                    editing={false}
                    editable={false}
                    notice="This version of the app can’t edit this sound. It stays in the mix as it is."
                    onLevel={() => undefined}
                    onMute={() => undefined}
                    onEdit={() => undefined}
                    onRemove={() => remove(id)}
                    rowRef={() => undefined}
                  />
                ))}
              </ul>
              {addButton}
            </>
          )}
          {total > 100 && (
            <p className="ta-tertiary">
              The levels add up to more than 100, so they’re turned down together.
            </p>
          )}
        </section>

        <section className="app-ambient__more" aria-label="Options">
          {settings && catalogue?.soundscapes && (
            <>
              {!empty && <SceneEditor settings={settings} onChange={updateSettings} />}
              {!empty && catalogue.timelines && (
                <TimelineEditor
                  start={destination(draft)}
                  cues={cues}
                  minutes={minutes ?? DEFAULT_MINUTES}
                  catalogue={catalogue}
                  narrow={narrow}
                  onChange={(next) => {
                    setTimeline(next.length ? next : undefined);
                    changes();
                  }}
                />
              )}
              {!empty && (
                <WeatherPanel
                  weather={weather}
                  output={castingTo ?? null}
                  shared={!!castingTo}
                  playable={!!mix}
                  onTakeOut={
                    playing && plainPlaying && takenOut !== playing.id
                      ? () => {
                          void ambient.preview(playing.id, plainPlaying.mix).then(
                            () => {
                              setApplied(playing.id, plainPlaying.mix);
                              setTakenOut(playing.id);
                            },
                            (e: unknown) => setError(errorText(e)),
                          );
                        }
                      : undefined
                  }
                />
              )}
              <MusicOverlay
                catalogue={catalogue}
                mix={mix}
                casting={!!castingTo}
                waiting={overlayWaiting || !!playing}
                onLoad={(active) => choose({ name: "", mix: active })}
              />
            </>
          )}
          {narrow ? (
            <>
              <Button
                variant="ghost"
                className="app-ambient__disclosure"
                aria-expanded={optionsOpen}
                aria-controls="ambient-options"
                icon={<ChevronDown size={16} />}
                onClick={() => setOptionsOpen((o) => !o)}
              >
                {[
                  "Options",
                  `${minutes ?? "?"} min`,
                  quality && qualityName[quality],
                  settings &&
                    chosenSeed(settings.seed) > 0 &&
                    `Variation ${settings.seed.toLocaleString()}`,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </Button>
              {optionsOpen && options}
            </>
          ) : (
            options
          )}
          {inspection && (
            <div className="app-ambient__inspection" role="status">
              {inspection.warning && <p className="app-ambient__warning">{inspection.warning}</p>}
              <p className="ta-tertiary">
                {inspection.automatic
                  ? `Auto starts at ${pcmText(inspection.format)} and follows what your output accepts.`
                  : `Made at ${pcmText(inspection.format)} on this device; your output may convert it.`}{" "}
                {inspection.channels === 8 && "Up to 7.1 on compatible outputs. "}
                {inspection.channels === 6 && "Up to 5.1 on compatible outputs. "}
                From a server: {pcmText(inspection.server.format)},{" "}
                {bytesText(inspection.server.byteLength)} for the full length. Signal Path shows the
                format while it plays.
              </p>
            </div>
          )}
          {headphones && <p className="app-ambient__warning">{HEADPHONES_NOTE}</p>}
        </section>

        <Glass level="regular" flat={!narrow} className="app-ambient__playbar">
          <div className="app-ambient__actions">
            <Button
              variant="primary"
              icon={<Play size={16} />}
              disabled={busy || !playable}
              onClick={play}
            >
              Play
            </Button>
            {playing && !castingTo && (
              <Button
                aria-pressed={preview.active}
                disabled={!preview.active && !playable}
                onClick={preview.active ? preview.revert : preview.start}
              >
                Live preview
              </Button>
            )}
            {preview.active && (
              <Button variant="ghost" icon={<Undo2 size={16} />} onClick={preview.revert}>
                Revert
              </Button>
            )}
            {!narrow && sleepTimer && <span className="app-ambient__sleep">{sleepTimer}</span>}
          </div>
          <p className="ta-tertiary app-ambient__output">Plays on {castingTo ?? "this device"}</p>
        </Glass>
        <p className="ta-tertiary app-ambient__note" role="status">
          {help}
        </p>
        {error && (
          <p className="app-error" role="alert">
            {error}
          </p>
        )}
      </div>

      {!narrow && (
        <Glass as="aside" level="regular" className="app-ambient__pane" aria-label="Sounds">
          {editor && editingEntry ? (
            <div className="app-ambient__editor">
              <div className="app-ambient__editor-head">
                <Button
                  variant="ghost"
                  size="sm"
                  icon={<ArrowLeft size={16} />}
                  onClick={() => setEditing(null)}
                >
                  Back to sounds
                </Button>
                <Button variant="ghost" size="sm" onClick={cancelEdit}>
                  Cancel changes
                </Button>
              </div>
              <h2 className="ta-title">{editingEntry.name}</h2>
              {editor}
            </div>
          ) : (
            picker
          )}
        </Glass>
      )}

      {narrow && (
        <>
          <Dialog
            open={picking}
            onClose={() => setPicking(false)}
            title="Add sound"
            variant="sheet"
            swipeToClose
            className="app-ambient-sheet"
          >
            {picking && picker}
          </Dialog>
          <Dialog
            open={!!editor}
            onClose={() => setEditing(null)}
            title={editingEntry ? `${editingEntry.name} settings` : ""}
            variant="sheet"
            swipeToClose
            actions={
              <>
                <Button onClick={cancelEdit}>Cancel</Button>
                <Button variant="primary" onClick={() => setEditing(null)}>
                  Done
                </Button>
              </>
            }
          >
            {editor}
          </Dialog>
        </>
      )}

      <Dialog
        open={showSaved}
        onClose={() => setShowSaved(false)}
        title="Saved mixes"
        variant={narrow ? "sheet" : "dialog"}
        swipeToClose={narrow}
      >
        {showSaved && (
          <div className="app-ambient-saved__groups">
            {catalogue?.saved.length ? (
              presetList(catalogue.saved, true)
            ) : (
              <p className="ta-secondary">No saved mixes yet. Save a mix to find it here.</p>
            )}
            {!!catalogue?.builtins.length && (
              <>
                <h3 className="ta-label">Starter mixes</h3>
                {presetList(catalogue.builtins, false)}
              </>
            )}
            {!!catalogue?.timelines?.length && (
              <>
                <h3 className="ta-label">Timelines</h3>
                {presetList(catalogue.timelines, false)}
              </>
            )}
          </div>
        )}
      </Dialog>
      <Dialog
        open={saveAs !== null}
        onClose={() => setSaveAs(null)}
        title="Save as"
        actions={
          <>
            <Button onClick={() => setSaveAs(null)}>Cancel</Button>
            <Button
              variant="primary"
              disabled={busy || !!saveAsProblem || !mix}
              onClick={() => {
                if (saveAs !== null) save(saveAs.trim());
              }}
            >
              Save
            </Button>
          </>
        }
      >
        <TextField
          label="New name"
          value={saveAs ?? ""}
          maxLength={128}
          error={saveAs?.trim() ? (saveAsProblem ?? undefined) : undefined}
          hint={
            catalogue?.saved.some((p) => p.name === saveAs?.trim())
              ? "Replaces your saved mix with this name."
              : "Saved on this device."
          }
          onChange={(e) => setSaveAs(e.target.value)}
        />
      </Dialog>
      <Dialog
        open={deleting !== null}
        onClose={() => setDeleting(null)}
        title={`Delete ${deleting ?? ""}?`}
        actions={
          <>
            <Button onClick={() => setDeleting(null)}>Cancel</Button>
            <Button
              variant="primary"
              onClick={() => {
                if (deleting) removeSaved(deleting);
              }}
            >
              Delete mix
            </Button>
          </>
        }
      >
        <p className="ta-secondary">The mix is removed from this device.</p>
      </Dialog>
    </div>
  );
}

type PanelProps = Parameters<typeof AmbientMixer>[0] & {
  /** The track playing now, to mark and change the sound it plays. */
  current?: Track | null | undefined;
  dsd?: boolean;
};

/**
 * Two ways in: Sounds plays one sound at a time with a tap; Mixer layers
 * several. A sound carried over from Sounds, or a queued mix to change,
 * opens the mixer.
 */
export function AmbientPanel({ current = null, dsd = false, ...props }: PanelProps) {
  const [tab, setTab] = useState<"sounds" | "mixer">(props.initial ? "mixer" : "sounds");
  // A sound carried into the mixer starts it afresh.
  const [carried, setCarried] = useState<{ preset: AmbientPreset; n: number } | null>(null);
  const local = !props.castingTo && !!current?.ambient;
  if (!inTauri())
    return <p className="ta-secondary">Ambient sound is made by the Tonearm app on this device.</p>;
  return (
    <Tabs
      label="Ambient sound"
      className="app-ambient-tabs"
      value={tab}
      onChange={setTab}
      tabs={[
        {
          id: "sounds",
          label: "Sounds",
          content: (
            <AmbientSounds
              current={current}
              local={local}
              castingTo={props.castingTo}
              narrow={props.narrow}
              sleepTimer={props.sleepTimer}
              onPlay={props.onPlay}
              onOpenMixer={(preset) => {
                setCarried((c) => ({ preset, n: (c?.n ?? 0) + 1 }));
                setTab("mixer");
              }}
            />
          ),
        },
        {
          id: "mixer",
          label: "Mixer",
          content: (
            <AmbientMixer
              key={carried?.n ?? 0}
              {...props}
              overlayWaiting={!current || dsd || !!current.ambient || !!current.provider?.ambient}
              initial={carried?.preset ?? props.initial}
            />
          ),
        },
      ]}
    />
  );
}

/** Ambient sound as its own page. */
export function AmbientScreen(props: PanelProps) {
  return (
    <div className="app-ambient-page">
      <Head title="Ambient sound">
        <p className="ta-secondary">
          Nature, everyday and synthetic sounds made on this device, even offline.
        </p>
      </Head>
      <AmbientPanel {...props} />
    </div>
  );
}
