import { useEffect, useEffectEvent, useState, type FormEvent } from "react";
import { ListMusic, Play, Plus, UserPlus, X } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  ArtMosaic,
  Button,
  Dialog,
  EmptyState,
  IconButton,
  MenuButton,
  ReorderableList,
  SelectField,
  TextField,
  moveItem,
  type ReorderableItem,
} from "@tonearm/design";
import type { Member, Playlist, PlaylistSummary } from "../client";
import { useApp, useCompact, type AppApi, type PlaylistStep } from "./app";
import { errorText, forgetPlaylist, isStatus, playlistKey, savePlaylist, useData } from "./data";
import { BackButton, Head, Loading, Problem } from "./parts";
import { canEdit, count, length, sharedText } from "./text";

const CHANGED =
  "Someone else changed this playlist, so it was loaded again. Check it and try again.";

/** Makes one change to a playlist. If another controller got there first, loads theirs instead. */
async function change(app: AppApi, id: string, edit: () => Promise<Playlist>) {
  try {
    const next = await edit();
    savePlaylist(app.cache, next);
    return next;
  } catch (e) {
    if (!isStatus(e, 409)) throw e;
    await app.cache.load(playlistKey(id), () => app.player.api.playlists.get(id), true);
    await app.cache.load("playlists", app.player.api.playlists.list, true);
    throw new Error(CHANGED, { cause: e });
  }
}

function Cover({
  playlist,
  size,
  className,
}: {
  playlist: PlaylistSummary;
  size: number;
  className: string;
}) {
  const { player } = useApp();
  return (
    <ArtMosaic
      urls={playlist.artworkIds.map((id) => player.api.art(id, size))}
      seed={`Playlist ${playlist.name}`}
      className={className}
    />
  );
}

const usePlaylists = () => {
  const { player } = useApp();
  return useData("playlists", player.api.playlists.list);
};

export function Playlists() {
  const { nav, openMenu, playlist: step } = useApp();
  const { data, error, reload } = usePlaylists();
  const create = (
    <Button icon={<Plus size={16} />} onClick={() => step({ kind: "create", ids: [] })}>
      New playlist
    </Button>
  );
  return (
    <>
      <Head title="Playlists" tools={create}>
        {data && data.length > 0 && (
          <p className="ta-secondary">{count(data.length, "playlist")}</p>
        )}
      </Head>
      {error && <Problem message={error} onRetry={reload} />}
      {!data && !error && <Loading shape="covers">Loading playlists…</Loading>}
      {data?.length === 0 && (
        <EmptyState
          icon={<ListMusic size={24} />}
          title="No playlists yet"
          body="Make one here, or choose Add to playlist on any track or album."
        />
      )}
      {data && data.length > 0 && (
        <AlbumGrid label="Playlists">
          {data.map((p) => (
            <AlbumCard
              key={p.id}
              title={p.name}
              artist={[count(p.trackCount, "track"), sharedText(p) || length(p.durationMs)].join(
                " · ",
              )}
              art={<Cover playlist={p} size={512} className="ta-album-card__art" />}
              onOpen={() => nav.go({ page: "playlist", id: p.id })}
              onMenu={(at) => openMenu({ kind: "playlist", playlist: p }, at)}
            />
          ))}
        </AlbumGrid>
      )}
    </>
  );
}

export function PlaylistPage({ id }: { id: string }) {
  const app = useApp();
  const { player, play, enqueue, openMenu, notify } = app;
  const {
    data: p,
    error,
    gone,
    reload,
  } = useData(playlistKey(id), () => player.api.playlists.get(id));
  const [busy, setBusy] = useState(false);
  // The new order while the server saves it.
  const [order, setOrder] = useState<Playlist["entries"] | null>(null);

  const run = (what: string, edit: (now: Playlist) => Promise<Playlist>) => {
    if (!p || busy) return;
    setBusy(true);
    change(app, id, () => edit(p))
      .catch((e: unknown) => notify(`${what}: ${errorText(e)}`, "problem"))
      .finally(() => {
        setBusy(false);
        setOrder(null);
      });
  };

  if (gone)
    return (
      <>
        <BackButton />
        <EmptyState
          icon={<ListMusic size={24} />}
          title="This playlist isn't available"
          body="It was deleted, or it's no longer shared with you."
        />
      </>
    );
  if (!p)
    return (
      <>
        <BackButton />
        {error ? (
          <Problem message={error} onRetry={reload} />
        ) : (
          <Loading shape="rows">Opening playlist…</Loading>
        )}
      </>
    );

  const entries = order ?? p.entries;
  const playable = entries.flatMap((e) => e.track ?? []);
  const editable = canEdit(p);
  const playEntry = (entryId: string) => {
    // Unavailable tracks aren't queued, so the place in the queue leaves them out too.
    const rows = entries.filter((e) => e.track);
    const index = rows.findIndex((e) => e.entryId === entryId);
    if (index >= 0) play(playable, index);
  };
  const remove = (entryId: string) =>
    run("Couldn't remove the track", (now) => player.api.playlists.remove(now, [entryId]));
  const items = entries.map((e): ReorderableItem => {
    const t = e.track;
    if (!t)
      return {
        id: e.entryId,
        title: "Unavailable track",
        artist: "No longer in the library",
        durationSec: 0,
        unplayable: true,
      };
    return {
      id: e.entryId,
      title: t.title,
      artist: t.artist.name,
      album: t.album.name,
      artUrl: player.api.art(t.artworkId, 96),
      durationSec: t.durationMs / 1000,
      trailing: (
        <MenuButton
          label={`More for ${t.title}`}
          onMenu={(at) =>
            openMenu(
              {
                kind: "track",
                track: t,
                play: () => playEntry(e.entryId),
                ...(editable && { remove: () => remove(e.entryId) }),
              },
              at,
            )
          }
        />
      ),
    };
  });
  return (
    <>
      <BackButton />
      <header className="player-album">
        <Cover playlist={p} size={512} className="player-album__art" />
        <div className="player-album__text">
          <span className="ta-label">Playlist</span>
          <h1 className="ta-headline">{p.name}</h1>
          <p className="ta-secondary">
            {[
              count(p.trackCount, "track"),
              length(p.durationMs),
              sharedText(p),
              !editable && "View only",
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
          {p.description && <p className="player-description">{p.description}</p>}
          <div className="player-actions">
            <Button
              variant="primary"
              icon={<Play size={16} />}
              disabled={!playable.length}
              onClick={() => play(playable)}
            >
              Play playlist
            </Button>
            <Button
              variant="ghost"
              disabled={!playable.length}
              onClick={() => enqueue(playable, false, p.name)}
            >
              Add to queue
            </Button>
            <MenuButton
              label={`More for ${p.name}`}
              onMenu={(at) => openMenu({ kind: "playlist", playlist: p }, at)}
            />
          </div>
        </div>
      </header>
      {error && <Problem message={error} onRetry={reload} />}
      {entries.length === 0 ? (
        <p className="ta-secondary">
          Nothing here yet. Choose Add to playlist on any track or album.
        </p>
      ) : (
        // A disabled fieldset holds every row still while a change is saved.
        <fieldset className="player-lock" disabled={busy} aria-label={`Tracks in ${p.name}`}>
          <ReorderableList
            label={`Tracks in ${p.name}`}
            items={items}
            reorderable={editable}
            onPlay={playEntry}
            onMove={(from, to) => {
              const next = moveItem(entries, from, to);
              setOrder(next);
              run("Couldn't move the track", (now) =>
                player.api.playlists.reorder(
                  now,
                  next.map((e) => e.entryId),
                ),
              );
            }}
            onRemove={editable ? remove : undefined}
            removeLabel={(title) => `Remove ${title} from ${p.name}`}
          />
        </fieldset>
      )}
    </>
  );
}

// Dialogs ------------------------------------------------------------------------

export function PlaylistDialog({
  step,
  onStep,
}: {
  step: PlaylistStep;
  onStep: (next: PlaylistStep | null) => void;
}) {
  const close = () => onStep(null);
  switch (step.kind) {
    case "create":
      return <NameDialog ids={step.ids} editing={null} onClose={close} />;
    case "edit":
      return <NameDialog ids={[]} editing={step.playlist} onClose={close} />;
    case "add":
      return (
        <PickDialog
          ids={step.ids}
          onNew={() => onStep({ kind: "create", ids: step.ids })}
          onClose={close}
        />
      );
    case "share":
      return <ShareDialog playlist={step.playlist} onClose={close} />;
    case "delete":
    case "leave":
      return <EndDialog kind={step.kind} playlist={step.playlist} onClose={close} />;
  }
}

function NameDialog({
  ids,
  editing,
  onClose,
}: {
  ids: number[];
  editing: PlaylistSummary | null;
  onClose: () => void;
}) {
  const app = useApp();
  const { player, cache, nav, notify } = app;
  const [name, setName] = useState(editing?.name ?? "");
  const [description, setDescription] = useState(editing?.description ?? "");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const value = name.trim();
    if (!value) return setError("Give the playlist a name.");
    setSaving(true);
    setError(null);
    try {
      if (editing) {
        // Another change since this was opened has a newer version to build on.
        const now = cache.peek<Playlist>(playlistKey(editing.id)) ?? editing;
        await change(app, editing.id, () =>
          player.api.playlists.edit(now, { name: value, description: description.trim() }),
        );
      } else {
        const made = await player.api.playlists.create(value, description.trim(), ids);
        savePlaylist(cache, made);
        if (ids.length) notify(`Made ${made.name} with ${count(made.trackCount, "track")}`);
        else nav.go({ page: "playlist", id: made.id });
      }
      onClose();
    } catch (err) {
      setSaving(false);
      setError(errorText(err));
    }
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={editing ? "Edit playlist" : "New playlist"}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" type="submit" form="player-playlist" disabled={saving}>
            {editing
              ? "Save"
              : ids.length
                ? `Make playlist with ${count(ids.length, "track")}`
                : "Make playlist"}
          </Button>
        </>
      }
    >
      <form id="player-playlist" className="player-form" onSubmit={(e) => void submit(e)}>
        <TextField
          label="Name"
          value={name}
          autoFocus
          autoComplete="off"
          maxLength={200}
          error={error}
          onChange={(e) => {
            setName(e.target.value);
            setError(null);
          }}
        />
        <TextField
          label="Description"
          hint="Optional"
          value={description}
          autoComplete="off"
          maxLength={1000}
          onChange={(e) => setDescription(e.target.value)}
        />
      </form>
    </Dialog>
  );
}

function addedText(name: string, added: number, skipped: number) {
  if (!added) return `${skipped === 1 ? "It's" : "They're"} already in ${name}`;
  const already = skipped ? ` · ${count(skipped, "was", "were")} already there` : "";
  return `Added ${count(added, "track")} to ${name}${already}`;
}

function PickDialog({
  ids,
  onNew,
  onClose,
}: {
  ids: number[];
  onNew: () => void;
  onClose: () => void;
}) {
  const app = useApp();
  const compact = useCompact();
  const { data, error, reload } = usePlaylists();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const add = async (to: PlaylistSummary) => {
    setBusy(true);
    setProblem(null);
    try {
      let result = { added: 0, skipped: 0 };
      await change(app, to.id, async () => {
        const r = await app.player.api.playlists.add(to, ids);
        result = r;
        return r.playlist;
      });
      app.notify(addedText(to.name, result.added, result.skipped));
      onClose();
    } catch (e) {
      setBusy(false);
      setProblem(errorText(e));
    }
  };
  return (
    <Dialog
      open
      onClose={onClose}
      variant={compact ? "sheet" : "dialog"}
      swipeToClose={compact}
      title={ids.length === 1 ? "Add to playlist" : `Add ${count(ids.length, "track")} to playlist`}
    >
      {problem && <Problem message={problem} />}
      {error && <Problem message={error} onRetry={reload} />}
      <ul className="player-pick" aria-label="Playlists">
        <li>
          <button type="button" className="player-folder" disabled={busy} onClick={onNew}>
            <span className="player-folder__icon" aria-hidden="true">
              <Plus size={20} />
            </span>
            <span className="player-folder__text">New playlist…</span>
          </button>
        </li>
        {data?.filter(canEdit).map((p) => (
          <li key={p.id}>
            <button
              type="button"
              className="player-folder"
              disabled={busy}
              onClick={() => void add(p)}
            >
              <Cover playlist={p} size={96} className="player-folder__cover" />
              <span className="player-folder__text">
                <span>{p.name}</span>
                <span className="ta-secondary">
                  {[count(p.trackCount, "track"), sharedText(p)].filter(Boolean).join(" · ")}
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
      {!data && !error && <Loading>Loading playlists…</Loading>}
    </Dialog>
  );
}

const access = [
  { value: "viewer", label: "Can view" },
  { value: "editor", label: "Can edit" },
];

function ShareDialog({ playlist, onClose }: { playlist: PlaylistSummary; onClose: () => void }) {
  const { player, cache } = useApp();
  const compact = useCompact();
  const { members: list, share, unshare } = player.api.playlists;
  const [members, setMembers] = useState<Member[] | null>(null);
  const [username, setUsername] = useState("");
  const [role, setRole] = useState<"viewer" | "editor">("viewer");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = async (edit: () => Promise<Member[]>) => {
    setBusy(true);
    setError(null);
    try {
      setMembers(await edit());
      // Sharing changes the playlist's version and how many people it's shared with.
      const { get, list: all } = player.api.playlists;
      await Promise.all([
        cache.load(playlistKey(playlist.id), () => get(playlist.id), true),
        cache.load("playlists", all, true),
      ]);
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setBusy(false);
    }
  };
  const read = useEffectEvent((live: () => boolean) =>
    list(playlist.id).then(
      (m) => live() && setMembers(m),
      (e: unknown) => live() && setError(errorText(e)),
    ),
  );
  useEffect(() => {
    let live = true;
    void read(() => live);
    return () => {
      live = false;
    };
  }, []);
  return (
    <Dialog
      open
      onClose={onClose}
      variant={compact ? "sheet" : "dialog"}
      swipeToClose={compact}
      title={`Share ${playlist.name}`}
      actions={<Button onClick={onClose}>Done</Button>}
    >
      <p className="ta-secondary">
        Share with people who have an account on this server. Viewers can play it. Editors can also
        rename it and add, remove and reorder tracks.
      </p>
      <form
        className="player-share"
        onSubmit={(e) => {
          e.preventDefault();
          const name = username.trim();
          if (name)
            void run(() => share(playlist.id, name, role)).then((ok) => ok && setUsername(""));
        }}
      >
        <TextField
          label="Username"
          value={username}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          maxLength={64}
          onChange={(e) => setUsername(e.target.value)}
        />
        <SelectField
          label="Access"
          value={role}
          options={access}
          onChange={(e) => setRole(e.target.value as "viewer" | "editor")}
        />
        <Button
          type="submit"
          variant="primary"
          icon={<UserPlus size={16} />}
          disabled={busy || !username.trim()}
        >
          Share
        </Button>
      </form>
      {error && <Problem message={error} />}
      {!members && !error && <Loading>Loading people…</Loading>}
      {members && (
        <ul className="player-members" aria-label="People with access">
          {members.map((m) => (
            <li key={m.userId}>
              <span className="player-folder__text">
                <span>{m.name}</span>
                {m.name !== m.username && <span className="ta-secondary">{m.username}</span>}
              </span>
              {m.role === "owner" ? (
                <span className="ta-secondary">Owner</span>
              ) : (
                <>
                  <SelectField
                    label={`Access for ${m.name}`}
                    hideLabel
                    value={m.role}
                    options={access}
                    disabled={busy}
                    onChange={(e) => {
                      const next = e.target.value as "viewer" | "editor";
                      if (next !== m.role) void run(() => share(playlist.id, m.username, next));
                    }}
                  />
                  <IconButton
                    label={`Stop sharing with ${m.name}`}
                    icon={<X size={16} />}
                    disabled={busy}
                    onClick={() =>
                      void run(async () => {
                        await unshare(playlist.id, m.userId);
                        return list(playlist.id);
                      })
                    }
                  />
                </>
              )}
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}

/** Deleting your own playlist, or leaving someone else's. */
function EndDialog({
  kind,
  playlist,
  onClose,
}: {
  kind: "delete" | "leave";
  playlist: PlaylistSummary;
  onClose: () => void;
}) {
  const { player, cache, nav, notify } = useApp();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const verb = kind === "delete" ? "Delete" : "Leave";
  const confirm = async () => {
    setBusy(true);
    setError(null);
    try {
      if (kind === "delete") await player.api.playlists.delete(playlist.id);
      else await player.api.playlists.unshare(playlist.id, player.api.session.user.id);
      const { route } = nav.getSnapshot();
      if (route.page === "playlist" && route.id === playlist.id) nav.replace({ page: "playlists" });
      forgetPlaylist(cache, playlist.id);
      notify(`${kind === "delete" ? "Deleted" : "Left"} ${playlist.name}`);
      onClose();
    } catch (e) {
      setBusy(false);
      setError(errorText(e));
    }
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={`${verb} ${playlist.name}?`}
      actions={
        <>
          <Button onClick={onClose}>{kind === "delete" ? "Keep playlist" : "Stay"}</Button>
          <Button variant="primary" disabled={busy} onClick={() => void confirm()}>
            {verb}
          </Button>
        </>
      }
    >
      {error && <Problem message={error} />}
      <p>
        {kind === "leave"
          ? `It disappears from your playlists. ${playlist.ownerName} can share it with you again.`
          : playlist.memberCount > 0
            ? "It's removed for you and everyone you shared it with, on every device. The music stays in the library."
            : "It's removed for this account on every device. The music stays in the library."}
      </p>
    </Dialog>
  );
}
