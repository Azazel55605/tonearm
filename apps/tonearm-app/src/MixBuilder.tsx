/** You → Discover → Build a mix: what to pick, and the mix it makes. */
import { useEffect, useId, useMemo, useState } from "react";
import {
  ListMusic,
  Play,
  Plus,
  RefreshCw,
  Save,
  Shuffle,
  SlidersHorizontal,
  X,
  ChevronRight,
  Blend,
} from "lucide-react";
import {
  Button,
  Checkbox,
  Dialog,
  DiscoverySlider,
  EmptyState,
  IconButton,
  ReorderableList,
  Segmented,
  SelectField,
  Slider,
  TextField,
  discoveryText,
  listeningLength,
  trackCount,
  type ReorderableItem,
} from "@tonearm/design";
import { errorText, trackArt, type LibraryApi, type Track } from "./bridge";
import type { MixPreview, SavedRecipe } from "./discovery";
import {
  CURVES,
  MAX_SOURCES,
  MODE_HINT,
  MODES,
  defaultRecipe,
  emptyText,
  lengthOptions,
  outputFade,
  profileText,
  seedKey,
  tempoError,
  tracksOfMix,
  transitionText,
  useMix,
  useSeedNames,
  type DiscoveryApi,
  type FullRecipe,
} from "./mix";
import { SourceDialog } from "./MusicPicker";
import { usePlaylists, type PlaylistScope } from "./playlists";
import type { RadioSeed } from "./radio";
import { Head } from "./screens";

/** What the builder opens with. */
export interface MixStart {
  /** A new mix from this music, or with this choice of tracks. */
  recipe?: Partial<FullRecipe>;
  /** Names of `recipe.sources`, where the opener knows them. */
  names?: Record<string, string>;
  saved?: SavedRecipe;
}

const NAME_LIMIT = 200;

/** Asks for a name, then saves; stays open with the reason when that fails. */
export function NameDialog({
  title,
  label = "Name",
  initial,
  action,
  note,
  limit = NAME_LIMIT,
  onSave,
  onClose,
}: {
  title: string;
  label?: string;
  initial: string;
  action: string;
  note?: string;
  limit?: number;
  onSave: (name: string) => Promise<unknown>;
  onClose: () => void;
}) {
  const [name, setName] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const trimmed = name.trim();
  const invalid = !trimmed
    ? "Enter a name."
    : trimmed.length > limit
      ? `Use at most ${limit} characters.`
      : null;
  const save = () => {
    if (invalid || busy) return;
    setBusy(true);
    setError(null);
    onSave(trimmed).then(onClose, (e: unknown) => {
      setError(errorText(e));
      setBusy(false);
    });
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={title}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={busy || invalid !== null} onClick={save}>
            {action}
          </Button>
        </>
      }
    >
      <form
        className="app-station-form"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <TextField
          label={label}
          value={name}
          error={name && invalid}
          onChange={(e) => setName(e.target.value)}
        />
        {note && <p className="ta-secondary">{note}</p>}
        {error && (
          <p className="app-error" role="alert">
            {error}
          </p>
        )}
      </form>
    </Dialog>
  );
}

/** Digits only, or null for any tempo. */
const bpmOf = (text: string) =>
  /^\d+$/.test(text.trim()) ? Number(text) : text.trim() ? NaN : null;

function Tempo({
  recipe,
  onChange,
  disabled,
}: {
  recipe: FullRecipe;
  onChange: (patch: Partial<FullRecipe>) => void;
  disabled: boolean;
}) {
  // Kept as typed, so a half-typed number isn't rewritten.
  const [text, setText] = useState({
    min: recipe.minBpm?.toString() ?? "",
    max: recipe.maxBpm?.toString() ?? "",
  });
  const error = tempoError(recipe.minBpm, recipe.maxBpm);
  const type = (next: typeof text) => {
    setText(next);
    onChange({ minBpm: bpmOf(next.min), maxBpm: bpmOf(next.max) });
  };
  return (
    <div role="group" aria-label="Tempo" className="app-mix-field">
      <div className="app-mix-tempo">
        <TextField
          label="Slowest BPM"
          inputMode="numeric"
          placeholder="Any"
          value={text.min}
          disabled={disabled}
          onChange={(e) => type({ ...text, min: e.target.value })}
        />
        <TextField
          label="Fastest BPM"
          inputMode="numeric"
          placeholder="Any"
          value={text.max}
          disabled={disabled}
          onChange={(e) => type({ ...text, max: e.target.value })}
        />
      </div>
      {error ? (
        <p className="ta-field__error" role="alert">
          {error}
        </p>
      ) : (
        <p className="ta-field__hint">
          {recipe.minBpm !== null || recipe.maxBpm !== null
            ? "Leaves out tracks without a measured tempo. Some are measured at half or double speed."
            : "Leave empty for any tempo."}
        </p>
      )}
    </div>
  );
}

function Controls({
  recipe,
  onChange,
  nameOf,
  onAdd,
  disabled,
}: {
  recipe: FullRecipe;
  onChange: (patch: Partial<FullRecipe>, delay?: number) => void;
  nameOf: (seed: RadioSeed) => string;
  onAdd: () => void;
  disabled: boolean;
}) {
  const sources = useId();
  return (
    <div className="app-mix-controls">
      <section className="app-mix-field" aria-labelledby={sources}>
        <h2 id={sources} className="ta-field__label">
          Start from
        </h2>
        {recipe.sources.length ? (
          <ul className="app-mix-sources">
            {recipe.sources.map((seed) => {
              const name = nameOf(seed);
              return (
                <li key={seedKey(seed)}>
                  <span>{name}</span>
                  <IconButton
                    size="sm"
                    label={`Remove ${name}`}
                    icon={<X size={14} />}
                    disabled={disabled}
                    onClick={() =>
                      onChange({
                        sources: recipe.sources.filter((s) => seedKey(s) !== seedKey(seed)),
                      })
                    }
                  />
                </li>
              );
            })}
          </ul>
        ) : (
          <p className="ta-field__hint">
            Your listening. Add an artist, album, track, playlist or folder to steer the mix.
          </p>
        )}
        <Button
          size="sm"
          icon={<Plus size={16} />}
          disabled={disabled || recipe.sources.length >= MAX_SOURCES}
          onClick={onAdd}
        >
          Add music
        </Button>
        {recipe.sources.length > 0 && (
          <Checkbox
            label="Only use this music"
            hint="Otherwise it’s an example, and similar tracks join in."
            checked={recipe.onlySources}
            disabled={disabled}
            onChange={(e) => onChange({ onlySources: e.target.checked })}
          />
        )}
      </section>
      <div className="app-mix-field">
        <Segmented
          label="Tracks to pick"
          options={MODES}
          value={recipe.mode}
          disabled={disabled}
          onChange={(mode) => onChange({ mode })}
        />
        <p className="ta-field__hint">{MODE_HINT[recipe.mode]}</p>
      </div>
      <SelectField
        label="Length"
        value={String(recipe.minutes)}
        options={lengthOptions(recipe.minutes)}
        disabled={disabled}
        onChange={(e) => onChange({ minutes: Number(e.target.value) })}
      />
      <SelectField
        label="Energy"
        value={recipe.curve}
        options={CURVES}
        disabled={disabled}
        onChange={(e) => onChange({ curve: e.target.value as FullRecipe["curve"] })}
      />
      <div className="app-mix-field">
        <span className="ta-field__label" aria-hidden="true">
          Balance: {discoveryText(recipe.discovery).toLowerCase()}
        </span>
        <DiscoverySlider
          label="Balance"
          value={recipe.discovery}
          disabled={disabled}
          onCommit={(discovery) => onChange({ discovery })}
        />
      </div>
      <Tempo recipe={recipe} onChange={onChange} disabled={disabled} />
      <div className="app-mix-field">
        <span className="ta-field__label" aria-hidden="true">
          Fade in this preview: {recipe.fadeSeconds ? `up to ${recipe.fadeSeconds} s` : "off"}
        </span>
        <Slider
          label="Fade in this preview"
          min={0}
          max={15}
          value={recipe.fadeSeconds}
          valueText={recipe.fadeSeconds ? `${recipe.fadeSeconds} seconds` : "Off"}
          disabled={disabled}
          onChange={(fadeSeconds) => onChange({ fadeSeconds })}
        />
        <p className="ta-field__hint">
          An estimate. Playback uses the crossfade in Settings → Playback.
        </p>
      </div>
    </div>
  );
}

/** Why a track was picked: the first reason, with the rest behind a question. */
function Why({ entry }: { entry: MixPreview["entries"][number] }) {
  const [first, ...rest] = entry.reasons;
  const measured = profileText(entry.profile);
  return (
    <>
      {first && <span className="ta-secondary">{first}</span>}
      {(rest.length > 0 || measured) && (
        <details className="app-mix-why">
          <summary>
            <ChevronRight size={14} aria-hidden="true" />
            Why this track?
          </summary>
          <ul>
            {entry.reasons.map((r) => (
              <li key={r}>{r}</li>
            ))}
            {measured && <li>Measured: {measured}</li>}
          </ul>
        </details>
      )}
    </>
  );
}

/** The tracks in order, with why each is there and how it leads into the next. */
export function MixTracks({
  preview,
  busy,
  disabled,
  onPlay,
  onReplace,
  onMove,
}: {
  preview: MixPreview;
  busy: boolean;
  disabled: boolean;
  onPlay: (index: number) => void;
  onReplace: (id: number) => void;
  onMove: (from: number, to: number) => void;
}) {
  const items: ReorderableItem[] = preview.entries.map((entry, i) => {
    const t = entry.track;
    const following = preview.entries[i + 1]?.track.id;
    const transition = preview.transitions.find((x) => x.from === t.id && x.to === following);
    return {
      id: String(t.id),
      title: t.title,
      artist: t.artist.name,
      album: t.album.name,
      artUrl: trackArt(t, 96),
      durationSec: t.durationMs / 1000,
      trailing: (
        <IconButton
          size="sm"
          label={`Replace ${t.title}`}
          icon={<RefreshCw size={16} />}
          disabled={busy || disabled}
          onClick={() => onReplace(t.id)}
        />
      ),
      below: (
        <div className="app-mix-below">
          <Why entry={entry} />
          {/* With fades off it would say so on every row; the slider above says it once. */}
          {transition && transition.reason !== "off" && (
            <span className="app-mix-transition ta-tertiary">
              <span className="ta-visually-hidden">Into the next track: </span>
              {transitionText(transition)}
            </span>
          )}
        </div>
      ),
    };
  });
  return (
    <ReorderableList
      items={items}
      label="Tracks in this mix"
      reorderable={!disabled}
      onMove={onMove}
      onPlay={(id) => onPlay(preview.entries.findIndex((e) => String(e.track.id) === id))}
    />
  );
}

export function MixBuilder({
  api,
  scope,
  library,
  start,
  narrow,
  onPlay,
  onPlaylistSaved,
  onRecipeSaved,
}: {
  /** Null while the server can't be reached. */
  api: DiscoveryApi | null;
  scope: PlaylistScope;
  library: LibraryApi;
  start: MixStart;
  narrow: boolean;
  onPlay: (tracks: Track[], start: number) => void;
  onPlaylistSaved: (name: string) => void;
  onRecipeSaved: (saved: SavedRecipe) => void;
}) {
  const [saved, setSaved] = useState(start.saved ?? null);
  const gone = saved && !saved.available ? JSON.stringify(saved.recipe.sources) : null;
  const blocked = (r: FullRecipe) => gone !== null && JSON.stringify(r.sources) === gone;
  const mix = useMix(api, saved?.recipe ?? null, blocked);
  const { recipe, preview, busy, error } = mix;
  // A new mix starts with the output's own fade, so the preview matches playback.
  const { start: begin } = mix;
  const opened = start.recipe;
  const waiting = !recipe;
  useEffect(() => {
    if (!waiting) return;
    let live = true;
    void outputFade().then(
      (fadeSeconds) => live && begin({ ...defaultRecipe, fadeSeconds, ...opened }),
    );
    return () => {
      live = false;
    };
  }, [waiting, begin, opened]);

  const [names, setNames] = useState(start.names ?? {});
  const playlists = usePlaylists(scope).list;
  const nameOf = useSeedNames(scope, recipe?.sources ?? [], names, playlists);
  const [adding, setAdding] = useState(false);
  const [filters, setFilters] = useState(false);
  const [naming, setNaming] = useState<"playlist" | "recipe" | "update" | null>(null);
  const suggestion = useMemo(() => {
    const first = recipe?.sources[0];
    return saved?.name ?? (first ? `${nameOf(first)} mix` : "My mix");
  }, [saved, recipe, nameOf]);

  if (!recipe) return <Head title="Build a mix" />;
  const off = !api;
  const missing = blocked(recipe);
  const tracks = preview ? tracksOfMix(preview) : [];
  const invalid = !!tempoError(recipe.minBpm, recipe.maxBpm) || missing;
  const controls = (
    <Controls
      recipe={recipe}
      onChange={mix.change}
      nameOf={nameOf}
      onAdd={() => setAdding(true)}
      disabled={off}
    />
  );
  return (
    <div className="app-mix" data-narrow={narrow || undefined}>
      <Head label={saved ? "Recipe" : undefined} title={saved?.name ?? "Build a mix"}>
        <p className="ta-secondary" role="status">
          {busy
            ? "Picking tracks…"
            : preview?.entries.length
              ? `${trackCount(tracks.length)} · about ${listeningLength(preview.durationMs)}`
              : " "}
        </p>
      </Head>
      <div className="app-actions">
        <Button
          variant="primary"
          icon={<Play size={16} />}
          disabled={!tracks.length}
          onClick={() => onPlay(tracks, 0)}
        >
          Play
        </Button>
        {narrow && (
          <Button icon={<SlidersHorizontal size={16} />} onClick={() => setFilters(true)}>
            Filters
          </Button>
        )}
        <Button
          icon={<Shuffle size={16} />}
          disabled={off || busy || invalid}
          onClick={() => mix.shuffle()}
        >
          Shuffle again
        </Button>
        <Button
          icon={<ListMusic size={16} />}
          disabled={off || busy || !tracks.length}
          onClick={() => setNaming("playlist")}
        >
          Save playlist
        </Button>
        {saved && (
          <Button
            icon={<Save size={16} />}
            disabled={off || invalid}
            onClick={() => setNaming("update")}
          >
            Update recipe
          </Button>
        )}
        <Button
          icon={<Save size={16} />}
          disabled={off || invalid}
          onClick={() => setNaming("recipe")}
        >
          {saved ? "Save as new recipe" : "Save recipe"}
        </Button>
      </div>
      {off && <p className="ta-secondary">Connect to the server to change this mix.</p>}
      <div className="app-mix__body">
        {!narrow && controls}
        <section className="app-mix__preview" aria-label="Preview" aria-busy={busy}>
          {missing && (
            <p role="status">
              Some music this recipe starts from is no longer in the library. Remove it under Start
              from to use the recipe again.
            </p>
          )}
          {error && (
            <div className="app-mix-problem" role="alert">
              <p className="app-error">{error}</p>
              <Button size="sm" onClick={mix.retry} disabled={off || busy}>
                Try again
              </Button>
            </div>
          )}
          {preview && !preview.entries.length && !missing && (
            <EmptyState
              icon={<Blend size={22} />}
              title="Nothing fits yet"
              body={emptyText(recipe)}
            />
          )}
          {preview && preview.entries.length > 0 && (
            <>
              <MixTracks
                preview={preview}
                busy={busy}
                disabled={off || !mix.canEditOrder}
                onPlay={(i) => onPlay(tracks, i)}
                onReplace={mix.replace}
                onMove={mix.move}
              />
              <p className="ta-tertiary">
                Length and fades are estimates.{" "}
                {preview.coverage.analysed < preview.coverage.total
                  ? `${preview.coverage.analysed.toLocaleString()} of ${preview.coverage.total.toLocaleString()} tracks in this library are analysed; the rest are matched by tags and listening history.`
                  : "Every track in this library is analysed."}
              </p>
            </>
          )}
        </section>
      </div>
      {narrow && (
        <Dialog
          open={filters}
          onClose={() => setFilters(false)}
          title="Filters"
          variant="sheet"
          swipeToClose
        >
          {filters && controls}
        </Dialog>
      )}
      {adding && (
        <SourceDialog
          library={library}
          scope={scope}
          sources={recipe.sources}
          limit={MAX_SOURCES}
          onClose={() => setAdding(false)}
          onAdd={(seed, name) => {
            setNames((n) => ({ ...n, [seedKey(seed)]: name }));
            mix.change({ sources: [...recipe.sources, seed] });
          }}
        />
      )}
      {api && naming === "playlist" && preview && (
        <NameDialog
          title="Save as playlist"
          initial={suggestion}
          action="Save playlist"
          note="Keeps exactly these tracks in this order."
          onClose={() => setNaming(null)}
          onSave={(name) => api.savePlaylist(name, preview).then(() => onPlaylistSaved(name))}
        />
      )}
      {api && saved && naming === "update" && (
        <NameDialog
          title="Update recipe"
          initial={saved.name}
          action="Update recipe"
          note="Replaces the saved filters with the ones you see."
          onClose={() => setNaming(null)}
          onSave={(name) =>
            api.update(saved.id, name, recipe).then((next) => {
              setSaved(next);
              onRecipeSaved(next);
            })
          }
        />
      )}
      {api && naming === "recipe" && (
        <NameDialog
          title="Save recipe"
          initial={saved ? "" : suggestion}
          action="Save recipe"
          note="Keeps the filters, not the tracks. Opening it picks a new mix each time."
          onClose={() => setNaming(null)}
          onSave={(name) =>
            api.create(name, recipe).then((next) => {
              setSaved(next);
              onRecipeSaved(next);
            })
          }
        />
      )}
    </div>
  );
}
