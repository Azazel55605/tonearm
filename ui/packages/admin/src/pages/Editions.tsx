import { Layers } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import {
  Button,
  Checkbox,
  Dialog,
  EditionComparison,
  EmptyState,
  Glass,
  TextField,
  editionFormat,
  type EditionAlbum,
  type EditionGroup,
  type EditionIndex,
  type EditionSuggestion,
} from "@tonearm/design";
import { api, artworkUrl, errorMessage, type Album, type AlbumDetail } from "../api";

const PAGE = 20;
/** The server compares this many at once. */
const COMPARED = 12;
const NAME_LENGTH = 200;

const reasons: Record<EditionSuggestion["reason"], string> = {
  releaseGroup: "Same release group on MusicBrainz",
  artistTitle: "Same artist and title",
};

interface Member {
  id: number;
  title: string;
  /** Year and format, to tell editions with one title apart. */
  note: string;
}
interface Draft {
  id?: number;
  name: string;
  members: Member[];
  preferred: number | null;
}

const memberOf = (a: EditionAlbum): Member => ({
  id: a.id,
  title: a.title,
  note: [a.artist, a.year, editionFormat(a)].filter(Boolean).join(" · "),
});

/** Album details for any number of IDs, in the server's batches. */
async function details(ids: number[]): Promise<EditionAlbum[]> {
  const found = new Map<number, EditionAlbum>();
  for (let at = 0; at < ids.length; at += COMPARED) {
    const batch = ids.slice(at, at + COMPARED);
    // One left over still needs a partner to compare with.
    if (batch.length === 1 && ids[0] !== undefined && ids.length > 1) batch.unshift(ids[0]);
    for (const a of (await api.compareEditions(batch)).albums) found.set(a.id, a);
  }
  return ids.flatMap((id) => found.get(id) ?? []);
}

/** A comparison needs two albums, so one on its own is read as an album. */
async function membersOf(ids: number[]): Promise<Member[]> {
  const [only] = ids;
  if (ids.length > 1 || only === undefined) return (await details(ids)).map(memberOf);
  const a = await api.album(only);
  return [
    {
      id: a.id,
      title: a.title,
      note: [a.artist.name, a.year, a.format?.codec].filter(Boolean).join(" · "),
    },
  ];
}

/** The dialogs for comparing and grouping, shared by the album page and the overview. */
function useEditionDialogs(onSaved: () => void) {
  const [comparing, setComparing] = useState<{ ids: number[]; preferred?: number } | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [error, setError] = useState<string | null>(null);
  const edit = (ids: number[], group?: EditionGroup) => {
    setError(null);
    membersOf(ids).then(
      (members) =>
        setDraft({
          ...(group && { id: group.id }),
          name: group?.name ?? members[0]?.title ?? "",
          members,
          preferred: group?.preferredAlbumId ?? null,
        }),
      (e: unknown) => setError(errorMessage(e)),
    );
  };
  const dialogs = (
    <>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      <Dialog
        open={comparing !== null}
        onClose={() => setComparing(null)}
        title="Compare editions"
        className="ta-dialog--wide"
      >
        {comparing && <Comparison key={comparing.ids.join()} {...comparing} />}
      </Dialog>
      <Dialog
        open={draft !== null}
        onClose={() => setDraft(null)}
        title={draft?.id === undefined ? "Group editions" : "Edit edition group"}
      >
        {draft && (
          <GroupEditor
            key={`${draft.id}/${draft.members.map((m) => m.id).join()}`}
            initial={draft}
            onSaved={() => {
              setDraft(null);
              onSaved();
            }}
          />
        )}
      </Dialog>
    </>
  );
  const compare = (ids: number[], preferred?: number) =>
    setComparing({ ids, ...(preferred !== undefined && { preferred }) });
  return { dialogs, compare, edit };
}

function Comparison({ ids, preferred }: { ids: number[]; preferred?: number }) {
  const [albums, setAlbums] = useState<EditionAlbum[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [chosen, setChosen] = useState(() => ids.slice(0, COMPARED));
  useEffect(() => {
    let live = true;
    if (chosen.length < 2) return;
    api.compareEditions(chosen).then(
      (r) => {
        if (!live) return;
        setAlbums(r.albums);
        setError(null);
      },
      (e: unknown) => live && setError(errorMessage(e)),
    );
    return () => {
      live = false;
    };
  }, [chosen]);
  if (error)
    return (
      <p className="admin-error" role="alert">
        {error}
      </p>
    );
  if (!albums) return <p role="status">Loading…</p>;
  return (
    <>
      {ids.length > COMPARED && (
        <p className="ta-secondary">
          Showing {chosen.length} of {ids.length} editions.{" "}
          <button
            type="button"
            className="admin-link"
            onClick={() => {
              const next = ids.indexOf(chosen.at(-1) ?? 0) + 1;
              const rest = ids.slice(next, next + COMPARED);
              setChosen(rest.length > 1 ? rest : ids.slice(0, COMPARED));
            }}
          >
            Show others
          </button>
        </p>
      )}
      <EditionComparison
        albums={albums}
        preferredId={preferred}
        artUrl={(id) => artworkUrl(id, 192)}
      />
    </>
  );
}

function GroupEditor({ initial, onSaved }: { initial: Draft; onSaved: () => void }) {
  const [name, setName] = useState(initial.name);
  const [members, setMembers] = useState(initial.members);
  const [preferred, setPreferred] = useState(initial.preferred);
  const [typed, setTyped] = useState("");
  const [found, setFound] = useState<Album[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { id } = initial;
  const run = async (action: () => Promise<unknown>, done?: () => void) => {
    setBusy(true);
    setError(null);
    try {
      await action();
      done?.();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const has = (album: number) => members.some((m) => m.id === album);
  const valid =
    name.trim() !== "" &&
    members.length >= 2 &&
    members.length <= 100 &&
    preferred !== null &&
    has(preferred);
  return (
    <div className="admin-stack">
      <TextField
        label="Group name"
        value={name}
        maxLength={NAME_LENGTH}
        onChange={(e) => setName(e.target.value)}
      />
      <fieldset className="admin-members">
        <legend className="ta-field__label">Preferred edition</legend>
        {members.map((m) => (
          <div key={m.id}>
            <label>
              <input
                type="radio"
                name="preferred"
                checked={preferred === m.id}
                onChange={() => setPreferred(m.id)}
              />
              <span>
                {m.title}
                <br />
                <span className="ta-secondary">{m.note}</span>
              </span>
            </label>
            <Button
              size="sm"
              variant="ghost"
              aria-label={`Remove ${m.title}, ${m.note}`}
              onClick={() => setMembers(members.filter((x) => x.id !== m.id))}
            >
              Remove
            </Button>
          </div>
        ))}
      </fieldset>
      <p className="ta-secondary">
        Apps mark the preferred edition. The others stay in the library.
      </p>
      <form
        className="admin-inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          const q = typed.trim();
          if (q) void run(async () => setFound((await api.castSearch(q)).albums ?? []));
        }}
      >
        <TextField
          label="Add another album"
          type="search"
          value={typed}
          onChange={(e) => setTyped(e.target.value)}
        />
        <Button type="submit" disabled={busy || !typed.trim()}>
          Search
        </Button>
      </form>
      {found && found.filter((a) => !has(a.id)).length === 0 && (
        <p className="ta-secondary">No other albums found.</p>
      )}
      {found && (
        <ul className="admin-changes" role="list" aria-label="Albums found">
          {found
            .filter((a) => !has(a.id))
            .map((a) => {
              const note = [a.artist.name, a.year, `${a.trackCount} tracks`]
                .filter(Boolean)
                .join(" · ");
              return (
                <li key={a.id} className="admin-snapshot">
                  <span>{a.title}</span>
                  <span className="ta-secondary">{note}</span>
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={`Add ${a.title}, ${note}`}
                    onClick={() => setMembers([...members, { id: a.id, title: a.title, note }])}
                  >
                    Add
                  </Button>
                </li>
              );
            })}
        </ul>
      )}
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      <div className="admin-row admin-row--start">
        <Button
          variant="primary"
          disabled={busy || !valid}
          onClick={() =>
            preferred !== null &&
            void run(
              () =>
                api.saveEditions({
                  ...(id !== undefined && { id }),
                  name: name.trim(),
                  albumIds: members.map((m) => m.id),
                  preferredAlbumId: preferred,
                }),
              onSaved,
            )
          }
        >
          Save group
        </Button>
        {id !== undefined && (
          <Button
            variant="ghost"
            disabled={busy}
            onClick={() => void run(() => api.deleteEditions(id), onSaved)}
          >
            Ungroup
          </Button>
        )}
      </div>
      {!valid && (
        <p className="ta-secondary">Choose at least two albums and which one is preferred.</p>
      )}
    </div>
  );
}

/** Edition groups and suggestions across the library. */
export function Editions({ onOpenAlbum }: { onOpenAlbum: (id: number) => void }) {
  const [index, setIndex] = useState<EditionIndex | null>(null);
  const [more, setMore] = useState({ groups: false, suggestions: false });
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(async (part?: "groups" | "suggestions", offset = 0) => {
    try {
      const next = await api.editions({ offset, limit: PAGE });
      // Each list has its own pages, and one answer has a page of both.
      setIndex((old) => (part && old ? { ...old, [part]: [...old[part], ...next[part]] } : next));
      setMore((old) => ({
        groups: part === "suggestions" ? old.groups : next.groups.length === PAGE,
        suggestions: part === "groups" ? old.suggestions : next.suggestions.length === PAGE,
      }));
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
    }
  }, []);
  useEffect(() => {
    const first = setTimeout(() => void load(), 0);
    return () => clearTimeout(first);
  }, [load]);
  const { dialogs, compare, edit } = useEditionDialogs(() => void load());
  const showMore = (part: "groups" | "suggestions") => (
    <div className="admin-row admin-row--start">
      <Button variant="ghost" onClick={() => void load(part, index?.[part].length)}>
        Show more
      </Button>
    </div>
  );
  return (
    <div className="admin-stack">
      <p className="ta-secondary">
        Group the releases of one album so apps can offer them side by side. Grouping only changes
        the catalog.
      </p>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {dialogs}
      {!index && !error && <p role="status">Loading…</p>}
      {index && !index.groups.length && !index.suggestions.length && (
        <EmptyState
          icon={<Layers size={22} />}
          title="No editions yet"
          body="Albums with the same artist and title, or in the same release group, are suggested here."
        />
      )}
      {index && index.groups.length > 0 && (
        <Glass as="section" className="admin-panel" aria-labelledby="edition-groups">
          <h2 id="edition-groups" className="ta-title">
            Groups
          </h2>
          <ul className="admin-changes" role="list">
            {index.groups.map((g) => (
              <li key={g.id} className="admin-snapshot">
                <strong>{g.name}</strong>
                <span className="ta-secondary">{g.albumIds.length} editions</span>
                <span className="admin-row">
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={`Compare editions of ${g.name}`}
                    onClick={() => compare(g.albumIds, g.preferredAlbumId)}
                  >
                    Compare
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={`Edit the group ${g.name}`}
                    onClick={() => edit(g.albumIds, g)}
                  >
                    Edit
                  </Button>
                </span>
              </li>
            ))}
          </ul>
          {more.groups && showMore("groups")}
        </Glass>
      )}
      {index && index.suggestions.length > 0 && (
        <Glass as="section" className="admin-panel" aria-labelledby="edition-suggestions">
          <h2 id="edition-suggestions" className="ta-title">
            Suggestions
          </h2>
          <ul className="admin-changes" role="list">
            {index.suggestions.map((s) => (
              <Suggestion
                key={s.albumIds.join()}
                suggestion={s}
                onOpenAlbum={onOpenAlbum}
                onCompare={() => compare(s.albumIds)}
                onGroup={() => edit(s.albumIds)}
              />
            ))}
          </ul>
          {more.suggestions && showMore("suggestions")}
        </Glass>
      )}
    </div>
  );
}

function Suggestion({
  suggestion,
  onOpenAlbum,
  onCompare,
  onGroup,
}: {
  suggestion: EditionSuggestion;
  onOpenAlbum: (id: number) => void;
  onCompare: () => void;
  onGroup: () => void;
}) {
  const [albums, setAlbums] = useState<EditionAlbum[] | null>(null);
  const ids = suggestion.albumIds.join();
  useEffect(() => {
    let live = true;
    details(ids.split(",").map(Number)).then(
      (a) => live && setAlbums(a),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [ids]);
  const title = albums?.[0]?.title ?? "this pair";
  return (
    <li>
      {albums?.map((a) => (
        <button key={a.id} type="button" className="admin-link" onClick={() => onOpenAlbum(a.id)}>
          {a.title} ({memberOf(a).note})
        </button>
      ))}
      <span className="ta-secondary">{reasons[suggestion.reason]}</span>
      <span className="admin-row admin-row--start">
        <Button size="sm" variant="ghost" aria-label={`Compare ${title}`} onClick={onCompare}>
          Compare
        </Button>
        <Button size="sm" variant="ghost" aria-label={`Group ${title}`} onClick={onGroup}>
          Group as editions…
        </Button>
      </span>
    </li>
  );
}

/** One album's editions: compare, group, and separate tracks that share an album by mistake. */
export function AlbumEditions({
  album,
  onChanged,
  onOpenAlbum,
  onGone,
}: {
  album: AlbumDetail;
  onChanged: () => void;
  onOpenAlbum: (id: number) => void;
  /** The album was merged back into its original. */
  onGone: () => void;
}) {
  const [index, setIndex] = useState<EditionIndex | null>(null);
  const [albums, setAlbums] = useState<EditionAlbum[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [splitting, setSplitting] = useState(false);
  const [split, setSplit] = useState<number | null>(null);
  const { id } = album;
  const load = useCallback(async () => {
    try {
      const next = await api.editions({ album: id });
      const ids = [
        ...new Set([
          id,
          ...next.groups.flatMap((g) => g.albumIds),
          ...next.suggestions.flatMap((s) => s.albumIds),
        ]),
      ];
      const found = ids.length > 1 ? await details(ids) : [];
      setIndex(next);
      setAlbums(found);
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
    }
  }, [id]);
  useEffect(() => {
    const first = setTimeout(() => void load(), 0);
    return () => clearTimeout(first);
  }, [load]);
  const { dialogs, compare, edit } = useEditionDialogs(() => void load());
  const group = index?.groups[0];
  const suggested = albums.filter((a) => a.id !== id && !group?.albumIds.includes(a.id));
  const others = albums.filter((a) => a.id !== id);
  const manual = albums.find((a) => a.id === id)?.manual;
  return (
    <Glass as="section" className="admin-panel" aria-labelledby="album-editions">
      <h3 id="album-editions" className="ta-title">
        Editions
      </h3>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {dialogs}
      {group ? (
        <p>
          In the group “{group.name}” with {group.albumIds.length - 1} other
          {group.albumIds.length === 2 ? " edition" : " editions"}.
          {group.preferredAlbumId === id && " This is the preferred edition."}
        </p>
      ) : (
        index && <p className="ta-secondary">Not grouped with other editions.</p>
      )}
      {others.length > 0 && (
        <ul className="admin-changes" role="list">
          {others.map((a) => (
            <li key={a.id} className="admin-snapshot">
              <button type="button" className="admin-link" onClick={() => onOpenAlbum(a.id)}>
                {a.title}
              </button>
              <span className="ta-secondary">
                {memberOf(a).note}
                {a.id === group?.preferredAlbumId && " · Preferred"}
                {suggested.includes(a) && " · Suggested"}
              </span>
              <Button
                size="sm"
                variant="ghost"
                aria-label={`Compare with ${a.title}, ${memberOf(a).note}`}
                onClick={() => compare([id, a.id], group?.preferredAlbumId)}
              >
                Compare
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="admin-row admin-row--start">
        <Button
          onClick={() =>
            group ? edit(group.albumIds, group) : edit([id, ...suggested.map((a) => a.id)])
          }
          disabled={!index}
        >
          {group ? "Edit group" : "Group editions…"}
        </Button>
        {album.tracks.length > 1 && (
          <Button variant="ghost" onClick={() => setSplitting(true)}>
            Separate tracks…
          </Button>
        )}
        {manual && (
          <Button
            variant="ghost"
            onClick={() =>
              void api.undoSplit(id).then(onGone, (e: unknown) => setError(errorMessage(e)))
            }
          >
            Merge back into the original
          </Button>
        )}
      </div>
      {split !== null && (
        <p role="status">
          The tracks are now a separate release.{" "}
          <button type="button" className="admin-link" onClick={() => onOpenAlbum(split)}>
            Open it
          </button>
        </p>
      )}
      <Dialog
        open={splitting}
        onClose={() => setSplitting(false)}
        title="Separate tracks into another edition"
      >
        {splitting && (
          <Split
            album={album}
            onDone={(next) => {
              setSplitting(false);
              setSplit(next);
              onChanged();
              void load();
            }}
          />
        )}
      </Dialog>
    </Glass>
  );
}

function Split({ album, onDone }: { album: AlbumDetail; onDone: (albumId: number) => void }) {
  const [chosen, setChosen] = useState(() => new Set<number>());
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const all = chosen.size === album.tracks.length;
  return (
    <form
      className="admin-form"
      onSubmit={(e) => {
        e.preventDefault();
        setBusy(true);
        setError(null);
        api
          .splitAlbum(album.id, [...chosen])
          .then(
            (r) => onDone(r.albumId),
            (err: unknown) => setError(errorMessage(err)),
          )
          .finally(() => setBusy(false));
      }}
    >
      <p>
        For two editions that were scanned as one album because their tags have no release ID.
        Choose the tracks that belong to the other edition. Your files don&apos;t change.
      </p>
      <div className="admin-split">
        {album.tracks.map((t) => (
          <Checkbox
            key={t.id}
            label={`${t.discNumber && t.discNumber > 1 ? `${t.discNumber}-` : ""}${t.trackNumber ?? "–"} ${t.title}`}
            hint={<span className="admin-path">{t.path ?? t.fileName}</span>}
            checked={chosen.has(t.id)}
            onChange={(e) => {
              const next = new Set(chosen);
              if (e.target.checked) next.add(t.id);
              else next.delete(t.id);
              setChosen(next);
            }}
          />
        ))}
      </div>
      {all && <p>Leave at least one track on this album.</p>}
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      <div className="admin-row admin-row--start">
        <Button type="submit" variant="primary" disabled={busy || !chosen.size || all}>
          Separate {chosen.size || ""} {chosen.size === 1 ? "track" : "tracks"}
        </Button>
      </div>
    </form>
  );
}
