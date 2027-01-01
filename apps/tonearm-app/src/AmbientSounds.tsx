/**
 * The Sounds tab: every ambient sound on its own. Tap one to play it; its
 * settings button changes how it sounds. While it plays on this device,
 * changes are heard at once and last for this playback. Nothing here is
 * saved unless you use Save as or carry it into the mixer.
 */
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ListPlus, Play, Save, Search, SlidersHorizontal, Undo2, X } from "lucide-react";
import {
  Button,
  Dialog,
  IconButton,
  Segmented,
  SelectField,
  TextField,
  AlbumGridSkeleton,
} from "@tonearm/design";
import {
  ambient,
  errorText,
  type AmbientCatalogue,
  type AmbientPreset,
  type AmbientQuality,
  type AmbientSettings,
  type Track,
} from "./bridge";
import {
  CATEGORIES,
  DEFAULT_MINUTES,
  canonical,
  chosenSeed,
  complete,
  findSounds,
  levelsOf,
  minutesOf,
  mixOf,
  qualityLabel,
  settingsProblem,
  soloSound,
  type SoundEntry,
  soundsOf,
  withScene,
} from "./ambientMix";
import { ambientCover } from "./ambientArt";
import { setApplied, useAmbientCatalogue, usePreview } from "./ambientHooks";
import { SoundEditor, soundSettings, withSoundSettings } from "./AmbientControls";
import { soundCover, type CategoryFilter } from "./AmbientPicker";
import { SaveAsDialog, playingRecipe } from "./AmbientNow";
import { LiveWeatherCard } from "./LiveWeather";

const FILTERS = [
  { value: "all" as const, label: "All" },
  ...CATEGORIES.map(([value, label]) => ({ value, label })),
];

function SoundsGrid({
  catalogue,
  defaults,
  current,
  local,
  castingTo = null,
  narrow = false,
  sleepTimer,
  onPlay,
  onOpenMixer,
  reload,
}: {
  catalogue: AmbientCatalogue;
  defaults: AmbientSettings;
  current: Track | null;
  local: boolean;
  castingTo?: string | null | undefined;
  narrow?: boolean | undefined;
  sleepTimer?: ReactNode;
  onPlay: (tracks: Track[], start: number) => void;
  onOpenMixer: (preset: AmbientPreset) => void;
  reload: () => void;
}) {
  const defs = catalogue.sounds;
  const sounds = soundsOf(catalogue);
  const [settings, setSettings] = useState<AmbientSettings>(() => complete(defaults, {}, defs));
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<CategoryFilter | "soundscapes">("all");
  const filters = catalogue.soundscapes?.length
    ? [...FILTERS, { value: "soundscapes" as const, label: "Soundscapes" }]
    : FILTERS;
  // Phones: search hides behind an icon, as in the library.
  const [searchOpen, setSearchOpen] = useState(false);
  const searchField = useRef<HTMLDivElement>(null);
  // Phones scroll the categories sideways: keep the chosen one in view.
  const toolbar = useRef<HTMLDivElement>(null);
  useEffect(() => {
    toolbar.current
      ?.querySelector<HTMLElement>(".ta-segmented__item[data-on]")
      ?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  }, [category]);
  useLayoutEffect(() => {
    if (searchOpen) searchField.current?.querySelector("input")?.focus({ preventScroll: true });
  }, [searchOpen]);
  const [minutesText, setMinutesText] = useState(String(DEFAULT_MINUTES));
  const [editing, setEditing] = useState<SoundEntry | null>(null);
  const [saving, setSaving] = useState(false);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const recipe = current ? playingRecipe(current) : undefined;
  const playingId = recipe ? soloSound(recipe, defaults, defs) : null;
  const liveId = local && current && current.id < 0 && current.ambient ? playingId : null;
  const preview = usePreview(
    liveId && current ? { id: current.id, title: current.title } : null,
    true,
  );
  const minutes = minutesOf(minutesText);

  /** One sound on its own, with this tab's length, quality and settings. */
  const soloMix = (entry: SoundEntry) => {
    // Live edits keep the original positioning. Binaural tones need separate ears.
    const scene =
      entry.id === playingId && recipe
        ? recipe.settings?.scene
        : catalogue.soundscapes && !entry.headphones
          ? { layout: "auto" as const }
          : undefined;
    return mixOf(
      { [entry.id]: entry.level },
      minutes ?? DEFAULT_MINUTES,
      scene ? withScene(settings, scene) : settings,
      defaults,
      defs,
    );
  };
  const problem = settingsProblem(settings);

  // Editing the sound playing here: every valid change is heard and kept.
  const live = editing && editing.id === liveId && !problem ? soloMix(editing) : null;
  const key = live ? canonical(live) : "";
  const latest = useRef({ live, send: preview.send, id: current?.id });
  useEffect(() => {
    latest.current = { live, send: preview.send, id: current?.id };
  });
  const opened = useRef(true);
  useEffect(() => {
    if (opened.current) {
      opened.current = false;
      return;
    }
    const { live: mix, send, id } = latest.current;
    if (!key || !mix || id === undefined) return;
    send(mix);
    setApplied(id, mix);
  }, [key]);

  const touch = () => {
    setStatus(null);
    setError(null);
  };
  const playPreset = (preset: AmbientPreset) => {
    if (!minutes || problem) return;
    setBusy(true);
    touch();
    ambient
      .track(preset)
      .then((t) => onPlay([t], 0))
      .catch((e: unknown) => setError(errorText(e)))
      .finally(() => setBusy(false));
  };
  const play = (entry: SoundEntry) => playPreset({ name: entry.name, mix: soloMix(entry) });
  const edit = (entry: SoundEntry) => {
    // The sound playing now opens with the settings it plays with.
    if (entry.id === playingId && recipe) {
      const playingSettings = complete(defaults, recipe.settings, defs);
      setSettings((s) =>
        withSoundSettings(
          { ...s, seed: chosenSeed(playingSettings.seed) },
          entry.id,
          soundSettings(playingSettings, entry.id),
        ),
      );
    }
    opened.current = true;
    setEditing(entry);
    touch();
  };
  const revert = () => {
    if (!current || !editing) return;
    preview.send(null);
    setApplied(current.id, null);
    const queued = current.ambient ?? recipe;
    const base = complete(defaults, queued?.settings, defs);
    opened.current = true;
    setSettings((s) => withSoundSettings(s, editing.id, soundSettings(base, editing.id)));
    setStatus("Back to the sound as it was queued.");
  };

  const singles = category === "soundscapes" ? [] : findSounds(sounds, query, category);
  const matching = new Set(findSounds(sounds, query, "all").map((s) => s.id));
  const term = query.trim().toLowerCase();
  const scenes =
    category === "all" || category === "soundscapes"
      ? [...(catalogue.soundscapes ?? []), ...(catalogue.timelines ?? [])].filter(
          ({ name, mix }) =>
            name.toLowerCase().includes(term) ||
            Object.keys(levelsOf(mix, defaults, defs)).some((id) => matching.has(id)),
        )
      : [];
  const shown = [
    ...singles.map((s) => ({
      id: s.id,
      name: s.name,
      cover: soundCover(s.id),
      on: s.id === playingId,
      label: CATEGORIES.find(([c]) => c === s.category)?.[1],
      play: () => play(s),
      edit: () => edit(s),
      action: s.name + " settings",
    })),
    ...scenes.map((preset) => ({
      id: "scene-" + preset.name,
      name: preset.name,
      cover: ambientCover(preset.mix),
      on: !!recipe && current?.title === preset.name && !playingId,
      label: preset.mix.timeline
        ? `Timeline · ${preset.mix.minutes ?? DEFAULT_MINUTES} min`
        : "Soundscape",
      edit: () => onOpenMixer(preset),
      action: "Edit " + preset.name + " in mixer",
      play: () =>
        playPreset({
          ...preset,
          mix: {
            ...preset.mix,
            // A timeline's changes are set to its own length.
            minutes: (preset.mix.timeline ? preset.mix.minutes : minutes) ?? DEFAULT_MINUTES,
            settings: { ...preset.mix.settings, quality: settings.quality },
          },
        }),
    })),
  ];
  const search = (
    <TextField
      label="Search sounds"
      hideLabel
      type="search"
      className="app-ambient-sounds__search"
      value={query}
      placeholder="Fireplace, rain, train…"
      onChange={(e) => setQuery(e.target.value)}
    />
  );
  const editingLive = !!editing && editing.id === liveId;
  return (
    <div className="app-ambient-sounds">
      <LiveWeatherCard current={current} castingTo={castingTo} onPlay={onPlay} />
      <div ref={toolbar} className="app-ambient-sounds__toolbar">
        <Segmented label="Category" options={filters} value={category} onChange={setCategory} />
        {narrow ? (
          <IconButton
            label={searchOpen ? "Close search" : "Search sounds"}
            icon={searchOpen ? <X size={20} /> : <Search size={20} />}
            aria-expanded={searchOpen}
            onClick={() => {
              // Nothing stays filtered out of sight once the field is gone.
              if (searchOpen) setQuery("");
              setSearchOpen(!searchOpen);
            }}
          />
        ) : (
          search
        )}
        {narrow && (
          <div
            className="app-tool-reveal"
            data-open={searchOpen}
            inert={!searchOpen}
            aria-hidden={!searchOpen}
            ref={searchField}
          >
            <div>{search}</div>
          </div>
        )}
      </div>
      <div className="app-ambient-sounds__options">
        <TextField
          label="Length in minutes"
          inputMode="numeric"
          value={minutesText}
          error={minutes ? undefined : "Enter whole minutes from 1 to 360."}
          onChange={(e) => setMinutesText(e.target.value)}
        />
        <SelectField
          label="Quality"
          value={settings.quality}
          // Custom rates and depths live in the mixer.
          options={catalogue.qualities
            .filter((q) => q !== "custom")
            .map((q) => ({ value: q, label: qualityLabel(q) }))}
          onChange={(e) =>
            setSettings((s) => ({ ...s, quality: e.target.value as AmbientQuality }))
          }
        />
        {sleepTimer && <div className="app-ambient__sleep">{sleepTimer}</div>}
      </div>
      {shown.length === 0 ? (
        <p className="ta-secondary" role="status">
          No sounds match “{query.trim()}”.
        </p>
      ) : (
        <ul className="app-ambient-sounds__grid" aria-label="Sounds">
          {shown.map((s) => {
            const on = s.on;
            return (
              <li key={s.id} className="app-ambient-sounds__sound" data-playing={on || undefined}>
                <button
                  type="button"
                  className="app-ambient-sounds__play"
                  aria-label={`Play ${s.name}`}
                  aria-pressed={on}
                  disabled={busy}
                  onClick={s.play}
                >
                  <img src={s.cover} alt="" loading="lazy" decoding="async" />
                  <span className="app-ambient-sounds__name">{s.name}</span>
                  <span className="ta-tertiary app-ambient-sounds__state">
                    {on ? "Playing" : s.label}
                  </span>
                </button>
                <IconButton
                  className="app-ambient-sounds__settings"
                  variant="glass"
                  size="sm"
                  label={s.action}
                  icon={<SlidersHorizontal size={16} />}
                  onClick={s.edit}
                />
              </li>
            );
          })}
        </ul>
      )}
      <p className="ta-tertiary app-ambient__note" role="status">
        {status ?? "Tap to play. Open a soundscape in the mixer to adjust its layers."}
      </p>
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
      <Dialog
        open={!!editing}
        onClose={() => setEditing(null)}
        title={editing ? `${editing.name} settings` : ""}
        variant="sheet"
        swipeToClose
        actions={
          <>
            {editingLive ? (
              <Button icon={<Undo2 size={16} />} onClick={revert}>
                Revert
              </Button>
            ) : (
              <Button
                icon={<Play size={16} />}
                disabled={busy || !minutes || !!problem}
                onClick={() => {
                  if (editing) play(editing);
                  setEditing(null);
                }}
              >
                Play
              </Button>
            )}
            <Button variant="primary" onClick={() => setEditing(null)}>
              Done
            </Button>
          </>
        }
      >
        {editing && (
          <div className="app-ambient-sounds__editor">
            <SoundEditor
              entry={editing}
              settings={settings}
              defaults={defaults}
              catalogue={catalogue}
              onChange={(next) => {
                setSettings(next);
                touch();
              }}
            />
            <p className="ta-tertiary">
              {editingLive
                ? "Changes play now and last until this sound ends."
                : "Changes play the next time you play this sound."}
            </p>
            <div className="app-ambient__actions">
              <Button
                variant="ghost"
                size="sm"
                icon={<Save size={16} />}
                disabled={!!problem || !minutes}
                onClick={() => setSaving(true)}
              >
                Save as
              </Button>
              <Button
                variant="ghost"
                size="sm"
                icon={<ListPlus size={16} />}
                onClick={() => {
                  onOpenMixer({ name: editing.name, mix: soloMix(editing) });
                  setEditing(null);
                }}
              >
                Open in mixer
              </Button>
            </div>
          </div>
        )}
      </Dialog>
      {saving && editing && (
        <SaveAsDialog
          open
          catalogue={catalogue}
          mix={problem || !minutes ? null : soloMix(editing)}
          initial={`${editing.name} (my version)`}
          onClose={() => setSaving(false)}
          onSaved={(name) => {
            setSaving(false);
            reload();
            setStatus(`Saved ${name}. Find it under Saved in the mixer.`);
          }}
        />
      )}
    </div>
  );
}

export function AmbientSounds(props: {
  current: Track | null;
  /** The current track plays on this device, so changes can be heard live. */
  local: boolean;
  /** Where playback goes, when it isn't this device. */
  castingTo?: string | null | undefined;
  /** Phones: search opens from an icon. */
  narrow?: boolean | undefined;
  sleepTimer?: ReactNode;
  onPlay: (tracks: Track[], start: number) => void;
  onOpenMixer: (preset: AmbientPreset) => void;
}) {
  const { catalogue, error, reload } = useAmbientCatalogue();
  if (error)
    return (
      <p className="app-error" role="alert">
        {error}
      </p>
    );
  if (!catalogue) return <AlbumGridSkeleton label="Loading sounds…" />;
  if (!catalogue.defaults)
    return (
      <p className="ta-secondary">Update the app to play single sounds. The mixer still works.</p>
    );
  return (
    <SoundsGrid {...props} catalogue={catalogue} defaults={catalogue.defaults} reload={reload} />
  );
}
