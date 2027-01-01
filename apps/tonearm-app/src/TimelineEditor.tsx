/** The timeline of a soundscape: what it changes to, when, and how slowly. */
import { useRef, useState } from "react";
import { ArrowLeft, Pencil, Plus, Trash2 } from "lucide-react";
import { Button, Dialog, IconButton, TextField } from "@tonearm/design";
import type { AmbientCatalogue, AmbientKeyframe, AmbientMix, AmbientSettings } from "./bridge";
import { ambientCover } from "./ambientArt";
import {
  changesText,
  clock,
  cueProblems,
  inOrder,
  nextCue,
  parseClock,
  parseFade,
  soundNames,
  stages,
} from "./ambientCues";
import {
  DEFAULT_MINUTES,
  complete,
  layerName,
  levelsOf,
  mixOf,
  omit,
  settingsProblem,
  soundsOf,
  startLevel,
  totalLevel,
  unknownLayers,
  withPosition,
  type Layer,
} from "./ambientMix";
import { destination, MAX_CHANGES, timelineAt } from "./ambientTimeline";
import { MixRow, SoundEditor, withSoundSettings } from "./AmbientControls";
import { AmbientPicker, type CategoryFilter } from "./AmbientPicker";
import { PositionEditor, SceneEditor, SceneGroup } from "./AmbientScene";

/** The covers one after another, fading as the sound does. */
export function TimelineStrip({
  mix,
  positionSec,
}: {
  mix: AmbientMix;
  positionSec?: number | undefined;
}) {
  const length = (mix.minutes ?? DEFAULT_MINUTES) * 60;
  return (
    <div className="app-timeline-strip" aria-hidden="true">
      {stages(mix).map(({ mix: part, start, fade }, i) => (
        <span
          key={i}
          style={{
            insetInlineStart: `${start * 100}%`,
            backgroundImage: `url("${ambientCover(part)}")`,
            // The fade's share of what's left of the strip.
            ...(fade > 0 && {
              maskImage: `linear-gradient(to right, transparent, black ${Math.min(100, (fade / Math.max(0.001, 1 - start)) * 100)}%)`,
            }),
          }}
        />
      ))}
      {positionSec !== undefined && (
        <i style={{ insetInlineStart: `${Math.min(100, (positionSec / length) * 100)}%` }} />
      )}
    </div>
  );
}

/** Where a playing timeline is, in words. */
export function progressText(mix: AmbientMix, positionSec: number, catalogue: AmbientCatalogue) {
  const { from, next, progress } = timelineAt(mix, positionSec);
  const now = soundNames(from, catalogue);
  if (!next) return `${now}, until the end.`;
  const then = soundNames(next.mix, catalogue);
  return progress > 0
    ? `Changing from ${now} to ${then}, ${Math.round(progress * 100)}%.`
    : `${now}. Changes to ${then} by ${clock(next.atSec)}.`;
}

/** The changes to read, e.g. while it plays. */
export function TimelineList({
  mix,
  catalogue,
  positionSec,
}: {
  mix: AmbientMix;
  catalogue: AmbientCatalogue | null;
  positionSec?: number | undefined;
}) {
  const at = positionSec === undefined ? -1 : timelineAt(mix, positionSec).completed;
  const rows = [
    { atSec: 0, mix: mix as AmbientKeyframe["mix"], fadeSec: 0 as number | undefined },
    ...(mix.timeline ?? []),
  ];
  return (
    <ol className="app-timeline__read" aria-label="Changes">
      {rows.map((cue, i) => (
        <li key={i} aria-current={i === at ? "step" : undefined}>
          <span className="ta-data">{clock(cue.atSec)}</span>
          <img src={ambientCover(cue.mix)} alt="" />
          <span>{soundNames(cue.mix, catalogue)}</span>
        </li>
      ))}
    </ol>
  );
}

/** A complete mix the soundscape arrives at, edited like the start. */
function DestinationEditor({
  cue,
  catalogue,
  defaults,
  title,
  narrow,
  onClose,
  onDone,
}: {
  cue: AmbientKeyframe;
  catalogue: AmbientCatalogue;
  defaults: AmbientSettings;
  title: string;
  narrow: boolean;
  onClose: () => void;
  onDone: (mix: AmbientKeyframe["mix"]) => void;
}) {
  const defs = catalogue.sounds;
  const [levels, setLevels] = useState(() => levelsOf(cue.mix, defaults, defs));
  const [remembered, setRemembered] = useState<Record<string, number>>({});
  const [settings, setSettings] = useState<AmbientSettings>(() =>
    complete(defaults, cue.mix.settings, defs),
  );
  const [step, setStep] = useState<"mix" | "add" | { id: string }>("mix");
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<CategoryFilter>("all");
  const scroll = useRef(0);
  const sounds = soundsOf(catalogue);
  const entries = new Map(sounds.map((s) => [s.id, s]));
  const mix = mixOf(levels, cue.mix.minutes ?? DEFAULT_MINUTES, settings, defaults, defs);
  if (cue.mix.minutes === undefined) delete mix.minutes;
  const unknown = unknownLayers(mix, defs);
  const silent = totalLevel(mix) === 0;
  const problem = settingsProblem(settings);
  const entry = typeof step === "object" ? entries.get(step.id) : undefined;
  const level = (id: string, value: number) => {
    setLevels((l) => ({ ...l, [id]: value }));
    if (value > 0) setRemembered((r) => ({ ...r, [id]: value }));
  };
  const remove = (id: string) => {
    setLevels((l) => omit(l, id));
    setSettings((s) =>
      withSoundSettings(
        withPosition(s, id),
        id,
        id in layerName ? defaults[id as Layer] : undefined,
      ),
    );
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={step === "add" ? "Add sound" : entry ? `${entry.name} settings` : title}
      variant="sheet"
      swipeToClose={narrow}
      className="app-timeline-sheet"
      actions={
        step === "mix" ? (
          <>
            <Button onClick={onClose}>Cancel</Button>
            <Button
              variant="primary"
              disabled={silent || !!problem}
              onClick={() => onDone(destination(mix))}
            >
              Done
            </Button>
          </>
        ) : (
          <Button icon={<ArrowLeft size={16} />} onClick={() => setStep("mix")}>
            Back to the change
          </Button>
        )
      }
    >
      <div className="app-timeline__editor">
        {step === "add" ? (
          <AmbientPicker
            sounds={sounds}
            inMix={new Set([...Object.keys(levels), ...unknown])}
            query={query}
            category={category}
            onQuery={setQuery}
            onCategory={setCategory}
            onAdd={(id) => {
              const sound = entries.get(id);
              if (!sound || id in levels) return;
              level(id, sound.level);
              if (!sound.legacy)
                setSettings((s) => (s.layers?.[id] ? s : withSoundSettings(s, id, {})));
              setStep("mix");
            }}
            onEdit={(id) => setStep({ id })}
            scroll={scroll}
          />
        ) : entry ? (
          <>
            <SoundEditor
              entry={entry}
              settings={settings}
              defaults={defaults}
              catalogue={catalogue}
              onChange={setSettings}
            />
            {!entry.headphones && (
              <PositionEditor id={entry.id} settings={settings} onChange={setSettings} />
            )}
          </>
        ) : (
          <>
            <ul className="app-ambient__rows" aria-label="Sounds in this change">
              {Object.entries(levels).map(([id, value]) => (
                <MixRow
                  key={id}
                  id={id}
                  name={entries.get(id)?.name ?? id}
                  level={value}
                  editing={false}
                  editable
                  onLevel={(v) => level(id, v)}
                  onMute={() =>
                    value > 0
                      ? (setRemembered((r) => ({ ...r, [id]: value })),
                        setLevels((l) => ({ ...l, [id]: 0 })))
                      : level(id, remembered[id] ?? startLevel(id, defs))
                  }
                  onEdit={() => setStep({ id })}
                  onRemove={() => remove(id)}
                />
              ))}
              {unknown.map((id) => (
                <MixRow
                  key={id}
                  id={id}
                  name={id}
                  level={0}
                  editing={false}
                  editable={false}
                  notice="This version of the app can’t edit this sound. It stays as it is."
                  onLevel={() => undefined}
                  onMute={() => undefined}
                  onEdit={() => undefined}
                  onRemove={() => remove(id)}
                />
              ))}
            </ul>
            <div className="app-ambient__actions">
              <Button icon={<Plus size={16} />} onClick={() => setStep("add")}>
                Add sound
              </Button>
            </div>
            <SceneEditor settings={settings} onChange={setSettings} cue />
            <p className="ta-tertiary app-ambient__note" role="status">
              {silent
                ? "Add or turn up a sound. A change can’t be silent."
                : (problem ??
                  "This is everything heard once the change is done. Sounds left out fade away. Length, quality and speakers follow the start.")}
            </p>
          </>
        )}
      </div>
    </Dialog>
  );
}

/** Text that follows its value unless what's typed already means it. */
function useTyped<T>(value: T, format: (v: T) => string, parse: (text: string) => T) {
  const [text, setText] = useState(() => format(value));
  const shown = Object.is(parse(text), value) ? text : format(value);
  return [shown, setText] as const;
}

function CueRow({
  cue,
  index,
  problem,
  catalogue,
  onChange,
  onSettle,
  onEdit,
  onRemove,
}: {
  cue: AmbientKeyframe;
  index: number;
  problem: string | null;
  catalogue: AmbientCatalogue;
  onChange: (next: AmbientKeyframe) => void;
  onSettle: () => void;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const [at, setAt] = useTyped(cue.atSec, (v) => (Number.isFinite(v) ? clock(v) : ""), parseClock);
  const [fade, setFade] = useTyped(
    cue.fadeSec,
    (v) => (v === undefined || Number.isNaN(v) ? "" : String(v)),
    parseFade,
  );
  const name = `change ${index + 1}`;
  return (
    <li className="app-timeline__row">
      <img src={ambientCover(cue.mix)} alt="" />
      <span className="app-timeline__sounds">{soundNames(cue.mix, catalogue)}</span>
      <span className="app-timeline__times">
        <TextField
          label="Reached at"
          aria-label={`Change ${index + 1} is reached at`}
          value={at}
          placeholder="1:30"
          aria-invalid={problem ? true : undefined}
          onChange={(e) => {
            setAt(e.target.value);
            onChange({ ...cue, atSec: parseClock(e.target.value) });
          }}
          onBlur={onSettle}
        />
        <TextField
          label="Fade, seconds"
          aria-label={`Change ${index + 1} fade in seconds`}
          value={fade}
          inputMode="numeric"
          placeholder="Whole gap"
          onChange={(e) => {
            setFade(e.target.value);
            const fadeSec = parseFade(e.target.value);
            onChange(fadeSec === undefined ? omit(cue, "fadeSec") : { ...cue, fadeSec });
          }}
        />
      </span>
      <span className="app-timeline__buttons">
        <IconButton label={`Edit ${name}`} icon={<Pencil size={18} />} onClick={onEdit} />
        <IconButton label={`Remove ${name}`} icon={<Trash2 size={18} />} onClick={onRemove} />
      </span>
      {problem && (
        <p className="app-error" role="alert">
          {problem}
        </p>
      )}
    </li>
  );
}

export function TimelineEditor({
  start,
  cues,
  minutes,
  catalogue,
  narrow,
  onChange,
}: {
  /** The mix it starts with, without its changes. */
  start: AmbientMix;
  cues: AmbientKeyframe[];
  minutes: number;
  catalogue: AmbientCatalogue;
  narrow: boolean;
  onChange: (cues: AmbientKeyframe[]) => void;
}) {
  // A new change is only added once its editor says Done.
  const [editing, setEditing] = useState<{ index: number; cue: AmbientKeyframe } | null>(null);
  const problems = cueProblems(cues, minutes, catalogue);
  const next = problems.some(Boolean) ? null : nextCue(start, cues, minutes);
  const drawn = problems.some(Boolean) ? null : { ...start, minutes, timeline: cues };
  return (
    <SceneGroup label="Timeline" detail={cues.length ? changesText(cues.length) : "Off"}>
      <p className="ta-tertiary app-ambient__note">
        Let the soundscape turn into others as it plays. Your mix above is the start.
      </p>
      {cues.length > 0 && drawn && <TimelineStrip mix={drawn} />}
      {cues.length > 0 && (
        <ol className="app-timeline" aria-label="Changes">
          {cues.map((cue, i) => (
            <CueRow
              key={i}
              cue={cue}
              index={i}
              problem={problems[i] ?? null}
              catalogue={catalogue}
              onChange={(changed) => onChange(cues.map((c, k) => (k === i ? changed : c)))}
              onSettle={() => {
                const sorted = inOrder(cues);
                if (sorted.some((c, k) => c !== cues[k])) onChange(sorted);
              }}
              onEdit={() => setEditing({ index: i, cue })}
              onRemove={() => onChange(cues.filter((_, k) => k !== i))}
            />
          ))}
        </ol>
      )}
      <div className="app-ambient__actions">
        <Button
          size="sm"
          icon={<Plus size={16} />}
          disabled={!next}
          onClick={() => next && setEditing({ index: cues.length, cue: next })}
        >
          Add change
        </Button>
        {!next && !problems.some(Boolean) && (
          <span className="ta-tertiary">
            {cues.length >= MAX_CHANGES
              ? `That’s the most a soundscape can have, ${MAX_CHANGES}.`
              : "No room after the last change. Make the soundscape longer or move a change earlier."}
          </span>
        )}
      </div>
      {editing && (
        <DestinationEditor
          cue={editing.cue}
          catalogue={catalogue}
          defaults={catalogue.defaults}
          narrow={narrow}
          title={
            editing.index < cues.length
              ? `Change ${editing.index + 1}, by ${Number.isFinite(editing.cue.atSec) ? clock(editing.cue.atSec) : "…"}`
              : "New change"
          }
          onClose={() => setEditing(null)}
          onDone={(mix) => {
            const cue = { ...editing.cue, mix };
            onChange(
              editing.index < cues.length
                ? cues.map((c, k) => (k === editing.index ? cue : c))
                : [...cues, cue],
            );
            setEditing(null);
          }}
        />
      )}
    </SceneGroup>
  );
}
