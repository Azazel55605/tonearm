import { useCallback, useEffect, useEffectEvent, useRef, useState } from "react";
import {
  Button,
  Checkbox,
  Dialog,
  Glass,
  OriginForm,
  TextField,
  originClues,
  originDraft,
  type ArtistPoint,
  type MusicMap,
  type OriginLookup,
  type OriginPin,
  type OriginPreview,
  type PlaceHit,
} from "@tonearm/design";
import { api, ApiError, errorMessage } from "../api";
import { Candidate } from "./Candidate";
import { OriginPlacement } from "./OriginPlacement";

const PAGE = 50;
type LookupOptions = Pick<OriginLookup, "musicBrainzId" | "place">;

const placeText = (p: PlaceHit) =>
  [...new Set([p.name, p.admin1, p.country].filter(Boolean))].join(", ");

const fromPlace = (p: PlaceHit, source: string) =>
  originDraft({
    label: placeText(p),
    latitude: p.latitude,
    longitude: p.longitude,
    source,
  });

/** One artist's place. Lookups run only when asked, and nothing is saved until Save place. */
function Review({ point, onSaved }: { point: ArtistPoint; onSaved: () => void }) {
  const { artistId, artist, origin } = point;
  const [draft, setDraft] = useState(() => originDraft(origin));
  const [preview, setPreview] = useState<OriginPreview | null>(null);
  const [place, setPlace] = useState("");
  const [searched, setSearched] = useState(false);
  const [choice, setChoice] = useState<PlaceHit | null>(null);
  const [placesOpen, setPlacesOpen] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [retry, setRetry] = useState<LookupOptions | null>(null);
  const [activity, setActivity] = useState<"lookup" | "save" | null>(null);
  const busy = activity !== null;
  const form = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (choice) form.current?.scrollIntoView?.({ block: "nearest" });
  }, [choice]);
  const run = async (operation: "lookup" | "save", work: () => Promise<void>) => {
    setRetry(null);
    setActivity(operation);
    setError(null);
    try {
      await work();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setActivity(null);
    }
  };
  const look = (more: LookupOptions = {}, canRetry = true) =>
    void run("lookup", async () => {
      let result: OriginPreview;
      try {
        result = await api.lookupOrigin({ artistId, online: true, ...more });
      } catch (e) {
        if (!canRetry || !(e instanceof ApiError) || e.code !== "provider_error") throw e;
        setRetry(more);
        return;
      }
      const selected = result.selected;
      setSearched(!!more.place);
      setChoice(null);
      setPreview(result);
      const first = result.places[0];
      setPlacesOpen(!first || (!selected && result.places.length > 1));
      if (selected) {
        const area = selected.beginArea || selected.area || "";
        setPlace(area);
        // Replace the whole draft together. An earlier pin's coordinates
        // must never be attached to a different MusicBrainz artist.
        setDraft(
          first
            ? fromPlace(first, selected.sourceUrl)
            : originDraft({ label: area, source: selected.sourceUrl }),
        );
        setChoice(first ?? null);
      } else if (more.place && first && result.places.length === 1) {
        setDraft(fromPlace(first, draft.source));
        setChoice(first);
      }
    });
  // A prolonged provider outage can outlast the server's short retries.
  // Never replay a save or replace edits made during the wait.
  const resume = useEffectEvent((request: LookupOptions) => look(request, false));
  useEffect(() => {
    if (!retry) return;
    const timer = window.setTimeout(() => resume(retry), 8000);
    return () => window.clearTimeout(timer);
  }, [retry]);
  const save = (next: OriginPin | null) =>
    void run("save", async () => {
      await api.setOrigin({ artistId, artist, origin: next });
      onSaved();
    });
  const choosePlace = (p: PlaceHit) => {
    setRetry(null);
    setPlacesOpen(false);
    setChoice(p);
    setDraft(fromPlace(p, preview?.selected?.sourceUrl ?? draft.source));
  };
  const term = place.trim();
  const clues = originClues(point);
  return (
    <div className="admin-stack">
      {origin ? (
        <p>
          On the map at <strong>{origin.label}</strong>. Source: {origin.source}
        </p>
      ) : (
        <p>Not on the map yet. Listeners can still play this artist from the list.</p>
      )}
      {clues && <p className="ta-secondary">{clues}</p>}
      <div className="admin-row admin-row--start">
        <Button disabled={busy} onClick={() => look()}>
          Look up {artist} online
        </Button>
      </div>
      <p className="ta-secondary">
        Sends the artist’s name or tagged ID to MusicBrainz and a place name or ID to Open-Meteo.
        Only Save place updates the map.
      </p>
      {activity === "lookup" && (
        <p role="status">Looking up… Tonearm will retry if the service is busy.</p>
      )}
      {retry && (
        <div className="admin-row admin-row--start">
          <p role="status">The service is busy. Trying once more in a few seconds.</p>
          <Button size="sm" onClick={() => setRetry(null)}>
            Cancel retry
          </Button>
        </div>
      )}
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {preview && !preview.selected && preview.candidates.length > 0 && (
        <ul className="admin-people" role="list" aria-label="Possible artists">
          {preview.candidates.map((c) => (
            <Candidate
              key={c.id}
              artist={c}
              busy={busy}
              action="Use this artist"
              onUse={() => look({ musicBrainzId: c.id })}
            />
          ))}
        </ul>
      )}
      {preview?.selected && (
        <ul className="admin-people" role="list" aria-label="Artist looked up">
          <Candidate artist={preview.selected} busy={busy} />
        </ul>
      )}
      {preview?.warning && (
        <p role="alert" className="admin-error">
          {preview.warning}
        </p>
      )}
      {preview?.selected && !preview.selected.beginArea && (
        <p role="status">
          {preview.selected.area
            ? "MusicBrainz only lists an associated area. Check where this artist began before saving."
            : "MusicBrainz doesn’t say where they began. Find a place or enter one below."}
        </p>
      )}
      {choice && (
        <p role="status">
          {preview?.selected && !preview.certain ? "Suggested place" : "Filled in"} ·{" "}
          <strong>{placeText(choice)}</strong>. Check the details before saving.
        </p>
      )}
      <details
        className="admin-lookup"
        key={preview?.selected?.id ?? (searched ? "search" : "manual")}
        open={placesOpen}
        onToggle={(e) => setPlacesOpen(e.currentTarget.open)}
      >
        <summary>
          {preview?.places.length
            ? "Choose a place (" + preview.places.length + ")"
            : "Find coordinates"}
        </summary>
        <form
          className="admin-inline-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (term.length >= 2) look({ place: term });
          }}
        >
          <TextField
            label="Find a place"
            value={place}
            maxLength={128}
            disabled={busy}
            onChange={(e) => {
              setRetry(null);
              setPlace(e.target.value);
            }}
          />
          <Button type="submit" disabled={busy || term.length < 2}>
            Search
          </Button>
        </form>
        {preview && preview.places.length > 0 && (
          <ul className="admin-people" role="list" aria-label="Places">
            {preview.places.map((p, i) => (
              <li key={i} className="admin-person">
                <div>
                  <p>{placeText(p)}</p>
                  <p className="ta-secondary">
                    {p.latitude.toFixed(2)}, {p.longitude.toFixed(2)}
                  </p>
                </div>
                <Button
                  size="sm"
                  disabled={busy}
                  aria-label={`Use this place: ${placeText(p)}`}
                  aria-pressed={p === choice}
                  onClick={() => choosePlace(p)}
                >
                  Use this place
                </Button>
              </li>
            ))}
          </ul>
        )}
      </details>
      {preview &&
        !preview.warning &&
        !preview.places.length &&
        (searched ? (
          <p role="status">No places found. Try another spelling or enter coordinates below.</p>
        ) : preview.selected?.beginArea ? (
          <p role="status">
            No coordinates found for {preview.selected.beginArea}. Try another spelling or enter
            them below.
          </p>
        ) : (
          !preview.selected &&
          !preview.candidates.length && (
            <p role="status">No artists found. Find a place or enter one below.</p>
          )
        ))}
      <div ref={form}>
        <OriginForm
          value={draft}
          onChange={(next) => {
            setRetry(null);
            setDraft(next);
            setChoice(null);
          }}
          busy={busy}
          onSave={save}
          onReset={origin ? () => save(null) : undefined}
        />
      </div>
      <p className="ta-secondary">
        Everyone using this library sees the place and its source. Places are looked up with{" "}
        <a href="https://open-meteo.com/" target="_blank" rel="noreferrer">
          Open-Meteo
        </a>{" "}
        and data from{" "}
        <a href="https://www.geonames.org/" target="_blank" rel="noreferrer">
          GeoNames
        </a>
        .
      </p>
    </div>
  );
}

/** Where artists come from, for the music map. Starts with the ones nobody has placed. */
export function ArtistOrigins({ revision = 0 }: { revision?: number } = {}) {
  const [typed, setTyped] = useState("");
  const [q, setQ] = useState("");
  const [unknownOnly, setUnknownOnly] = useState(true);
  const [page, setPage] = useState<MusicMap | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<ArtistPoint | null>(null);
  const run = useRef(0);
  const load = useCallback(async (q: string, unknownOnly: boolean, before?: MusicMap) => {
    const mine = ++run.current;
    try {
      const next = await api.musicMap({
        q,
        unknownOnly,
        offset: before?.items.length ?? 0,
        limit: PAGE,
      });
      if (run.current !== mine) return;
      const known = new Set(before?.items.map((a) => a.artistId));
      setPage({
        ...next,
        items: [...(before?.items ?? []), ...next.items.filter((a) => !known.has(a.artistId))],
      });
      setError(null);
    } catch (e) {
      if (run.current === mine) setError(errorMessage(e));
    }
  }, []);
  useEffect(() => {
    const timer = setTimeout(() => setQ(typed.trim()), 250);
    return () => clearTimeout(timer);
  }, [typed]);
  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect -- set only once the reply is in
    void load(q, unknownOnly);
    const runs = run;
    return () => {
      runs.current++;
    };
  }, [load, q, unknownOnly]);
  const artists = (n: number) => `${n.toLocaleString()} ${n === 1 ? "artist" : "artists"}`;
  return (
    <Glass as="section" className="admin-panel" aria-labelledby="origins-title">
      <h2 className="ta-title" id="origins-title">
        Artist origins
      </h2>
      <p className="ta-secondary">
        Put artists on the music map in Discover. Add places by hand or let the server look them up.
      </p>
      <OriginPlacement
        revision={revision}
        onChanged={() => {
          if (!open) void load(q, unknownOnly);
        }}
      />
      <div className="admin-people__filters">
        <TextField
          label="Search artists"
          type="search"
          value={typed}
          maxLength={200}
          onChange={(e) => setTyped(e.target.value)}
        />
        <Checkbox
          label="Not on the map"
          checked={unknownOnly}
          onChange={(e) => setUnknownOnly(e.target.checked)}
        />
      </div>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {!page && !error && <p role="status">Loading…</p>}
      {page && (
        <>
          <p className="ta-secondary" role="status">
            {page.total === 0
              ? q
                ? "No artist with that name or place."
                : unknownOnly
                  ? "Every artist is on the map."
                  : "No artists yet. Scan the library first."
              : unknownOnly
                ? `${artists(page.unknown)} not on the map`
                : `${artists(page.total)}, ${page.unknown.toLocaleString()} not on the map`}
          </p>
          {page.items.length > 0 && (
            <ul className="admin-tiles" role="list" aria-label="Artists">
              {page.items.map((a) => (
                <li key={a.artistId} className="admin-tile">
                  <div className="admin-tile__text">
                    <p>{a.artist}</p>
                    <p className="ta-secondary">
                      {a.trackCount.toLocaleString()} {a.trackCount === 1 ? "track" : "tracks"} ·{" "}
                      {a.origin?.label ?? "Not on the map"}
                    </p>
                  </div>
                  <div className="admin-tile__actions">
                    <Button
                      size="sm"
                      variant={a.origin ? "ghost" : "glass"}
                      aria-label={`${a.origin ? "Review" : "Place"} ${a.artist}`}
                      onClick={() => setOpen(a)}
                    >
                      {a.origin ? "Review" : "Place"}
                    </Button>
                  </div>
                </li>
              ))}
            </ul>
          )}
          {page.items.length < page.total && (
            <Button variant="ghost" onClick={() => void load(q, unknownOnly, page)}>
              Show more artists
            </Button>
          )}
        </>
      )}
      <Dialog
        open={open !== null}
        onClose={() => setOpen(null)}
        title={open?.artist ?? ""}
        className="ta-dialog--wide admin-dialog"
      >
        {open && (
          <Review
            key={open.artistId}
            point={open}
            onSaved={() => {
              setOpen(null);
              void load(q, unknownOnly);
            }}
          />
        )}
      </Dialog>
    </Glass>
  );
}
