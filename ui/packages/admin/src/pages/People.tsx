import { useCallback, useEffect, useRef, useState } from "react";
import {
  Button,
  Checkbox,
  Dialog,
  Glass,
  TextField,
  type ArtistReference,
  type CreditedPerson,
} from "@tonearm/design";
import { api, errorMessage, type PeoplePage, type PersonDecision, type PersonMatch } from "../api";

const PAGE = 50;

const labels: Record<CreditedPerson["status"], string> = {
  local: "From tags",
  tagged: "Matched by tagged ID",
  selected: "Confirmed",
  review: "Needs review",
  ignored: "Tags only",
  missing: "No match found",
};
const explained: Record<CreditedPerson["status"], string> = {
  local: "Nothing was looked up yet. Listeners see the name and recordings from your files.",
  tagged: "Matched using the artist ID in your files. Listeners see this profile.",
  selected: "You confirmed this profile. Listeners see it.",
  review: "Choose the right person. Listeners don’t see a profile until you do.",
  ignored: "Listeners see only the name and recordings from your files.",
  missing: "MusicBrainz has no artist with this name. You can enter an ID below.",
};

const about = (a: ArtistReference) =>
  [
    a.disambiguation,
    a.type,
    a.area ?? a.country,
    a.begin && (a.end ? `${a.begin}–${a.end}` : `since ${a.begin}`),
  ]
    .filter(Boolean)
    .join(" · ");

const uuid = /[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}/i;

function Candidate({
  artist: a,
  busy,
  onUse,
}: {
  artist: ArtistReference;
  busy: boolean;
  onUse?: () => void;
}) {
  return (
    <li className="admin-person">
      <div>
        <p>{a.name}</p>
        {about(a) && <p className="ta-secondary">{about(a)}</p>}
        <a href={a.sourceUrl} target="_blank" rel="noreferrer">
          View {a.name} on MusicBrainz
        </a>
      </div>
      {onUse && (
        <Button
          size="sm"
          disabled={busy}
          aria-label={`Use this person: ${[a.name, about(a)].filter(Boolean).join(", ")}`}
          onClick={onUse}
        >
          Use this person
        </Button>
      )}
    </li>
  );
}

/** One person's match. Every decision is shared by all listeners and never changes a file. */
function Review({ id, onChanged }: { id: string; onChanged: () => void }) {
  const [match, setMatch] = useState<PersonMatch | null>(null);
  const [typed, setTyped] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    api.personMatch(id).then(
      (m) => live && setMatch(m),
      (e: unknown) => live && setError(errorMessage(e)),
    );
    return () => {
      live = false;
    };
  }, [id]);
  const decide = async (decision: PersonDecision) => {
    setBusy(true);
    setError(null);
    try {
      setMatch(await api.setPersonMatch(id, decision));
      setTyped("");
      onChanged();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const problem = error && (
    <p className="admin-error" role="alert">
      {error}
    </p>
  );
  if (!match) return problem || <p role="status">Loading…</p>;
  const artistId = uuid.exec(typed)?.[0]?.toLowerCase();
  const { status, enabled, profile, candidates } = match;
  return (
    <div className="admin-stack">
      <p>
        <strong>{labels[status]}.</strong> <span>{explained[status]}</span>
      </p>
      {profile && (
        <ul className="admin-people" role="list" aria-label="Profile in use">
          <Candidate artist={profile} busy={busy} />
        </ul>
      )}
      {candidates.length > 0 && (
        <ul className="admin-people" role="list" aria-label="Possible matches">
          {candidates.map((c) => (
            <Candidate
              key={c.id}
              artist={c}
              busy={busy || !enabled}
              onUse={() => void decide({ action: "select", artistId: c.id })}
            />
          ))}
        </ul>
      )}
      {!enabled && (
        <p className="ta-secondary">
          Turn on MusicBrainz under Online metadata to look up or confirm people.
        </p>
      )}
      {problem}
      <div className="admin-row admin-row--start">
        <Button disabled={busy || !enabled} onClick={() => void decide({ action: "lookup" })}>
          {match.musicBrainzId ? "Look up the tagged ID" : "Search MusicBrainz"}
        </Button>
        {status !== "ignored" && (
          <Button variant="ghost" disabled={busy} onClick={() => void decide({ action: "ignore" })}>
            Use tags only
          </Button>
        )}
        {status !== "local" && (
          <Button variant="ghost" disabled={busy} onClick={() => void decide({ action: "reset" })}>
            Remove the decision
          </Button>
        )}
      </div>
      <p className="ta-secondary">
        {match.musicBrainzId
          ? "Looking up sends the artist ID from your files to MusicBrainz."
          : `Searching sends the name “${match.name}” to MusicBrainz and replaces an earlier decision.`}
      </p>
      <form
        className="admin-inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (artistId) void decide({ action: "select", artistId });
        }}
      >
        <TextField
          label="MusicBrainz artist ID or link"
          value={typed}
          disabled={busy || !enabled}
          error={typed.trim() && !artistId ? "Enter a full artist ID or link." : undefined}
          onChange={(e) => setTyped(e.target.value)}
        />
        <Button type="submit" disabled={busy || !enabled || !artistId}>
          Use this ID
        </Button>
      </form>
      <p className="ta-secondary">
        Untagged names with the same spelling share one entry. If it mixes several people, correct
        the tags in your files first.
      </p>
    </div>
  );
}

/** Credited people: search them, and confirm who they are. */
export function People() {
  const [typed, setTyped] = useState("");
  const [q, setQ] = useState("");
  const [review, setReview] = useState(false);
  const [page, setPage] = useState<PeoplePage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<{ id: string; name: string } | null>(null);
  const run = useRef(0);
  const load = useCallback(async (q: string, review: boolean, before?: PeoplePage) => {
    const mine = ++run.current;
    try {
      const next = await api.people({
        q,
        review,
        offset: before?.items.length ?? 0,
        limit: PAGE,
      });
      if (run.current !== mine) return;
      const known = new Set(before?.items.map((p) => p.id));
      setPage({
        ...next,
        items: [...(before?.items ?? []), ...next.items.filter((p) => !known.has(p.id))],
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
    void load(q, review);
    const runs = run;
    return () => {
      runs.current++;
    };
  }, [load, q, review]);
  return (
    <Glass as="section" className="admin-panel" aria-labelledby="people-title">
      <h2 className="ta-title" id="people-title">
        People
      </h2>
      <p className="ta-secondary">
        Everyone credited in your files. Confirm who someone is to show listeners their profile from
        MusicBrainz. Names are only sent when you look one up.
      </p>
      <div className="admin-people__filters">
        <TextField
          label="Search people"
          type="search"
          value={typed}
          maxLength={200}
          onChange={(e) => setTyped(e.target.value)}
        />
        <Checkbox
          label="Needs review"
          checked={review}
          onChange={(e) => setReview(e.target.checked)}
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
                ? "No one with that name."
                : review
                  ? "Nobody needs a review."
                  : "No credits yet. Scan the library to read them from your files."
              : `${page.total.toLocaleString()} ${page.total === 1 ? "person" : "people"}`}
          </p>
          {page.items.length > 0 && (
            <ul className="admin-tiles" role="list" aria-label="People">
              {page.items.map((p) => (
                <li key={p.id} className="admin-tile">
                  <div className="admin-tile__text">
                    <p>{p.name}</p>
                    <p className="ta-secondary">
                      {p.trackCount.toLocaleString()} {p.trackCount === 1 ? "track" : "tracks"} ·{" "}
                      {labels[p.status]}
                    </p>
                  </div>
                  <div className="admin-tile__actions">
                    <Button
                      size="sm"
                      variant={p.status === "review" ? "glass" : "ghost"}
                      aria-label={`Review ${p.name}`}
                      onClick={() => setOpen({ id: p.id, name: p.name })}
                    >
                      Review
                    </Button>
                  </div>
                </li>
              ))}
            </ul>
          )}
          {page.items.length < page.total && (
            <Button variant="ghost" onClick={() => void load(q, review, page)}>
              Show more people
            </Button>
          )}
        </>
      )}
      <Dialog
        open={open !== null}
        onClose={() => setOpen(null)}
        title={open?.name ?? ""}
        className="ta-dialog--wide admin-dialog"
      >
        {open && <Review key={open.id} id={open.id} onChanged={() => void load(q, review)} />}
      </Dialog>
    </Glass>
  );
}
