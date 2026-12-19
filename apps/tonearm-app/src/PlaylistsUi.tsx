/** Playlists: the list, one playlist's page, and the dialogs to add, name and delete. */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useEffectEvent,
  useMemo,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import { ArrowLeft, Download, ListMusic, Play, Plus, Shuffle, UserPlus, X } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  ArtMosaic,
  Button,
  Dialog,
  DownloadedMark,
  EmptyState,
  IconButton,
  MenuButton,
  ReorderableList,
  SelectField,
  TextField,
  type QueueItem,
} from "@tonearm/design";
import { artUrl, errorText, onDevice, server, type Track } from "./bridge";
import { downloadKey, useDownloadMarks, useDownloadStore, useDownloads } from "./downloads";
import { useItemMenu, shuffled } from "./ItemMenu";
import { useNoticeStore } from "./notices";
import {
  canEdit,
  canManage,
  playableTracks,
  sharingText,
  playlistCount,
  playlistLength,
  usePlaylist,
  usePlaylistStore,
  usePlaylists,
  type Playlist,
  type PlaylistMember,
  type PlaylistScope,
  type PlaylistSummary,
} from "./playlists";
import { Head, Problem } from "./screens";
import { NEEDS_SERVER } from "./sources";

const scopeLabel = { server: "Server", device: "This device" } as const;

/** The cover of a playlist: its first album covers, or one generated from its name. */
export function PlaylistArt({
  playlist,
  size = 384,
  className,
}: {
  playlist: PlaylistSummary;
  size?: number;
  className?: string;
}) {
  return (
    <ArtMosaic
      urls={playlist.artworkIds.map((id) => artUrl(id, size))}
      seed={`Playlist ${playlist.name}`}
      className={className}
    />
  );
}

// Actions and dialogs ----------------------------------------------------------

export interface PlaylistActions {
  /** Opens the picker for tracks from a menu, the queue or Now playing. */
  addTracks: (tracks: Track[]) => void;
  /** Asks for a name, then makes a playlist, with these tracks if any. */
  create: (scope: PlaylistScope, tracks?: Track[], suggestedName?: string) => void;
  edit: (scope: PlaylistScope, playlist: PlaylistSummary) => void;
  remove: (scope: PlaylistScope, playlist: PlaylistSummary) => void;
  /** Owners: who else can see or change a server playlist. */
  share: (playlist: PlaylistSummary) => void;
  /** Asks, then stops seeing a server playlist someone shared with you. */
  leave: (playlist: PlaylistSummary) => void;
  /** Every playable track of a playlist, for Play, Shuffle and the queue. */
  tracks: (scope: PlaylistScope, id: string) => Promise<Track[]>;
}

const ActionsContext = createContext<PlaylistActions | null>(null);

/** Null outside a `PlaylistActionsHost`; playlist actions are then left out. */
export const usePlaylistActions = () => useContext(ActionsContext);

type Step =
  | { kind: "idle" }
  | { kind: "pick"; scope: PlaylistScope; tracks: Track[]; left: number }
  | { kind: "name"; scope: PlaylistScope; tracks: Track[]; left: number; suggested?: string }
  | { kind: "edit"; scope: PlaylistScope; playlist: PlaylistSummary }
  | { kind: "delete"; scope: PlaylistScope; playlist: PlaylistSummary }
  | { kind: "share"; playlist: PlaylistSummary }
  | { kind: "leave"; playlist: PlaylistSummary };

const tracksText = (n: number) => (n === 1 ? "1 track" : `${n.toLocaleString()} tracks`);

/** What the notice says after adding: what was added, and what was there already. */
export function addedText(name: string, added: number, skipped: number) {
  if (!added) return `${skipped === 1 ? "It's" : "They're"} already in ${name}`;
  const already = skipped
    ? ` · ${skipped.toLocaleString()} ${skipped === 1 ? "was" : "were"} already there`
    : "";
  return `Added ${tracksText(added)} to ${name}${already}`;
}

/**
 * A playlist holds tracks from one library. Tracks from the other one (a mixed
 * queue) are left out, and the count is reported.
 */
export function splitByScope(tracks: Track[]) {
  const device = tracks.filter((t) => onDevice(t.id));
  const scope: PlaylistScope = device.length > tracks.length - device.length ? "device" : "server";
  const kept = scope === "device" ? device : tracks.filter((t) => !onDevice(t.id));
  return { scope, tracks: kept, left: tracks.length - kept.length };
}

/** Holds the playlist dialogs; screens and menus use them through `usePlaylistActions`. */
export function PlaylistActionsHost({
  sheet,
  children,
}: {
  /** Phone layout: the picker slides up as a sheet. */
  sheet: boolean;
  children: ReactNode;
}) {
  const store = usePlaylistStore();
  const notices = useNoticeStore();
  const downloads = useDownloadStore();
  const [step, setStep] = useState<Step>({ kind: "idle" });
  const close = () => setStep({ kind: "idle" });
  const problem = useCallback(
    (title: string, e: unknown) =>
      notices?.show({ id: "playlist", tone: "problem", message: `${title}: ${errorText(e)}` }),
    [notices],
  );

  /** A downloaded playlist keeps downloading what's added to it. */
  const keepDownloaded = useCallback(
    (p: Playlist) => {
      const key = downloadKey({ kind: "playlist", playlist: p });
      const entry = downloads.entry(key);
      if (!entry) return;
      const tracks = playableTracks(p);
      const have = new Set(entry.tracks.map((t) => t.id));
      const fresh = tracks.filter((t) => !have.has(t.id)).length;
      void downloads
        .add(
          {
            key,
            kind: "playlist",
            title: p.name,
            subtitle: playlistCount(p.trackCount),
            artworkId: p.artworkIds[0] ?? null,
            seed: `Playlist ${p.name}`,
          },
          tracks,
        )
        .then(() => {
          if (fresh)
            notices?.show({
              id: `playlist-download:${p.id}`,
              message: `Downloading ${tracksText(fresh)} added to ${p.name}`,
            });
        });
    },
    [downloads, notices],
  );

  const addTo = useCallback(
    async (scope: PlaylistScope, playlist: PlaylistSummary, tracks: Track[], left: number) => {
      if (!store) return;
      close();
      try {
        const r = await store.add(scope, playlist.id, tracks);
        const other = left ? ` · ${tracksText(left)} from the other library left out` : "";
        notices?.show({
          id: "playlist",
          message: addedText(playlist.name, r.added, r.skipped) + other,
        });
        if (r.added) keepDownloaded(r.playlist);
      } catch (e) {
        problem(`Couldn't add to ${playlist.name}`, e);
      }
    },
    [store, notices, keepDownloaded, problem],
  );

  const actions = useMemo<PlaylistActions>(
    () => ({
      addTracks: (all) => {
        const { scope, tracks, left } = splitByScope(all);
        if (!tracks.length) return;
        void store?.refresh(scope);
        setStep({ kind: "pick", scope, tracks, left });
      },
      create: (scope, tracks = [], suggested) =>
        setStep({ kind: "name", scope, tracks, left: 0, ...(suggested ? { suggested } : {}) }),
      edit: (scope, playlist) => setStep({ kind: "edit", scope, playlist }),
      remove: (scope, playlist) => setStep({ kind: "delete", scope, playlist }),
      share: (playlist) => setStep({ kind: "share", playlist }),
      leave: (playlist) => setStep({ kind: "leave", playlist }),
      tracks: async (scope, id) => {
        if (!store) return [];
        await store.load(scope, id);
        const view = store.view(scope, id);
        if (!view.data) throw new Error(view.error ?? "Couldn't open the playlist.");
        return playableTracks(view.data);
      },
    }),
    [store],
  );

  return (
    <ActionsContext.Provider value={actions}>
      {children}
      {step.kind === "pick" && (
        <PickDialog
          sheet={sheet}
          scope={step.scope}
          count={step.tracks.length}
          onClose={close}
          onNew={() => setStep({ ...step, kind: "name" })}
          onPick={(p) => void addTo(step.scope, p, step.tracks, step.left)}
        />
      )}
      {(step.kind === "name" || step.kind === "edit") && (
        <NameDialog
          editing={step.kind === "edit" ? step.playlist : null}
          count={step.kind === "name" ? step.tracks.length : 0}
          suggested={step.kind === "name" ? step.suggested : undefined}
          onClose={close}
          onSave={async (name, description) => {
            if (!store) return;
            if (step.kind === "edit") {
              await store.update(step.scope, step.playlist.id, { name, description });
            } else {
              const p = await store.create(step.scope, name, description, step.tracks);
              if (step.tracks.length)
                notices?.show({
                  id: "playlist",
                  message: `Made ${p.name} with ${tracksText(p.trackCount)}`,
                });
            }
            close();
          }}
        />
      )}
      <Dialog
        open={step.kind === "delete"}
        onClose={close}
        title={step.kind === "delete" ? `Delete ${step.playlist.name}?` : "Delete playlist?"}
        actions={
          <>
            <Button onClick={close}>Keep playlist</Button>
            <Button
              variant="primary"
              onClick={() => {
                if (step.kind !== "delete" || !store) return;
                const { scope, playlist } = step;
                close();
                store.delete(scope, playlist.id).then(
                  () => {
                    downloads.remove(downloadKey({ kind: "playlist", playlist }));
                    notices?.show({ id: "playlist", message: `Deleted ${playlist.name}` });
                  },
                  (e: unknown) => problem(`Couldn't delete ${playlist.name}`, e),
                );
              }}
            >
              Delete
            </Button>
          </>
        }
      >
        <p>
          {step.kind === "delete" && step.scope === "server"
            ? (step.playlist.memberCount ?? 0) > 0
              ? "It's removed for you and everyone you shared it with, on every device. The music stays in the library."
              : "It's removed for this account on every device. The music stays in the library."
            : "The music stays in the library."}
        </p>
      </Dialog>
      {step.kind === "share" && (
        <ShareDialog
          sheet={sheet}
          playlist={step.playlist}
          onClose={close}
          onGone={() => {
            close();
            void store?.refresh("server");
          }}
        />
      )}
      <Dialog
        open={step.kind === "leave"}
        onClose={close}
        title={step.kind === "leave" ? `Leave ${step.playlist.name}?` : "Leave playlist?"}
        actions={
          <>
            <Button onClick={close}>Stay</Button>
            <Button
              variant="primary"
              onClick={() => {
                if (step.kind !== "leave" || !store) return;
                const { playlist } = step;
                close();
                server
                  .get<{ user: { id: number } }>("auth/me")
                  .then((me) => store.leave(playlist.id, me.user.id))
                  .then(
                    () => {
                      downloads.remove(downloadKey({ kind: "playlist", playlist }));
                      notices?.show({ id: "playlist", message: `Left ${playlist.name}` });
                    },
                    (e: unknown) => problem(`Couldn't leave ${playlist.name}`, e),
                  );
              }}
            >
              Leave
            </Button>
          </>
        }
      >
        <p>
          {step.kind === "leave" && step.playlist.ownerName
            ? `It disappears from your playlists. ${step.playlist.ownerName} can share it with you again.`
            : "It disappears from your playlists. Its owner can share it with you again."}
        </p>
      </Dialog>
    </ActionsContext.Provider>
  );
}

function PickDialog({
  sheet,
  scope,
  count,
  onClose,
  onNew,
  onPick,
}: {
  sheet: boolean;
  scope: PlaylistScope;
  count: number;
  onClose: () => void;
  onNew: () => void;
  onPick: (p: PlaylistSummary) => void;
}) {
  const { list: all, error } = usePlaylists(scope);
  // Playlists shared with you to view only can't take tracks.
  const list = all?.filter(canEdit);
  return (
    <Dialog
      open
      onClose={onClose}
      variant={sheet ? "sheet" : "dialog"}
      swipeToClose={sheet}
      title={count === 1 ? "Add to playlist" : `Add ${tracksText(count)} to playlist`}
      className="app-playlist-pick"
    >
      <ul className="app-playlist-pick__list" aria-label="Playlists">
        <li>
          <button type="button" className="app-playlist-pick__row" onClick={onNew}>
            <span className="app-playlist-pick__new" aria-hidden="true">
              <Plus size={20} />
            </span>
            <span className="app-playlist-pick__name">New playlist…</span>
          </button>
        </li>
        {list?.map((p) => (
          <li key={p.id}>
            <button type="button" className="app-playlist-pick__row" onClick={() => onPick(p)}>
              <PlaylistArt playlist={p} size={96} className="app-playlist-pick__art" />
              <span className="app-playlist-pick__text">
                <span className="app-playlist-pick__name">{p.name}</span>
                <span className="ta-secondary">
                  {[playlistCount(p.trackCount), p.role && p.role !== "owner" ? sharingText(p) : ""]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
      {!list && !error && (
        <p role="status" className="ta-secondary">
          Loading playlists…
        </p>
      )}
      {error && <Problem message={error} />}
    </Dialog>
  );
}

function NameDialog({
  editing,
  count,
  suggested,
  onClose,
  onSave,
}: {
  editing: PlaylistSummary | null;
  count: number;
  /** A name to start with, e.g. a mix's name and today's date. */
  suggested?: string | undefined;
  onClose: () => void;
  onSave: (name: string, description: string) => Promise<void>;
}) {
  const [name, setName] = useState(editing?.name ?? suggested ?? "");
  const [description, setDescription] = useState(editing?.description ?? "");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) return setError("Give the playlist a name.");
    setSaving(true);
    onSave(trimmed, description.trim()).catch((err: unknown) => {
      setSaving(false);
      setError(errorText(err));
    });
  };
  const title = editing ? "Edit playlist" : "New playlist";
  return (
    <Dialog
      open
      onClose={onClose}
      title={title}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" type="submit" form="app-playlist-name" disabled={saving}>
            {editing ? "Save" : count ? `Make playlist with ${tracksText(count)}` : "Make playlist"}
          </Button>
        </>
      }
    >
      <form id="app-playlist-name" className="app-playlist-form" onSubmit={submit}>
        <TextField
          label="Name"
          value={name}
          autoFocus
          maxLength={200}
          onChange={(e) => {
            setName(e.target.value);
            setError(null);
          }}
          error={error ?? undefined}
        />
        <TextField
          label="Description"
          hint="Optional"
          value={description}
          maxLength={1000}
          onChange={(e) => setDescription(e.target.value)}
        />
      </form>
    </Dialog>
  );
}

const roleOptions = [
  { value: "viewer", label: "Can view" },
  { value: "editor", label: "Can edit" },
];

/**
 * Owners share a server playlist by exact username: viewers can open, play and download it,
 * editors can also change its tracks and name. The owner's own row can't be changed.
 */
function ShareDialog({
  sheet,
  playlist,
  onClose,
  onGone,
}: {
  sheet: boolean;
  playlist: PlaylistSummary;
  onClose: () => void;
  /** The playlist is gone, or no longer yours to share. */
  onGone: () => void;
}) {
  const store = usePlaylistStore();
  const [members, setMembers] = useState<PlaylistMember[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [username, setUsername] = useState("");
  const [role, setRole] = useState<"viewer" | "editor">("viewer");
  const [busy, setBusy] = useState(false);
  const gone = useEffectEvent(onGone);

  useEffect(() => {
    if (!store) return;
    let live = true;
    store.members(playlist.id).then(
      (m) => {
        if (live) setMembers(m);
      },
      (e: unknown) => {
        if (!live) return;
        setError(errorText(e));
        // Only the owner can list members: someone else's or a deleted playlist.
        void store.load("server", playlist.id).then(() => {
          if (live && store.view("server", playlist.id).gone) gone();
        });
      },
    );
    return () => {
      live = false;
    };
  }, [store, playlist.id]);

  const run = async (change: () => Promise<PlaylistMember[] | null>) => {
    if (!store) return;
    setBusy(true);
    setError(null);
    try {
      const next = await change();
      setMembers(next ?? (await store.members(playlist.id)));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const invite = (e: FormEvent) => {
    e.preventDefault();
    const name = username.trim();
    if (!name || !store) return;
    void run(async () => {
      const next = await store.share(playlist.id, name, role);
      setUsername("");
      return next;
    });
  };

  return (
    <Dialog
      open
      onClose={onClose}
      variant={sheet ? "sheet" : "dialog"}
      swipeToClose={sheet}
      title={`Share ${playlist.name}`}
      className="app-playlist-share"
      actions={<Button onClick={onClose}>Done</Button>}
    >
      <p className="ta-secondary">
        Share with people who have an account on this server. Viewers can play and download it.
        Editors can also rename it and add, remove and reorder tracks.
      </p>
      <form className="app-playlist-share__invite" onSubmit={invite}>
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
          options={roleOptions}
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
      {!members && !error && (
        <p role="status" className="ta-secondary">
          Loading people…
        </p>
      )}
      {members && (
        <ul className="app-playlist-share__members" aria-label="People with access">
          {members.map((m) => (
            <li key={m.userId}>
              <span className="app-playlist-share__who">
                <span>{m.name}</span>
                {m.name !== m.username && <span className="ta-tertiary">{m.username}</span>}
              </span>
              {m.role === "owner" ? (
                <span className="ta-secondary app-playlist-share__owner">Owner</span>
              ) : (
                <>
                  <SelectField
                    label={`Access for ${m.name}`}
                    hideLabel
                    value={m.role}
                    options={roleOptions}
                    disabled={busy}
                    onChange={(e) => {
                      const next = e.target.value as "viewer" | "editor";
                      if (next !== m.role && store)
                        void run(() => store.share(playlist.id, m.username, next));
                    }}
                  />
                  <IconButton
                    label={`Remove ${m.name}`}
                    icon={<X size={16} />}
                    disabled={busy}
                    onClick={() =>
                      store && void run(() => store.unshare(playlist.id, m.userId).then(() => null))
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

// Screens -------------------------------------------------------------------------

/** All playlists of one library, as a grid of covers. */
export function PlaylistsScreen({
  scope,
  editable,
  mobile,
  picker,
  onOpen,
}: {
  scope: PlaylistScope;
  mobile: boolean;
  /** Server or This device, as in the library. */
  picker?: ReactNode;
  /** False offline: server playlists can be played but not changed. */
  editable: boolean;
  onOpen: (p: PlaylistSummary) => void;
}) {
  const { list, error, stale } = usePlaylists(scope);
  const actions = usePlaylistActions();
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const newButton = actions && (
    <Button
      variant="primary"
      size={mobile ? "sm" : "md"}
      icon={<Plus size={16} />}
      onClick={() => actions.create(scope)}
      disabled={!editable}
      title={editable ? undefined : NEEDS_SERVER}
    >
      New playlist
    </Button>
  );
  return (
    <>
      <div className="app-library-head">
        <div className="app-library-head__title">
          <Head label={scopeLabel[scope]} title="Playlists" />
          {!mobile && picker}
        </div>
        <div className="app-library-head__tools">{newButton}</div>
      </div>
      {mobile && picker && <div className="app-source-row">{picker}</div>}
      {stale && (
        <p className="ta-secondary app-playlists__note">
          Saved on this device. Changes need the server.
        </p>
      )}
      {error && <Problem message={error} />}
      {!list && !error && (
        <p role="status" className="ta-secondary">
          Loading playlists…
        </p>
      )}
      {list?.length === 0 && (
        <EmptyState
          icon={<ListMusic size={28} />}
          title="No playlists yet"
          body={
            scope === "server"
              ? "Make one here, or choose Add to playlist… on any track, album or artist. Server playlists show up on every device you sign in on."
              : "Make one here, or choose Add to playlist… on music from this device. These playlists stay on this device."
          }
        />
      )}
      {list && list.length > 0 && (
        <>
          <p className="ta-secondary app-playlists__count">
            <span className="ta-data">{list.length.toLocaleString()}</span>{" "}
            {list.length === 1 ? "playlist" : "playlists"}
          </p>
          <AlbumGrid label="Playlists">
            {list.map((p) => (
              <AlbumCard
                key={p.id}
                title={p.name}
                artist={
                  p.role && p.role !== "owner"
                    ? `${playlistCount(p.trackCount)} · ${p.ownerName ? `Shared by ${p.ownerName}` : "Shared with you"}`
                    : `${playlistCount(p.trackCount)} · ${playlistLength(p.durationMs)}`
                }
                art={<PlaylistArt playlist={p} className="ta-album-card__art" />}
                downloaded={marks.done.has(downloadKey({ kind: "playlist", playlist: p }))}
                onOpen={() => onOpen(p)}
                onMenu={
                  menu
                    ? (at) => menu.open({ kind: "playlist", playlist: p, scope, editable }, at)
                    : undefined
                }
              />
            ))}
          </AlbumGrid>
        </>
      )}
    </>
  );
}

/** Download, or how far the download got, for a server playlist's header. */
function DownloadButton({ playlist, tracks }: { playlist: Playlist; tracks: Track[] }) {
  const store = useDownloadStore();
  const downloads = useDownloads();
  const key = downloadKey({ kind: "playlist", playlist });
  const entry = downloads.entries.find((e) => e.key === key);
  if (entry?.state === "done")
    return (
      <span className="app-playlist__downloaded ta-secondary">
        <DownloadedMark /> Downloaded
      </span>
    );
  if (entry)
    return (
      <Button variant="ghost" icon={<Download size={16} />} disabled>
        {entry.state === "paused" ? "Download paused" : "Downloading…"}
      </Button>
    );
  return (
    <Button
      variant="ghost"
      icon={<Download size={16} />}
      disabled={!tracks.length}
      onClick={() =>
        void store.add(
          {
            key,
            kind: "playlist",
            title: playlist.name,
            subtitle: playlistCount(playlist.trackCount),
            artworkId: playlist.artworkIds[0] ?? null,
            seed: `Playlist ${playlist.name}`,
          },
          tracks,
        )
      }
    >
      Download
    </Button>
  );
}

/** One playlist: header with Play and Shuffle, then its tracks to play, reorder and remove. */
export function PlaylistScreen({
  scope,
  summary,
  editable,
  offline,
  mobile,
  onPlay,
  onBack,
}: {
  scope: PlaylistScope;
  summary: PlaylistSummary;
  editable: boolean;
  /** Only downloaded tracks can be played. */
  offline: boolean;
  mobile: boolean;
  onPlay: (tracks: Track[], start: number) => void;
  onBack: () => void;
}) {
  const store = usePlaylistStore();
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const notices = useNoticeStore();
  const actions = usePlaylistActions();
  const { data, error, stale, gone } = usePlaylist(scope, summary.id);
  const leaveGone = useEffectEvent(() => {
    notices?.show({
      id: "playlist",
      message: `${summary.name} was deleted or is no longer shared with you`,
    });
    onBack();
  });
  useEffect(() => {
    if (gone) leaveGone();
  }, [gone]);
  const p = data ?? { ...summary, entries: [] };
  const canPlay = useCallback((t: Track) => !offline || marks.tracks.has(t.id), [offline, marks]);
  const playable = useMemo(() => (data ? playableTracks(data, canPlay) : []), [data, canPlay]);
  const items = useMemo<QueueItem[]>(
    () =>
      p.entries.map((e) => {
        const t = e.track;
        if (!t)
          return {
            id: e.entryId,
            title: "Unavailable track",
            artist: "No longer in the library",
            durationSec: 0,
            note: "Unavailable",
            unplayable: true,
          };
        const missing = !canPlay(t);
        return {
          id: e.entryId,
          title: t.title,
          artist: t.artist.name,
          album: t.album.name,
          artUrl: artUrl(t.artworkId, 96),
          durationSec: t.durationMs / 1000,
          note: missing ? "Not downloaded" : undefined,
          unplayable: missing,
        };
      }),
    [p.entries, canPlay],
  );
  const failed = (what: string) => (e: unknown) =>
    notices?.show({ id: "playlist", tone: "problem", message: `${what}: ${errorText(e)}` });
  const offlineCopy = !editable || stale;
  // Viewers can play and download, but not change tracks.
  const readOnly = offlineCopy || !canEdit(p);
  const shared = scope === "server" ? sharingText(p) : "";
  return (
    <>
      <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={onBack} className="app-back">
        Back
      </Button>
      <header className="app-album app-playlist">
        <PlaylistArt playlist={p} size={mobile ? 384 : 512} className="app-album__art" />
        <div className="app-album__text">
          <span className="ta-label">
            {scope === "device" ? "Playlist on this device" : "Playlist"}
          </span>
          <h1 className="ta-headline">{p.name}</h1>
          {p.description && <p className="app-playlist__description">{p.description}</p>}
          <p className="ta-secondary">
            {playlistCount(p.trackCount)} · {playlistLength(p.durationMs)}
            {offlineCopy && scope === "server" ? " · Saved on this device" : ""}
          </p>
          {shared && <p className="ta-secondary app-playlist__sharing">{shared}</p>}
          <div>
            <Button
              variant="primary"
              icon={<Play size={16} />}
              onClick={() => onPlay(playable, 0)}
              disabled={!playable.length}
            >
              Play
            </Button>
            <Button
              variant="ghost"
              icon={<Shuffle size={16} />}
              onClick={() => onPlay(shuffled(playable), 0)}
              disabled={!playable.length}
            >
              Shuffle
            </Button>
            {scope === "server" && data && !offline && (
              <DownloadButton playlist={data} tracks={playableTracks(data)} />
            )}
            {actions && scope === "server" && p.role && canManage(p) && (
              <Button
                variant="ghost"
                icon={<UserPlus size={16} />}
                disabled={offlineCopy}
                title={offlineCopy ? NEEDS_SERVER : undefined}
                onClick={() => actions.share(p)}
              >
                Share
              </Button>
            )}
            {menu && (
              <MenuButton
                label={`More for ${p.name}`}
                onMenu={(at) =>
                  menu.open({ kind: "playlist", playlist: p, scope, editable: !offlineCopy }, at)
                }
              />
            )}
          </div>
        </div>
      </header>
      {error && <Problem message={error} />}
      {!data && !error && (
        <p role="status" className="ta-secondary">
          Loading tracks…
        </p>
      )}
      {data && items.length === 0 && (
        <EmptyState
          title="This playlist is empty"
          body={
            canEdit(p)
              ? "Choose Add to playlist… on a track, album or artist to add music."
              : "Tracks added by its owner or editors show up here."
          }
        />
      )}
      {items.length > 0 && (
        <ReorderableList
          label={`Tracks in ${p.name}`}
          items={items}
          reorderable={!readOnly && !!store}
          onMove={(from, to) => {
            void store?.move(scope, p.id, from, to).catch(failed("Couldn't move the track"));
          }}
          onRemove={
            readOnly || !store
              ? undefined
              : (entryId) =>
                  void store
                    .remove(scope, p.id, [entryId])
                    .catch(failed("Couldn't remove the track"))
          }
          removeLabel={(title) => `Remove ${title} from ${p.name}`}
          onPlay={(entryId) => {
            const entry = p.entries.find((e) => e.entryId === entryId);
            const at = entry?.track ? playable.indexOf(entry.track) : -1;
            if (at >= 0) onPlay(playable, at);
          }}
        />
      )}
    </>
  );
}
