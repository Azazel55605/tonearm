/** The mix builder's rules, texts and requests, apart from its screens. */
import { useCallback, useEffect, useRef, useState } from "react";
import { cast } from "./castBridge";
import { deviceLibrary, errorText, library, sound, type Track } from "./bridge";
import type {
  makeDiscoveryApi,
  MixDraw,
  MixPreview,
  MixRecipe,
  MixTransition,
  MusicProfile,
} from "./discovery";
import type { PlaylistScope, PlaylistSummary } from "./playlists";
import { seedText, type RadioSeed } from "./radio";

export type DiscoveryApi = ReturnType<typeof makeDiscoveryApi>;
export type FullRecipe = Required<MixRecipe>;

export const MAX_SOURCES = 12;
const MAX_EXCLUDED = 500;
export const BPM = { min: 30, max: 240 };

export const defaultRecipe: FullRecipe = {
  sources: [],
  onlySources: false,
  mode: "forYou",
  minutes: 45,
  discovery: 50,
  minBpm: null,
  maxBpm: null,
  curve: "balanced",
  fadeSeconds: 6,
};

export const MODES = [
  { value: "forYou", label: "For you" },
  { value: "unheard", label: "Unheard" },
  { value: "rediscover", label: "Rediscover" },
] as const;

export const MODE_HINT: Record<FullRecipe["mode"], string> = {
  forYou: "From your favourites, what you play and what sounds similar.",
  unheard: "Only tracks you haven’t played yet.",
  rediscover: "Tracks you played before, but not in the last 90 days.",
};

export const CURVES = [
  { value: "balanced", label: "Balanced" },
  { value: "rising", label: "Rising" },
  { value: "falling", label: "Falling" },
  { value: "peak", label: "Peak in the middle" },
  { value: "steady", label: "Steady" },
];

const LENGTHS = [15, 30, 45, 60, 90, 120, 180, 240, 360, 480];
const lengthText = (minutes: number) => {
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  if (!h) return `${m} minutes`;
  const hours = `${h} ${h === 1 ? "hour" : "hours"}`;
  return m ? `${hours} ${m} minutes` : hours;
};
/** The usual lengths, with a recipe's own when it's another one. */
export const lengthOptions = (minutes: number) =>
  [...new Set([...LENGTHS, minutes])]
    .sort((a, b) => a - b)
    .map((m) => ({ value: String(m), label: lengthText(m) }));

/** Why there's nothing to play with these filters. */
export function emptyText(recipe: MixRecipe) {
  const filtered = !!recipe.onlySources || recipe.minBpm != null || recipe.maxBpm != null;
  if (recipe.mode === "rediscover")
    return filtered
      ? "Nothing to rediscover with these filters. Allow more music or any tempo."
      : "Not enough listening history yet. Rediscover needs tracks you played more than 90 days ago and not since.";
  if (recipe.mode === "unheard")
    return filtered
      ? "No unheard tracks fit these filters. Allow more music or any tempo."
      : "You’ve played everything in this library.";
  return filtered
    ? "No tracks fit these filters. Allow more music or any tempo."
    : "No tracks to choose from yet. Add music to this library first.";
}

/** One problem at a time, next to the tempo fields. */
export function tempoError(min: number | null, max: number | null) {
  for (const v of [min, max])
    if (v !== null && (!Number.isInteger(v) || v < BPM.min || v > BPM.max))
      return `Use whole numbers from ${BPM.min} to ${BPM.max}.`;
  if (min !== null && max !== null && min > max) return "The slowest tempo is above the fastest.";
  return null;
}

const seconds = (ms: number) => `${(ms / 1000).toFixed(1).replace(/\.0$/, "")} s`;

/** How one track is expected to lead into the next. */
export function transitionText(t: MixTransition) {
  switch (t.reason) {
    case "smart":
      return `Smart fade, ${seconds(t.overlapMs)}${t.plan?.downbeat ? ", on the beat" : ""}`;
    case "fixed":
      return `Fade, ${seconds(t.overlapMs)}`;
    case "album":
      return "No fade, the album plays on";
    case "format":
      return "No fade, the formats differ";
    case "short":
      return "No fade, a track is too short";
    case "off":
      return "No fade";
  }
}

/** The measurements worth a glance; missing ones are left out. */
export function profileText(p: MusicProfile | null) {
  if (!p) return "";
  return [
    p.bpm ? `${Math.round(p.bpm)} BPM` : "",
    p.key ?? "",
    `energy ${Math.round(p.energy)} of 100`,
  ]
    .filter(Boolean)
    .join(" · ");
}

/** The output's own fade, so the preview matches what plays. Off is 0. */
export function outputFade(): Promise<number> {
  return (async () => sound.get())().then(
    ({ store }) =>
      store.crossfade.enabled ? Math.min(15, Math.max(0, Math.round(store.crossfade.seconds))) : 0,
    () => defaultRecipe.fadeSeconds,
  );
}

export const seedKey = (seed: RadioSeed) =>
  seed.kind === "folder" ? `folder/${seed.rootId}/${seed.path}` : `${seed.kind}/${seed.id}`;

/** Names for sources that come as IDs, e.g. from a saved recipe. */
export function useSeedNames(
  scope: PlaylistScope,
  seeds: RadioSeed[],
  known: Record<string, string>,
  playlists: PlaylistSummary[] | null,
) {
  const [found, setFound] = useState<Record<string, string>>({});
  const asked = useRef(new Set<string>());
  const wanted = seeds.map(seedKey).join("\n");
  useEffect(() => {
    let live = true;
    const pending = asked.current;
    const from = scope === "device" ? deviceLibrary : library;
    for (const seed of seeds) {
      const key = seedKey(seed);
      if (known[key] || pending.has(key)) continue;
      const name =
        seed.kind === "artist"
          ? from.artist(seed.id).then((a) => a.name)
          : seed.kind === "album"
            ? from.album(seed.id).then((a) => a.title)
            : seed.kind === "track"
              ? cast.tracks([seed.id]).then((t) => t[0]?.title)
              : null;
      if (!name) continue;
      pending.add(key);
      name.then(
        (n) => live && n && setFound((f) => ({ ...f, [key]: n })),
        () => undefined,
      );
    }
    return () => {
      live = false;
      pending.clear();
    };
    // `wanted` stands for `seeds`, which is a new list on every edit.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scope, wanted]);
  return (seed: RadioSeed) => {
    const name = known[seedKey(seed)] ?? found[seedKey(seed)];
    if (name) return name;
    if (seed.kind === "playlist")
      return playlists?.find((p) => p.id === seed.id)?.name ?? "A playlist";
    if (seed.kind === "folder") return seed.path.split("/").pop() || "A whole music folder";
    return seedText(seed);
  };
}

export const tracksOfMix = (preview: MixPreview): Track[] => preview.entries.map((e) => e.track);

/** A fade-only edit can keep the order of the last successful draw. */
const selection = (recipe: MixDraw["recipe"]) => JSON.stringify({ ...recipe, fadeSeconds: 0 });

const DEBOUNCE_MS = 400;

/**
 * The preview for a recipe. Edits wait for a pause and keep the seed; only the newest reply
 * counts, and a failed request leaves the preview as it was. `blocked` recipes are never drawn,
 * e.g. one whose saved sources are gone.
 */
export function useMix(
  api: DiscoveryApi | null,
  initial: FullRecipe | null,
  blocked: (recipe: FullRecipe) => boolean = () => false,
) {
  const [recipe, setRecipe] = useState(initial);
  const [preview, setPreview] = useState<MixPreview | null>(null);
  const [previewSelection, setPreviewSelection] = useState<string>();
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const turn = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const rejected = useRef<number[]>([]);
  /** A draw is on its way; a lost connection drops it, the next one sends it again. */
  const waiting = useRef(false);
  const last = useRef<{ draw: MixDraw; accepted?: (() => void) | undefined } | null>(null);

  const request = useCallback(
    (draw: MixDraw, delay = 0, accepted?: () => void) => {
      if (!api) return;
      const mine = ++turn.current;
      clearTimeout(timer.current);
      last.current = { draw, accepted };
      waiting.current = true;
      setBusy(true);
      timer.current = setTimeout(() => {
        api.preview({ exclude: rejected.current, ...draw }).then(
          (next) => {
            if (mine !== turn.current) return;
            waiting.current = false;
            accepted?.();
            setPreview(next);
            setPreviewSelection(selection(draw.recipe));
            setError(null);
            setBusy(false);
          },
          (e: unknown) => {
            if (mine !== turn.current) return;
            waiting.current = false;
            setError(errorText(e));
            setBusy(false);
          },
        );
      }, delay);
    },
    [api],
  );
  useEffect(
    () => () => {
      turn.current++;
      clearTimeout(timer.current);
    },
    [api],
  );

  // The first draw, once there's a recipe that can be drawn, or one a lost connection dropped.
  const ready = !!recipe && !blocked(recipe);
  const drawn = useRef(false);
  useEffect(() => {
    if (!api) return;
    if (waiting.current && last.current) request(last.current.draw, 0, last.current.accepted);
    else if (ready && recipe && !drawn.current && !preview) request({ recipe });
    // Later edits go through `change`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [api, ready, request]);

  const seed = preview ? { seed: preview.seed } : {};
  const ids = preview?.entries.map((e) => e.track.id) ?? [];
  const valid = (r: FullRecipe) =>
    !blocked(r) && !tempoError(r.minBpm, r.maxBpm) && (!r.onlySources || r.sources.length > 0);

  return {
    recipe,
    preview,
    canEditOrder: !!recipe && previewSelection === selection(recipe),
    error,
    busy: busy && !!api,
    /** Sets the recipe before the first draw, e.g. once the output's fade is known. */
    start: setRecipe,
    change: (patch: Partial<FullRecipe>, delay = DEBOUNCE_MS) => {
      if (!recipe) return;
      const next = { ...recipe, ...patch };
      if (!next.sources.length) next.onlySources = false;
      drawn.current = true;
      setRecipe(next);
      if (!valid(next)) {
        // A reply for the earlier filters would no longer match the controls.
        turn.current++;
        clearTimeout(timer.current);
        waiting.current = false;
        setError(null);
        setBusy(false);
        return;
      }
      request(
        {
          recipe: next,
          ...seed,
          // Pending or failed filter edits may differ from the tracks on screen.
          ...(ids.length && previewSelection === selection(next) ? { trackIds: ids } : {}),
        },
        delay,
      );
    },
    shuffle: () => recipe && valid(recipe) && request({ recipe }),
    retry: () => last.current && request(last.current.draw, 0, last.current.accepted),
    replace: (id: number) => {
      if (!recipe || busy) return;
      const exclude = [...rejected.current.filter((r) => r !== id), id].slice(-MAX_EXCLUDED);
      request({ recipe, ...seed, trackIds: ids, replaceId: id, exclude }, 0, () => {
        rejected.current = exclude;
      });
    },
    move: (from: number, to: number) => {
      // A new selection is on its way: this order is about to be replaced.
      if (!recipe || !preview || (busy && !last.current?.draw.trackIds)) return;
      const entries = [...preview.entries];
      const [moved] = entries.splice(from, 1);
      if (!moved) return;
      entries.splice(to, 0, moved);
      // Shown at once; the reply brings the new transitions.
      setPreview({ ...preview, entries, transitions: [] });
      request({ recipe, ...seed, trackIds: entries.map((e) => e.track.id) });
    },
  };
}
