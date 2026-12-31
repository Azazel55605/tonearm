/** The library search's track mode: every field, lyrics and tags, with filters as chips. */
import { useEffect, useRef, useState, type FormEvent } from "react";
import { Play, Search as SearchIcon } from "lucide-react";
import {
  Button,
  Chip,
  ChipRow,
  Dialog,
  EmptyState,
  SelectField,
  TextField,
  TrackList,
} from "@tonearm/design";
import { errorText, type Track } from "./bridge";
import { useDownloadMarks } from "./downloads";
import { useItemMenu } from "./ItemMenu";
import { useFavourites } from "./listening";
import type { Hit } from "./personal";
import { useKeyed, usePersonal, type PersonalApi } from "./personalTools";
import type { PlaylistScope } from "./playlists";
import { Problem, trackRows } from "./screens";
import {
  TEXT_FILTERS,
  filterChips,
  noFilters,
  trackQuery,
  yearProblem,
  type TrackFilters,
} from "./trackQuery";

const PAGE = 50;
const PAUSE_MS = 250;

interface Found {
  query: string;
  items: Hit[];
  next: number | null;
  error: string | null;
}

/** Waits for a pause in typing, starts over when the query changes and drops late replies. */
function useTrackSearch(api: PersonalApi | null, query: string, version: number) {
  const [found, setFound] = useState<Found | null>(null);
  const [more, setMore] = useState(false);
  // Which search is current; replies to an earlier one are ignored.
  const run = useRef(0);
  useEffect(() => {
    const id = ++run.current;
    if (!api || !query) return;
    const timer = setTimeout(() => {
      api.search(query, 0, PAGE).then(
        (r) => {
          if (run.current !== id) return;
          setMore(false);
          setFound({ query, ...r, error: null });
        },
        (e: unknown) => {
          if (run.current !== id) return;
          setMore(false);
          setFound({ query, items: [], next: null, error: errorText(e) });
        },
      );
    }, PAUSE_MS);
    return () => clearTimeout(timer);
  }, [api, query, version]);
  const loadMore = () => {
    if (!api || !found || found.next === null || more || found.query !== query) return;
    const id = run.current;
    setMore(true);
    api
      .search(query, found.next, PAGE)
      .then(
        (r) =>
          run.current === id &&
          setFound((f) => f && { ...f, items: [...f.items, ...r.items], next: r.next }),
        (e: unknown) => run.current === id && setFound((f) => f && { ...f, error: errorText(e) }),
      )
      .finally(() => run.current === id && setMore(false));
  };
  return {
    found: query ? found : null,
    searching: !!query && found?.query !== query,
    more,
    loadMore,
  };
}

export function TrackSearch({
  scope,
  text,
  filters,
  onFilters,
  currentId,
  onPlay,
  onQueue,
  onPlayFrom,
}: {
  scope: PlaylistScope;
  text: string;
  filters: TrackFilters;
  onFilters: (f: TrackFilters) => void;
  currentId: number | null;
  onPlay: (tracks: Track[], start: number) => void;
  onQueue?: ((tracks: Track[], where: "next" | "end") => void) | undefined;
  /** Starts a track at a line of its lyrics; leave out where the player can't seek. */
  onPlayFrom?: ((tracks: Track[], start: number, positionMs: number) => void) | undefined;
}) {
  const tools = usePersonal();
  const api = tools?.api(scope) ?? null;
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const favourites = useFavourites();
  const query = trackQuery(text, filters);
  const { found, searching, more, loadMore } = useTrackSearch(api, query, tools?.version ?? 0);
  const chips = filterChips(filters);
  const items = found?.items ?? [];
  const tracks = items.map((h) => h.track);
  return (
    <div className="app-results app-track-search" aria-busy={searching}>
      {chips.length > 0 && (
        <ChipRow label="Filters">
          {chips.map((c) => (
            <Chip
              key={c.key}
              removeLabel={`Remove filter ${c.label}`}
              onRemove={() => onFilters(c.without)}
            >
              {c.label}
            </Chip>
          ))}
          {chips.length > 1 && (
            <Button size="sm" variant="ghost" onClick={() => onFilters(noFilters)}>
              Clear filters
            </Button>
          )}
        </ChipRow>
      )}
      {found?.error && !searching && <Problem message={found.error} />}
      {!query && (
        <p className="ta-secondary">Type part of a title, name or lyric, or add a filter.</p>
      )}
      {found && !found.error && !items.length && !searching && (
        <EmptyState
          icon={<SearchIcon size={22} />}
          title="No tracks found"
          body={
            chips.length
              ? "Every word and filter has to match. Try removing one."
              : "Try fewer words, or part of a name or lyric."
          }
        />
      )}
      {items.length > 0 && (
        <TrackList label="Tracks found">
          {trackRows(
            tracks,
            currentId,
            (i) => onPlay(tracks, i),
            (_, i) => i + 1,
            onQueue,
            false,
            menu,
            marks,
            favourites,
            undefined,
            (t, i) => {
              const lyric = items[i]?.lyric;
              if (!lyric) return undefined;
              const at = lyric.positionMs;
              return (
                <>
                  <q className="app-lyric-hit ta-secondary">{lyric.line}</q>
                  {at !== null && onPlayFrom && (
                    <Button
                      size="sm"
                      variant="ghost"
                      icon={<Play size={14} />}
                      aria-label={`Play ${t.title} from this line`}
                      onClick={() => onPlayFrom(tracks, i, at)}
                    >
                      Play from line
                    </Button>
                  )}
                </>
              );
            },
          )}
        </TrackList>
      )}
      {found?.next != null && !searching && (
        <div className="app-more">
          <Button variant="ghost" disabled={more} onClick={loadMore}>
            {more ? "Loading…" : "Show more tracks"}
          </Button>
        </div>
      )}
    </div>
  );
}

export function FilterSheet({
  scope,
  filters,
  sheet,
  onApply,
  onClose,
}: {
  scope: PlaylistScope;
  filters: TrackFilters;
  sheet: boolean;
  onApply: (f: TrackFilters) => void;
  onClose: () => void;
}) {
  const tools = usePersonal();
  const api = tools?.api(scope) ?? null;
  const tags = useKeyed(
    api ? `tags/${scope}` : null,
    () => (api as PersonalApi).tags(),
    tools?.version,
  );
  const [draft, setDraft] = useState(filters);
  const [checked, setChecked] = useState(false);
  const from = checked ? yearProblem(draft.from) : null;
  const to = checked ? yearProblem(draft.to) : null;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setChecked(true);
    if (!yearProblem(draft.from) && !yearProblem(draft.to)) onApply(draft);
  };
  const options = tags.data ?? (draft.tag ? [draft.tag] : []);
  return (
    <Dialog
      open
      onClose={onClose}
      variant={sheet ? "sheet" : "dialog"}
      title="Filter tracks"
      actions={
        <>
          <Button variant="ghost" onClick={() => setDraft(noFilters)}>
            Clear all
          </Button>
          <Button variant="primary" type="submit" form="app-track-filters">
            Show tracks
          </Button>
        </>
      }
    >
      <form id="app-track-filters" className="app-track-filters" onSubmit={submit}>
        {TEXT_FILTERS.map(({ field, label }) => (
          <TextField
            key={field}
            label={label}
            value={draft.text[field] ?? ""}
            maxLength={100}
            autoComplete="off"
            onChange={(e) =>
              setDraft({ ...draft, text: { ...draft.text, [field]: e.target.value } })
            }
          />
        ))}
        <SelectField
          label="Tag"
          value={draft.tag?.id ?? ""}
          options={[
            { value: "", label: options.length || !tags.data ? "Any tag" : "No tags yet" },
            ...options.map((t) => ({ value: t.id, label: t.name })),
          ]}
          onChange={(e) =>
            setDraft({ ...draft, tag: options.find((t) => t.id === e.target.value) ?? null })
          }
        />
        <TextField
          label="From year"
          inputMode="numeric"
          maxLength={4}
          value={draft.from}
          error={from}
          onChange={(e) => setDraft({ ...draft, from: e.target.value })}
        />
        <TextField
          label="To year"
          inputMode="numeric"
          maxLength={4}
          value={draft.to}
          error={to}
          onChange={(e) => setDraft({ ...draft, to: e.target.value })}
        />
      </form>
    </Dialog>
  );
}
