/**
 * Sound settings for the ambient sound playing now, in place of lyrics in the
 * now playing view. Changes are for this playback only: on this device they
 * apply as you make them and stay until Revert or the next track; on a
 * receiver or another player, Play changes starts the sound again with them.
 * Nothing is saved unless you use Save as, and starter mixes never change.
 */
import { useLayoutEffect, useRef, useState } from "react";
import { ArrowLeft, ListPlus, Play, Save, Undo2 } from "lucide-react";
import { Button, Dialog, TextField } from "@tonearm/design";
import {
  ambient,
  errorText,
  type AmbientCatalogue,
  type AmbientMix,
  type AmbientPreset,
  type AmbientSettings,
  type Track,
} from "./bridge";
import {
  DEFAULT_MINUTES,
  canonical,
  complete,
  levelsOf,
  mixOf,
  nameProblem,
  sameMix,
  settingsProblem,
  soloSound,
  soundsOf,
  startLevel,
  starterNamed,
  totalLevel,
  unknownLayers,
} from "./ambientMix";
import { appliedMix, setApplied, useAmbientCatalogue, usePreview } from "./ambientHooks";
import { HEADPHONES_NOTE, MixRow, SoundEditor } from "./AmbientControls";
import { PositionEditor } from "./AmbientScene";
import { TimelineList, TimelineStrip, progressText } from "./TimelineEditor";
import { editableOf, plainOf } from "./ambientPlain";
import { LiveWeatherNow, useLiveWeather } from "./LiveWeather";

/** The recipe a track plays: kept changes first, then its own, without the weather. */
export function playingRecipe(track: Track): AmbientMix | undefined {
  return appliedMix(track.id) ?? editableOf(track)?.mix;
}

/** Save as: a new name for the user's own mixes. Starter mixes keep theirs. */
export function SaveAsDialog({
  open,
  catalogue,
  mix,
  initial,
  onClose,
  onSaved,
}: {
  open: boolean;
  catalogue: AmbientCatalogue | null;
  mix: AmbientMix | null;
  initial: string;
  onClose: () => void;
  onSaved: (name: string, list: AmbientPreset[]) => void;
}) {
  const [name, setName] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const trimmed = name.trim();
  const problem =
    nameProblem(name) ??
    (starterNamed(catalogue, trimmed) ? "Starter mixes keep their names. Choose another." : null);
  const save = () => {
    if (!mix || problem) return;
    setBusy(true);
    setError(null);
    ambient
      .save({ name: trimmed, mix })
      .then((list) => onSaved(trimmed, list))
      .catch((e: unknown) => setError(errorText(e)))
      .finally(() => setBusy(false));
  };
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Save as"
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={busy || !!problem || !mix} onClick={save}>
            Save
          </Button>
        </>
      }
    >
      <TextField
        label="New name"
        value={name}
        maxLength={128}
        error={trimmed ? (problem ?? undefined) : undefined}
        hint={
          catalogue?.saved.some((p) => p.name === trimmed)
            ? "Replaces your saved mix with this name."
            : "Saved on this device as your own mix."
        }
        onChange={(e) => setName(e.target.value)}
      />
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
    </Dialog>
  );
}

function NowEditor({
  track,
  recipe,
  catalogue,
  defaults,
  local,
  positionSec,
  onPlay,
  onOpenMixer,
  reload,
}: {
  track: Track;
  recipe: AmbientMix;
  catalogue: AmbientCatalogue;
  defaults: AmbientSettings;
  local: boolean;
  positionSec: number;
  onPlay: (tracks: Track[], start: number) => void;
  onOpenMixer?: ((preset: AmbientPreset) => void) | undefined;
  reload: () => void;
}) {
  const defs = catalogue.sounds;
  const queued = editableOf(track)?.mix ?? recipe;
  const [levels, setLevels] = useState(() => levelsOf(recipe, defaults, defs));
  const [remembered, setRemembered] = useState<Record<string, number>>({});
  const [settings, setSettings] = useState<AmbientSettings>(() =>
    complete(defaults, recipe.settings, defs),
  );
  const [editing, setEditing] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const preview = usePreview(local ? { id: track.id, title: track.title } : null, true);

  const sounds = soundsOf(catalogue);
  const entries = new Map(sounds.map((s) => [s.id, s]));
  const withTimeline = (mix: AmbientMix): AmbientMix =>
    recipe.timeline ? { ...mix, timeline: recipe.timeline } : mix;
  const draft = withTimeline(
    mixOf(levels, recipe.minutes ?? DEFAULT_MINUTES, settings, defaults, defs),
  );
  const silent = totalLevel(draft) === 0;
  const problem = settingsProblem(settings);
  const solo = soloSound(recipe, defaults, defs);
  const shown = editing ?? (Object.keys(levels).length === 1 ? solo : null);
  const changedFromQueue = !sameMix(draft, queued, defaults, defs);
  const changedFromPlaying = !sameMix(draft, recipe, defaults, defs);

  // On this device every valid change is heard and kept for this playback.
  const key = local && !silent && !problem ? canonical(draft) : "";
  // Commit before the first click. A late mount effect must never replay
  // an old edit over an immediate Revert when reopening the editor.
  const heard = useRef(key);
  useLayoutEffect(() => {
    if (key === heard.current) return;
    heard.current = key;
    if (!key) return;
    preview.send(draft);
    setApplied(track.id, draft);
  }, [draft, key, preview, track.id]);

  const touch = () => {
    setStatus(null);
    setError(null);
  };
  const revert = () => {
    preview.revert();
    setApplied(track.id, null);
    const queuedLevels = levelsOf(queued, defaults, defs);
    const queuedSettings = complete(defaults, queued.settings, defs);
    setLevels(queuedLevels);
    setSettings(queuedSettings);
    setRemembered({});
    heard.current = canonical(
      withTimeline(
        mixOf(queuedLevels, queued.minutes ?? DEFAULT_MINUTES, queuedSettings, defaults, defs),
      ),
    );
    setStatus("Back to the sound as it was queued.");
  };
  const playChanges = () => {
    setBusy(true);
    touch();
    ambient
      .track({ name: track.title, mix: draft })
      .then((t) => onPlay([t], 0))
      .catch((e: unknown) => setError(errorText(e)))
      .finally(() => setBusy(false));
  };
  const entry = shown ? entries.get(shown) : undefined;
  const headphones = Object.entries(levels).some(([id, l]) => l > 0 && entries.get(id)?.headphones);
  const unknown = unknownLayers(draft, defs);
  const updateSettings = (next: AmbientSettings) => {
    setSettings(next);
    touch();
  };

  return (
    <div className="app-ambient-now">
      {draft.timeline && !editing && (
        <div className="app-timeline-now">
          <TimelineStrip mix={draft} positionSec={positionSec} />
          <p className="ta-secondary">{progressText(draft, positionSec, catalogue)}</p>
          <TimelineList mix={draft} catalogue={catalogue} positionSec={positionSec} />
          <p className="ta-tertiary app-ambient__note">
            The sounds below are how it starts. Open it in the mixer to edit the changes.
          </p>
        </div>
      )}
      {plainOf(track.id) && !changedFromQueue && (
        <p className="ta-tertiary app-ambient__note">
          {appliedMix(track.id)
            ? "The weather was taken out of this sound."
            : "The weather is in this sound. Changing it here plays your own mix without it."}
        </p>
      )}
      {entry ? (
        <>
          {editing && Object.keys(levels).length > 1 && (
            <div>
              <Button
                variant="ghost"
                size="sm"
                icon={<ArrowLeft size={16} />}
                onClick={() => setEditing(null)}
              >
                Back to the mix
              </Button>
            </div>
          )}
          <h3 className="ta-title">{entry.name}</h3>
          <SoundEditor
            entry={entry}
            settings={settings}
            defaults={defaults}
            catalogue={catalogue}
            onChange={updateSettings}
          />
          {catalogue.soundscapes && !entry.headphones && (
            <PositionEditor id={entry.id} settings={settings} onChange={updateSettings} />
          )}
        </>
      ) : (
        <ul className="app-ambient__rows" aria-label="Sounds playing">
          {Object.entries(levels).map(([id, level]) => {
            const e = entries.get(id);
            return (
              <MixRow
                key={id}
                id={id}
                name={e?.name ?? id}
                level={level}
                editing={false}
                editable={!!e}
                onLevel={(v) => {
                  setLevels((l) => ({ ...l, [id]: v }));
                  if (v > 0) setRemembered((r) => ({ ...r, [id]: v }));
                  touch();
                }}
                onMute={() => {
                  if (level > 0) {
                    setRemembered((r) => ({ ...r, [id]: level }));
                    setLevels((l) => ({ ...l, [id]: 0 }));
                  } else setLevels((l) => ({ ...l, [id]: remembered[id] ?? startLevel(id, defs) }));
                  touch();
                }}
                onEdit={() => setEditing(id)}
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
              notice="This version of the app can’t change this sound."
              onLevel={() => undefined}
              onMute={() => undefined}
              onEdit={() => undefined}
            />
          ))}
        </ul>
      )}
      {headphones && <p className="app-ambient__warning">{HEADPHONES_NOTE}</p>}
      <div className="app-ambient__actions">
        {local ? (
          <Button icon={<Undo2 size={16} />} disabled={!changedFromQueue} onClick={revert}>
            Revert
          </Button>
        ) : (
          <Button
            variant="primary"
            icon={<Play size={16} />}
            disabled={busy || silent || !!problem || !changedFromPlaying}
            onClick={playChanges}
          >
            Play changes
          </Button>
        )}
        <Button
          variant="ghost"
          icon={<Save size={16} />}
          disabled={silent || !!problem}
          onClick={() => setSaving(true)}
        >
          Save as
        </Button>
        {onOpenMixer && (
          <Button
            variant="ghost"
            icon={<ListPlus size={16} />}
            onClick={() => onOpenMixer({ name: track.title, mix: draft })}
          >
            Open in mixer
          </Button>
        )}
      </div>
      <p className="ta-tertiary app-ambient__note" role="status">
        {silent
          ? "Unmute or turn up a sound to hear it."
          : (problem ??
            status ??
            (local
              ? "Changes play now and last until this sound ends. Save as keeps them."
              : "This plays on another output. Play changes starts it again with them."))}
      </p>
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
      {saving && (
        <SaveAsDialog
          open
          catalogue={catalogue}
          mix={silent || problem ? null : draft}
          initial={`${track.title} (my version)`}
          onClose={() => setSaving(false)}
          onSaved={(name) => {
            setSaving(false);
            reload();
            setStatus(`Saved ${name}.`);
          }}
        />
      )}
    </div>
  );
}

/** Sound settings for the ambient track playing now. */
export function AmbientNowSettings({
  track,
  local,
  positionSec = 0,
  onPlay,
  onOpenMixer,
}: {
  track: Track;
  /** Where it is, for a soundscape that changes as it plays. */
  positionSec?: number;
  /** It plays on this device, so changes can be heard live. */
  local: boolean;
  onPlay: (tracks: Track[], start: number) => void;
  onOpenMixer?: ((preset: AmbientPreset) => void) | undefined;
}) {
  const { catalogue, error, reload } = useAmbientCatalogue();
  const recipe = playingRecipe(track);
  const live = useLiveWeather();
  if (local && live?.id === track.id) return <LiveWeatherNow live={live} />;
  if (error)
    return (
      <p className="app-error" role="alert">
        {error}
      </p>
    );
  if (!catalogue || !recipe) return <p className="ta-secondary">Loading the sound’s settings…</p>;
  if (!catalogue.defaults)
    return <p className="ta-secondary">Update the app to change sounds while they play.</p>;
  return (
    <NowEditor
      key={`${track.id}:${local}`}
      track={track}
      recipe={recipe}
      catalogue={catalogue}
      defaults={catalogue.defaults}
      local={local && track.id < 0 && !!track.ambient}
      positionSec={positionSec}
      onPlay={onPlay}
      onOpenMixer={onOpenMixer}
      reload={reload}
    />
  );
}
