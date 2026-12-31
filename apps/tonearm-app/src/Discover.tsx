/** You → Discover: daily picks, mixes, recipes, and saved and scheduled stations. */
import { useEffect, useState, type ReactNode } from "react";
import { Pencil, Play, SlidersHorizontal, Trash2 } from "lucide-react";
import {
  Artwork,
  Button,
  Dialog,
  IconButton,
  Segmented,
  TrackList,
  TrackRow,
  discoveryText,
  listeningLength,
} from "@tonearm/design";
import { errorText, trackArt, type Track } from "./bridge";
import type { MixPreview, SavedRecipe } from "./discovery";
import {
  emptyText,
  MODE_HINT,
  MODES,
  tracksOfMix,
  type DiscoveryApi,
  type FullRecipe,
} from "./mix";
import { useItemMenu } from "./ItemMenu";

type PlayTracks = (tracks: Track[], start: number) => void;
type Mode = FullRecipe["mode"];

const FIRST_PICKS = 6;

/** Today's picks: a ranked list that stays the same all day. */
export function PicksSection({
  api,
  onPlay,
  onBuild,
}: {
  /** Null while the server can't be reached. */
  api: DiscoveryApi | null;
  onPlay: PlayTracks;
  onBuild: (mode: Mode) => void;
}) {
  const [mode, setMode] = useState<Mode>("forYou");
  const [all, setAll] = useState(false);
  const [tick, setTick] = useState(0);
  const [state, setState] = useState<{
    mode: Mode;
    data: MixPreview | null;
    error: string | null;
  } | null>(null);
  const menu = useItemMenu();
  useEffect(() => {
    if (!api) return;
    let live = true;
    api.picks({ mode }).then(
      (data) => live && setState({ mode, data, error: null }),
      (e: unknown) => live && setState({ mode, data: null, error: errorText(e) }),
    );
    return () => {
      live = false;
    };
  }, [api, mode, tick]);
  const shown = state?.mode === mode ? state : null;
  const entries = shown?.data?.entries ?? [];
  const tracks = entries.map((e) => e.track);
  return (
    <section className="app-discover__section" aria-labelledby="picks-title">
      <div className="app-discover__head">
        <h2 id="picks-title" className="ta-title">
          Today’s picks
        </h2>
        <Segmented
          label="Picks"
          options={MODES}
          value={mode}
          onChange={(next) => {
            setMode(next);
            setAll(false);
          }}
        />
      </div>
      {!api ? (
        <p className="ta-secondary">Connect to the server to see your picks.</p>
      ) : shown?.error ? (
        <div className="app-mix-problem" role="alert">
          <p className="app-error">{shown.error}</p>
          <Button size="sm" onClick={() => setTick((t) => t + 1)}>
            Try again
          </Button>
        </div>
      ) : !shown ? (
        <div className="app-discover__loading" aria-busy="true" />
      ) : !entries.length ? (
        <p className="ta-secondary">{emptyText({ mode })}</p>
      ) : (
        <>
          <p className="ta-secondary">{MODE_HINT[mode]} New picks every day.</p>
          <div className="app-discover__buttons">
            <Button icon={<Play size={16} />} onClick={() => onPlay(tracks, 0)}>
              Play picks
            </Button>
            <Button
              variant="ghost"
              icon={<SlidersHorizontal size={16} />}
              onClick={() => onBuild(mode)}
            >
              Build a mix like this
            </Button>
          </div>
          <div className="app-picks">
            <TrackList label="Picks">
              {(all ? entries : entries.slice(0, FIRST_PICKS)).map(({ track, reasons }, i) => (
                <TrackRow
                  key={track.id}
                  artwork={
                    <Artwork
                      src={trackArt(track, 96)}
                      seed={`${track.artist.name} — ${track.album.name}`}
                      alt=""
                      size={40}
                      loading="lazy"
                    />
                  }
                  title={track.title}
                  artist={[track.artist.name, reasons[0]].filter(Boolean).join(" · ")}
                  durationSec={track.durationMs / 1000}
                  onPlay={() => onPlay(tracks, i)}
                  onMenu={
                    menu
                      ? (at) => menu.open({ kind: "track", track, list: tracks, index: i }, at)
                      : undefined
                  }
                />
              ))}
            </TrackList>
          </div>
          {entries.length > FIRST_PICKS && (
            <Button variant="ghost" onClick={() => setAll(!all)} aria-expanded={all}>
              {all ? "Show fewer" : `Show all ${entries.length}`}
            </Button>
          )}
        </>
      )}
    </section>
  );
}

const recipeText = ({ recipe: r }: SavedRecipe) =>
  [
    MODES.find((m) => m.value === r.mode)?.label,
    listeningLength(r.minutes * 60_000),
    discoveryText(r.discovery),
    r.minBpm !== null || r.maxBpm !== null
      ? r.minBpm === null
        ? `up to ${r.maxBpm} BPM`
        : r.maxBpm === null
          ? `from ${r.minBpm} BPM`
          : `${r.minBpm}–${r.maxBpm} BPM`
      : null,
  ]
    .filter(Boolean)
    .join(" · ");

/** Draws a recipe and hands over its tracks; explains why there are none. */
export async function drawRecipe(api: DiscoveryApi, id: string) {
  // The definition may have changed since the list loaded, e.g. after a rescan.
  const saved = await api.get(id);
  if (!saved.available)
    throw new Error("Some music this recipe starts from is no longer in the library.");
  const preview = await api.preview({ recipe: saved.recipe });
  if (!preview.entries.length) throw new Error(emptyText(saved.recipe));
  return tracksOfMix(preview);
}

export function RecipesSection({
  api,
  onPlay,
  onOpen,
}: {
  api: DiscoveryApi | null;
  onPlay: PlayTracks;
  onOpen: (saved: SavedRecipe) => void;
}) {
  const [recipes, setRecipes] = useState<SavedRecipe[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<SavedRecipe | null>(null);
  const [busy, setBusy] = useState(false);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!api) return;
    let live = true;
    api.list().then(
      (list) => live && setRecipes(list),
      (e: unknown) => live && setError(errorText(e)),
    );
    return () => {
      live = false;
    };
  }, [api, tick]);
  const work = (action: Promise<unknown>) => {
    setBusy(true);
    setError(null);
    void action
      .catch((e: unknown) => setError(errorText(e)))
      .finally(() => {
        setBusy(false);
        setTick((t) => t + 1);
      });
  };
  return (
    <section className="app-discover__section" aria-labelledby="recipes-title">
      <h2 id="recipes-title" className="ta-title">
        Recipes
      </h2>
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
      {!api ? (
        <p className="ta-secondary">Connect to the server to use your recipes.</p>
      ) : recipes?.length === 0 ? (
        <p className="ta-secondary">
          A recipe keeps the filters of a mix and picks new tracks each time. Build a mix and choose
          Save recipe.
        </p>
      ) : (
        <ul className="app-stations__list">
          {recipes?.map((r) => (
            <li key={r.id} className="app-stations__row">
              <IconButton
                label={`Play ${r.name}`}
                icon={<Play size={18} />}
                disabled={busy || !r.available}
                onClick={() => work(drawRecipe(api, r.id).then((tracks) => onPlay(tracks, 0)))}
              />
              <span className="app-stations__text">
                <span>{r.name}</span>
                <span className="ta-secondary">
                  {r.available ? recipeText(r) : "Source unavailable. Edit it to choose others."}
                </span>
              </span>
              <IconButton
                label={`Edit ${r.name}`}
                icon={<Pencil size={16} />}
                disabled={busy}
                onClick={() => onOpen(r)}
              />
              <IconButton
                label={`Delete ${r.name}`}
                icon={<Trash2 size={16} />}
                disabled={busy}
                onClick={() => setDeleting(r)}
              />
            </li>
          ))}
        </ul>
      )}
      <Dialog
        open={deleting !== null}
        onClose={() => setDeleting(null)}
        title={deleting ? `Delete ${deleting.name}?` : "Delete recipe?"}
        actions={
          <>
            <Button onClick={() => setDeleting(null)}>Keep recipe</Button>
            <Button
              variant="primary"
              disabled={busy}
              onClick={() => {
                const r = deleting;
                setDeleting(null);
                if (r && api) work(api.remove(r.id));
              }}
            >
              Delete recipe
            </Button>
          </>
        }
      >
        <p>Playlists and stations made with it stay as they are.</p>
      </Dialog>
    </section>
  );
}

/** Around the mixes and saved stations: what Discover adds. */
export interface DiscoverActions {
  onPlay: PlayTracks;
  onBuild: (mode?: Mode) => void;
  onRecipe: (saved: SavedRecipe) => void;
  /** Changes after a recipe or station was saved elsewhere. */
  version: number;
  /** The scheduled stations of a server account; left out for this device. */
  scheduled?: ReactNode;
  /** Recommendations from the account's ListenBrainz; left out for this device. */
  listenBrainz?: ReactNode;
  /** Saved stations are on the server, where a music card can play them. */
  cards: boolean;
}
