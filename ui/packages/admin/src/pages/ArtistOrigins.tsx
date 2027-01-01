import { useCallback, useEffect, useRef, useState } from "react";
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
import { api, errorMessage } from "../api";
import { Candidate } from "./Candidate";

const PAGE = 50;

const placeText = (p: PlaceHit) =>
  [p.name, p.admin1 !== p.name && p.admin1, p.country].filter(Boolean).join(", ");

/** One artist's place. Lookups run only when asked, and nothing is saved until Save place. */
function Review({ point, onSaved }: { point: ArtistPoint; onSaved: () => void }) {
  const { artistId, artist, origin } = point;
  const [draft, setDraft] = useState(() => originDraft(origin));
  const [preview, setPreview] = useState<OriginPreview | null>(null);
  const [place, setPlace] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const look = (more: Pick<OriginLookup, "musicBrainzId" | "place"> = {}) =>
    void run(async () => setPreview(await api.lookupOrigin({ artistId, online: true, ...more })));
  const save = (next: OriginPin | null) =>
    void run(async () => {
      await api.setOrigin({ artistId, artist, origin: next });
      onSaved();
    });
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
        Sends the artist’s name or tagged ID to MusicBrainz, and the place they began in to
        Open-Meteo. MusicBrainz must be on under Online metadata.
      </p>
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
          onChange={(e) => setPlace(e.target.value)}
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
                onClick={() =>
                  setDraft((d) => ({
                    label: placeText(p),
                    latitude: String(p.latitude),
                    longitude: String(p.longitude),
                    // A place search finds coordinates; it doesn't say where an artist is from.
                    source: preview.selected ? preview.selected.sourceUrl : d.source,
                  }))
                }
              >
                Use this place
              </Button>
            </li>
          ))}
        </ul>
      )}
      {preview && !preview.places.length && (preview.selected || !preview.candidates.length) && (
        <p role="status">
          {preview.selected
            ? "MusicBrainz doesn’t say where they began. Find a place or enter one below."
            : "Nothing found. Find a place or enter one below."}
        </p>
      )}
      <OriginForm
        value={draft}
        onChange={setDraft}
        busy={busy}
        onSave={save}
        onReset={origin ? () => save(null) : undefined}
      >
        {error && (
          <p className="admin-error" role="alert">
            {error}
          </p>
        )}
      </OriginForm>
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
export function ArtistOrigins() {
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
        Say where artists come from to put them on the music map in Discover. Enter a place yourself
        or look one up. Nothing is looked up until you ask.
      </p>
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
