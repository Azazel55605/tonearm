/** Your tags: the sheet that sets them, the chips on details, and the pages under You. */
import { useState, type FormEvent, type ReactNode } from "react";
import { ChevronRight, Merge, Pencil, Play, Plus, Shuffle, Tag, Trash2 } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Button,
  Checkbox,
  Chip,
  ChipRow,
  Dialog,
  EmptyState,
  SelectField,
  TextField,
  TrackList,
} from "@tonearm/design";
import { albumById, artUrl, errorText, trackById, type Album, type Track } from "./bridge";
import { shuffled, useItemMenu } from "./ItemMenu";
import { useFavourites } from "./listening";
import { useDownloadMarks } from "./downloads";
import type { Label, PersonalTag, TagTarget } from "./personal";
import {
  NAME_MAX,
  useDetails,
  useKeyed,
  usePersonal,
  useProblem,
  type PersonalApi,
} from "./personalTools";
import { playlistCount, usePlaylists, type PlaylistScope, type PlaylistSummary } from "./playlists";
import { Head, Problem, trackRows } from "./screens";
import { NEEDS_SERVER } from "./sources";

const fold = (s: string) => s.trim().toLocaleLowerCase();
const targetKey = (scope: PlaylistScope, item: TagTarget) =>
  `tags/${scope}/${item.kind}/${item.id}`;

/** An item's tags and how to change them; shared by the sheet and the chips. */
function useItemTags(item: TagTarget, scope: PlaylistScope) {
  const tools = usePersonal();
  const api = tools?.api(scope) ?? null;
  const problem = useProblem();
  const tags = useKeyed(
    api ? targetKey(scope, item) : null,
    () => (api as PersonalApi).tags(item),
    tools?.version,
  );
  const assign = async (tag: Label, on: boolean) => {
    if (!api) return;
    tags.set((tags.data ?? []).map((t) => (t.id === tag.id ? { ...t, on } : t)));
    try {
      await api.tagItem(item, tag.id, on);
    } catch (e) {
      problem(on ? `Couldn't add ${tag.name}` : `Couldn't remove ${tag.name}`, e);
    }
    tools?.changed();
    tags.reload();
  };
  return { api, tools, assign, ...tags };
}

/** Picks an item's tags: search, tick, or make one from what was typed. */
export function TagSheet({
  item,
  scope,
  title,
  sheet,
  onClose,
}: {
  item: TagTarget;
  scope: PlaylistScope;
  title: string;
  /** Phone layout. */
  sheet: boolean;
  onClose: () => void;
}) {
  const { api, data, error, assign, loading } = useItemTags(item, scope);
  const [query, setQuery] = useState("");
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const name = query.trim();
  const on = data?.filter((t) => t.on) ?? [];
  const found = data?.filter((t) => fold(t.name).includes(fold(query))) ?? [];
  const exact = data?.find((t) => fold(t.name) === fold(query));
  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    if (!name || !api || !data || saving) return;
    setSaving(true);
    setFailed(null);
    try {
      await assign(exact ?? (await api.saveTag(name)), true);
      setQuery("");
    } catch (err) {
      setFailed(errorText(err));
    } finally {
      setSaving(false);
    }
  };
  return (
    <Dialog
      open
      onClose={onClose}
      variant={sheet ? "sheet" : "dialog"}
      swipeToClose={sheet}
      title="Tags"
      className="app-tag-sheet"
      actions={<Button onClick={onClose}>Done</Button>}
    >
      <div className="app-tag-sheet__body">
        <p className="ta-secondary">{title}</p>
        {!api && <Problem message={NEEDS_SERVER} />}
        {error && <Problem message={error} />}
        {on.length > 0 && (
          <ChipRow label="Tags on this item">
            {on.map((t) => (
              <Chip
                key={t.id}
                removeLabel={`Remove tag ${t.name}`}
                onRemove={() => void assign(t, false)}
              >
                {t.name}
              </Chip>
            ))}
          </ChipRow>
        )}
        <form onSubmit={(e) => void submit(e)}>
          <TextField
            label="Find or make a tag"
            value={query}
            maxLength={NAME_MAX}
            autoComplete="off"
            enterKeyHint="done"
            disabled={!api}
            error={failed}
            onChange={(e) => {
              setQuery(e.target.value);
              setFailed(null);
            }}
          />
        </form>
        {loading && (
          <p role="status" className="ta-secondary">
            Loading tags…
          </p>
        )}
        {name && data && !exact && (
          <Button icon={<Plus size={16} />} disabled={saving} onClick={() => void submit()}>
            Make tag “{name}”
          </Button>
        )}
        {data && (
          <ul className="app-tag-sheet__list" aria-label="Your tags">
            {found.map((t) => (
              <li key={t.id}>
                <Checkbox
                  label={t.name}
                  checked={t.on}
                  onChange={(e) => void assign(t, e.target.checked)}
                />
              </li>
            ))}
          </ul>
        )}
        {data?.length === 0 && !name && (
          <p className="ta-secondary">No tags yet. Type a name to make the first one.</p>
        )}
      </div>
    </Dialog>
  );
}

/** An item's tags as removable chips, with Add tag. Nothing while its library is away. */
export function ItemTags({
  item,
  scope,
  title,
}: {
  item: TagTarget;
  scope: PlaylistScope;
  title: string;
}) {
  const { api, tools, data, assign } = useItemTags(item, scope);
  if (!api || !data) return null;
  return (
    <ChipRow label="Tags" className="app-item-tags">
      {data
        .filter((t) => t.on)
        .map((t) => (
          <Chip
            key={t.id}
            removeLabel={`Remove tag ${t.name}`}
            onRemove={() => void assign(t, false)}
          >
            {t.name}
          </Chip>
        ))}
      <Chip dashed icon={<Plus size={14} />} onSelect={() => tools?.tag(item, scope, title)}>
        Add tag
      </Chip>
    </ChipRow>
  );
}

// You → Tags --------------------------------------------------------------------

/** One field for a name, for new tags and renaming. */
export function NameSheet({
  title,
  label = "Name",
  value = "",
  action,
  onSave,
  onClose,
}: {
  title: string;
  label?: string;
  value?: string;
  action: string;
  onSave: (name: string) => Promise<unknown>;
  onClose: () => void;
}) {
  const [name, setName] = useState(value);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) return setError("Enter a name.");
    setSaving(true);
    onSave(trimmed).then(onClose, (err: unknown) => {
      setSaving(false);
      setError(errorText(err));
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
          <Button variant="primary" type="submit" form="app-name-sheet" disabled={saving}>
            {action}
          </Button>
        </>
      }
    >
      <form id="app-name-sheet" className="app-playlist-form" onSubmit={submit}>
        <TextField
          label={label}
          value={name}
          autoFocus
          maxLength={NAME_MAX}
          error={error}
          onChange={(e) => {
            setName(e.target.value);
            setError(null);
          }}
        />
      </form>
    </Dialog>
  );
}

export function TagsScreen({
  scope,
  picker,
  onOpen,
}: {
  scope: PlaylistScope;
  picker?: ReactNode;
  onOpen: (tag: Label) => void;
}) {
  const tools = usePersonal();
  const api = tools?.api(scope) ?? null;
  const [making, setMaking] = useState(false);
  const { data, error } = useKeyed(
    api ? `tags/${scope}` : null,
    () => (api as PersonalApi).tags(),
    tools?.version,
  );
  return (
    <>
      <div className="app-library-head app-you-head">
        <div className="app-library-head__title">
          <Head title="Tags" />
          {picker}
        </div>
        <div className="app-library-head__tools">
          <Button
            icon={<Plus size={16} />}
            disabled={!api}
            title={api ? undefined : NEEDS_SERVER}
            onClick={() => setMaking(true)}
          >
            New tag
          </Button>
        </div>
      </div>
      {!api && <p className="ta-secondary">Connect to the server to see its tags.</p>}
      {error && <Problem message={error} />}
      {data?.length === 0 && (
        <EmptyState
          icon={<Tag size={22} />}
          title="No tags yet"
          body="Choose Tags… in the menu of a track, album or playlist. Tags are private to you and never written to your files."
        />
      )}
      {data && data.length > 0 && (
        <ul className="app-tag-list" aria-label="Your tags">
          {data.map((t: PersonalTag) => (
            <li key={t.id}>
              <button
                type="button"
                className="app-tag-list__row"
                data-browse-link=""
                onClick={() => onOpen({ id: t.id, name: t.name })}
              >
                <Tag size={18} aria-hidden="true" />
                <span>{t.name}</span>
                <ChevronRight size={16} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
      {making && api && (
        <NameSheet
          title="New tag"
          action="Make tag"
          onClose={() => setMaking(false)}
          onSave={async (name) => {
            const made = await api.saveTag(name);
            tools?.changed();
            onOpen(made);
          }}
        />
      )}
    </>
  );
}

const PAGE = 50;

/** Everything with a tag, tagged albums and playlists included, for Play and Shuffle. */
async function taggedTracks(api: PersonalApi, tag: string) {
  const all: Track[] = [];
  for (let at: number | null = 0; at !== null && all.length < 5000;) {
    const page: Awaited<ReturnType<PersonalApi["search"]>> = await api.search(
      `tagId:${tag}`,
      at,
      100,
    );
    all.push(...page.items.map((h) => h.track));
    at = page.next;
  }
  if (!all.length) throw new Error("Nothing playable has this tag.");
  return all;
}

export function TagScreen({
  scope,
  tag: opened,
  currentId,
  onPlay,
  onQueue,
  onAlbum,
  onPlaylist,
  onGone,
}: {
  scope: PlaylistScope;
  tag: Label;
  currentId: number | null;
  onPlay: (tracks: Track[], start: number) => void;
  onQueue: (tracks: Track[], where: "next" | "end") => void;
  onAlbum: (album: Album) => void;
  onPlaylist: (playlist: PlaylistSummary) => void;
  /** Deleted, or merged into another tag. */
  onGone: () => void;
}) {
  const tools = usePersonal();
  const api = tools?.api(scope) ?? null;
  const problem = useProblem();
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const favourites = useFavourites();
  const [name, setName] = useState(opened.name);
  const [step, setStep] = useState<"rename" | "merge" | "delete" | null>(null);
  const [busy, setBusy] = useState(false);
  const [limit, setLimit] = useState(PAGE);
  const tagged = useKeyed(
    api ? `tagged/${scope}/${opened.id}` : null,
    () => (api as PersonalApi).tagged(opened.id),
    tools?.version,
  );
  const trackIds = tagged.data?.tracks ?? [];
  const albumIds = tagged.data?.albums ?? [];
  const tracks = useDetails(trackIds.slice(0, limit), trackById);
  const albums = useDetails(albumIds.slice(0, limit), albumById);
  const playlists = (usePlaylists(scope).list ?? []).filter((p) =>
    tagged.data?.playlists.includes(p.id),
  );
  const shownTracks = trackIds.slice(0, limit).flatMap((id) => tracks.get(id) ?? []);
  const shownAlbums = albumIds.slice(0, limit).flatMap((id) => albums.get(id) ?? []);
  const empty =
    tagged.data && !trackIds.length && !albumIds.length && !tagged.data.playlists.length;
  const play = (mix: boolean) => {
    if (!api) return;
    setBusy(true);
    taggedTracks(api, opened.id)
      .then((all) => onPlay(mix ? shuffled(all) : all, 0))
      .catch((e: unknown) => problem(`Couldn't play ${name}`, e))
      .finally(() => setBusy(false));
  };
  return (
    <>
      <Head label="Tag" title={name} />
      <div className="app-actions">
        <Button
          variant="primary"
          icon={<Play size={16} />}
          disabled={!api || busy || !!empty}
          onClick={() => play(false)}
        >
          Play
        </Button>
        <Button
          icon={<Shuffle size={16} />}
          disabled={!api || busy || !!empty}
          onClick={() => play(true)}
        >
          Shuffle
        </Button>
        <Button
          variant="ghost"
          icon={<Pencil size={16} />}
          disabled={!api}
          onClick={() => setStep("rename")}
        >
          Rename…
        </Button>
        <Button
          variant="ghost"
          icon={<Merge size={16} />}
          disabled={!api}
          onClick={() => setStep("merge")}
        >
          Merge…
        </Button>
        <Button
          variant="ghost"
          icon={<Trash2 size={16} />}
          disabled={!api}
          onClick={() => setStep("delete")}
        >
          Delete tag…
        </Button>
      </div>
      {!api && <p className="ta-secondary">Connect to the server to see what has this tag.</p>}
      {tagged.error && <Problem message={tagged.error} />}
      {tagged.loading && (
        <p role="status" className="ta-secondary">
          Loading…
        </p>
      )}
      {empty && (
        <EmptyState
          icon={<Tag size={22} />}
          title="Nothing has this tag"
          body="Choose Tags… in the menu of a track, album or playlist to add it."
        />
      )}
      {playlists.length > 0 && (
        <section className="app-section" aria-label="Playlists">
          <h2 className="ta-title">Playlists</h2>
          <AlbumGrid label="Tagged playlists">
            {playlists.map((p) => (
              <AlbumCard
                key={p.id}
                title={p.name}
                artist={playlistCount(p.trackCount)}
                artUrl={artUrl(p.artworkIds[0], 384)}
                onOpen={() => onPlaylist(p)}
              />
            ))}
          </AlbumGrid>
        </section>
      )}
      {shownAlbums.length > 0 && (
        <section className="app-section" aria-label="Albums">
          <h2 className="ta-title">Albums</h2>
          <AlbumGrid label="Tagged albums">
            {shownAlbums.map((a) => (
              <AlbumCard
                key={a.id}
                title={a.title}
                artist={a.artist.name}
                artUrl={artUrl(a.artwork?.id, 384)}
                onOpen={() => onAlbum(a)}
                onMenu={menu ? (at) => menu.open({ kind: "album", album: a }, at) : undefined}
              />
            ))}
          </AlbumGrid>
        </section>
      )}
      {shownTracks.length > 0 && (
        <section className="app-section" aria-label="Tracks">
          <h2 className="ta-title">Tracks</h2>
          <TrackList label="Tagged tracks">
            {trackRows(
              shownTracks,
              currentId,
              (i) => onPlay(shownTracks, i),
              (_, i) => i + 1,
              onQueue,
              false,
              menu,
              marks,
              favourites,
            )}
          </TrackList>
        </section>
      )}
      {Math.max(trackIds.length, albumIds.length) > limit && (
        <div className="app-more">
          <Button variant="ghost" onClick={() => setLimit(limit + PAGE)}>
            Show more
          </Button>
        </div>
      )}
      {step === "rename" && api && (
        <NameSheet
          title="Rename tag"
          value={name}
          action="Rename"
          onClose={() => setStep(null)}
          onSave={async (next) => {
            setName((await api.saveTag(next, opened.id)).name);
            tools?.changed();
          }}
        />
      )}
      {step === "merge" && api && (
        <MergeDialog
          api={api}
          scope={scope}
          from={{ id: opened.id, name }}
          onClose={() => setStep(null)}
          onMerged={() => {
            tools?.changed();
            onGone();
          }}
        />
      )}
      <Dialog
        open={step === "delete"}
        onClose={() => setStep(null)}
        title={`Delete ${name}?`}
        actions={
          <>
            <Button onClick={() => setStep(null)}>Keep tag</Button>
            <Button
              variant="primary"
              onClick={() => {
                setStep(null);
                api?.deleteTag(opened.id).then(
                  () => {
                    tools?.changed();
                    onGone();
                  },
                  (e: unknown) => problem(`Couldn't delete ${name}`, e),
                );
              }}
            >
              Delete
            </Button>
          </>
        }
      >
        <p>It’s taken off everything that has it. The music stays in the library.</p>
      </Dialog>
    </>
  );
}

function MergeDialog({
  api,
  scope,
  from,
  onClose,
  onMerged,
}: {
  api: PersonalApi;
  scope: PlaylistScope;
  from: Label;
  onClose: () => void;
  onMerged: () => void;
}) {
  const { data, error } = useKeyed(`tags/${scope}`, () => api.tags());
  const [into, setInto] = useState("");
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const others = data?.filter((t) => t.id !== from.id) ?? [];
  return (
    <Dialog
      open
      onClose={onClose}
      title={`Merge ${from.name}`}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            disabled={!into || busy}
            onClick={() => {
              setBusy(true);
              api.mergeTags(from.id, into).then(onMerged, (e: unknown) => {
                setBusy(false);
                setFailed(errorText(e));
              });
            }}
          >
            Merge
          </Button>
        </>
      }
    >
      <div className="app-playlist-form">
        <p>
          Everything tagged {from.name} gets the other tag instead. Smart playlists that use{" "}
          {from.name} follow along.
        </p>
        {data && !others.length ? (
          <p className="ta-secondary">There’s no other tag to merge into.</p>
        ) : (
          <SelectField
            label="Merge into"
            value={into}
            disabled={!data}
            options={[
              { value: "", label: "Choose a tag" },
              ...others.map((t) => ({ value: t.id, label: t.name })),
            ]}
            onChange={(e) => setInto(e.target.value)}
          />
        )}
        {(error ?? failed) && <Problem message={error ?? failed ?? ""} />}
      </div>
    </Dialog>
  );
}
