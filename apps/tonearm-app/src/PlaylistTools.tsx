/** Playlist dialogs of the personal library: folders, version history, import and export. */
import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, FileUp, Search } from "lucide-react";
import {
  Button,
  Checkbox,
  Dialog,
  IconButton,
  Segmented,
  SelectField,
  TextField,
} from "@tonearm/design";
import { deviceLibrary, errorText, library, trackById, type Track } from "./bridge";
import { SearchDialog } from "./MusicPicker";
import { useNoticeStore } from "./notices";
import {
  playlistFiles,
  reviewedIds,
  type ImportEntry,
  type PlaylistFormat,
  type Review,
  type Version,
  type VersionPreview,
} from "./personal";
import {
  NAME_MAX,
  useDetails,
  useKeyed,
  usePersonal,
  useProblem,
  type PersonalApi,
} from "./personalTools";
import {
  playlistCount,
  usePlaylist,
  usePlaylistStore,
  type PlaylistScope,
  type PlaylistSummary,
} from "./playlists";
import { compareVersion, diffText, fileOf, nameOf, operationText } from "./playlistVersions";
import { Problem } from "./screens";
import { NEEDS_SERVER } from "./sources";

const when = (ms: number) =>
  new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

interface Common {
  scope: PlaylistScope;
  sheet: boolean;
  onClose: () => void;
}

/** A library's private playlist folders. Null while they can't be read. */
export function useFolders(scope: PlaylistScope) {
  const tools = usePersonal();
  const api = tools?.api(scope) ?? null;
  return useKeyed(
    api ? `folders/${scope}` : null,
    () => (api as PersonalApi).folders(),
    tools?.version,
  );
}

// Folders ---------------------------------------------------------------------

const NONE = "";
const NEW = "new";

export function MoveDialog({
  scope,
  playlist,
  onClose,
}: Common & {
  playlist: PlaylistSummary;
}) {
  const tools = usePersonal();
  const api = tools?.api(scope) ?? null;
  const notices = useNoticeStore();
  const { data, error } = useFolders(scope);
  const now = data?.find((f) => f.playlists.includes(playlist.id))?.id ?? NONE;
  const [choice, setChoice] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const picked = choice ?? now;
  const save = async () => {
    if (!api) return;
    setBusy(true);
    try {
      const folder =
        picked === NEW ? await api.saveFolder(name.trim()) : data?.find((f) => f.id === picked);
      await api.movePlaylist(playlist.id, folder?.id ?? null);
      notices?.show({
        id: "playlist",
        message: folder
          ? `Moved ${playlist.name} to ${folder.name}`
          : `Took ${playlist.name} out of its folder`,
      });
      onClose();
    } catch (e) {
      setFailed(errorText(e));
      setBusy(false);
    }
    // A folder made before a failed move is there too.
    tools?.changed();
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title="Move to folder"
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            disabled={busy || !data || !api || (picked === NEW ? !name.trim() : picked === now)}
            onClick={() => void save()}
          >
            Move
          </Button>
        </>
      }
    >
      <div className="app-playlist-form">
        <p className="ta-secondary">
          {playlist.name}. Folders are yours alone, also for playlists you share.
        </p>
        <SelectField
          label="Folder"
          value={picked}
          disabled={!data}
          options={[
            { value: NONE, label: "No folder" },
            ...(data ?? []).map((f) => ({ value: f.id, label: f.name })),
            { value: NEW, label: "New folder…" },
          ]}
          onChange={(e) => {
            setChoice(e.target.value);
            setFailed(null);
          }}
        />
        {picked === NEW && (
          <TextField
            label="Folder name"
            value={name}
            autoFocus
            maxLength={NAME_MAX}
            onChange={(e) => {
              setName(e.target.value);
              setFailed(null);
            }}
          />
        )}
        {!api && <Problem message={NEEDS_SERVER} />}
        {(error ?? failed) && <Problem message={failed ?? error ?? ""} />}
      </div>
    </Dialog>
  );
}

// Version history ---------------------------------------------------------------

export function HistoryDialog({
  scope,
  playlist,
  sheet,
  onClose,
  onRestored,
}: Common & {
  playlist: PlaylistSummary;
  onRestored: () => void;
}) {
  const api = usePersonal()?.api(scope) ?? null;
  const [versions, setVersions] = useState<Version[]>([]);
  const [next, setNext] = useState<number | null>(null);
  const [restorable, setRestorable] = useState(false);
  const [state, setState] = useState<"loading" | "ready">("loading");
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<Version | null>(null);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  const load = (before?: number) => {
    if (!api) return;
    setState("loading");
    api.history(playlist.id, before).then(
      (page) => {
        if (!live.current) return;
        setVersions((v) => (before === undefined ? page.versions : [...v, ...page.versions]));
        setNext(page.next);
        setRestorable(page.canRestore);
        setError(null);
        setState("ready");
      },
      (e: unknown) => {
        if (!live.current) return;
        setError(errorText(e));
        setState("ready");
      },
    );
  };
  useEffect(() => {
    if (!api) return;
    let current = true;
    api.history(playlist.id).then(
      (page) => {
        if (!current) return;
        setVersions(page.versions);
        setNext(page.next);
        setRestorable(page.canRestore);
        setState("ready");
      },
      (e: unknown) => {
        if (!current) return;
        setError(errorText(e));
        setState("ready");
      },
    );
    return () => {
      current = false;
    };
  }, [api, playlist.id]);
  if (open && api)
    return (
      <VersionDialog
        api={api}
        scope={scope}
        playlist={playlist}
        version={open}
        canRestore={restorable}
        sheet={sheet}
        onBack={() => setOpen(null)}
        onClose={onClose}
        onRestored={onRestored}
      />
    );
  return (
    <Dialog
      open
      onClose={onClose}
      variant={sheet ? "sheet" : "dialog"}
      swipeToClose={sheet}
      title="Version history"
      className="app-versions"
    >
      <p className="ta-secondary">{playlist.name}</p>
      {!api && <Problem message={NEEDS_SERVER} />}
      {error && <Problem message={error} />}
      <ol className="app-versions__list">
        {versions.map((v) => (
          <li key={v.version}>
            <button type="button" className="app-versions__row" onClick={() => setOpen(v)}>
              <span className="app-versions__what">{operationText[v.operation]}</span>
              <span className="ta-secondary">
                {[when(v.version), v.author ?? (v.operation === "baseline" ? null : "Unknown")]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
              <span className="ta-data ta-secondary app-versions__count">
                {playlistCount(v.trackCount)}
              </span>
            </button>
          </li>
        ))}
      </ol>
      {state === "loading" && api && (
        <p role="status" className="ta-secondary">
          Loading versions…
        </p>
      )}
      {state === "ready" && !versions.length && !error && (
        <p className="ta-secondary">No versions yet. Changes to this playlist show up here.</p>
      )}
      {next !== null && state === "ready" && (
        <Button variant="ghost" onClick={() => load(next)}>
          Show older versions
        </Button>
      )}
    </Dialog>
  );
}

const ROWS = 100;

function VersionDialog({
  api,
  scope,
  playlist,
  version,
  canRestore,
  sheet,
  onBack,
  onClose,
  onRestored,
}: Common & {
  api: PersonalApi;
  playlist: PlaylistSummary;
  version: Version;
  canRestore: boolean;
  onBack: () => void;
  onRestored: () => void;
}) {
  const store = usePlaylistStore();
  const current = usePlaylist(scope, playlist.id);
  const now = current.data;
  const preview = useKeyed<VersionPreview>(`${playlist.id}/${version.version}`, () =>
    api.version(playlist.id, version.version),
  );
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const [limit, setLimit] = useState(ROWS);
  const then = preview.data;
  // These arrive independently. A preview newer than the visible list would
  // otherwise authorize replacing edits the user hasn't seen in the comparison.
  const outdated =
    current.stale || !!current.error || !!(then && now && then.updatedAt !== now.updatedAt);
  const diff = useMemo(
    () => (then && now && !outdated ? compareVersion(now.entries, then.entries) : null),
    [then, now, outdated],
  );
  const refreshComparison = async () => {
    setBusy(true);
    await store?.load(scope, playlist.id);
    preview.reload();
    setBusy(false);
  };
  const renamed =
    !!then && !!now && (then.name !== now.name || then.description !== now.description);
  const same = diff && !diff.added.size && !diff.removed.length && !diff.reordered && !renamed;
  const restore = async () => {
    if (!then || !diff || busy || !canRestore) return;
    setBusy(true);
    setFailed(null);
    try {
      await api.restore(playlist.id, then);
      await Promise.all([store?.refresh(scope), store?.load(scope, playlist.id)]);
      onRestored();
    } catch (e) {
      // Someone may have changed it meanwhile: compare with what's there now, then ask again.
      setFailed(`${errorText(e)} Check the changes below before you try again.`);
      await refreshComparison();
    }
  };
  return (
    <Dialog
      open
      onClose={onClose}
      variant={sheet ? "sheet" : "dialog"}
      title={when(version.version)}
      className="app-versions"
      actions={
        <>
          <Button icon={<ArrowLeft size={16} />} onClick={onBack}>
            All versions
          </Button>
          {canRestore && (
            <Button
              variant="primary"
              disabled={busy || !diff || !!same}
              onClick={() => void restore()}
            >
              Restore
            </Button>
          )}
        </>
      }
    >
      {failed && <Problem message={failed} />}
      {preview.error && <Problem message={preview.error} />}
      {outdated && (
        <p role="status" className="ta-secondary">
          {current.error ?? "The playlist changed. Refresh the comparison before restoring."}{" "}
          <Button
            size="sm"
            variant="ghost"
            disabled={busy}
            onClick={() => void refreshComparison()}
          >
            Refresh comparison
          </Button>
        </p>
      )}
      {!then && !preview.error && (
        <p role="status" className="ta-secondary">
          Loading this version…
        </p>
      )}
      {then && (
        <>
          <p>
            {then.name} · {playlistCount(then.entries.length)}
          </p>
          {then.description && <p className="ta-secondary">{then.description}</p>}
          {diff && canRestore && <p role="status">{diffText(diff, renamed)}</p>}
          {diff && diff.removed.length > 0 && (
            <section aria-label="Not in this version" className="app-versions__part">
              <h3 className="ta-label">Not in this version</h3>
              <ul className="app-versions__tracks">
                {diff.removed.slice(0, limit).map((e) => (
                  <li key={e.entryId}>
                    <Entry title={e.track?.title} artist={e.track?.artist.name} />
                  </li>
                ))}
              </ul>
            </section>
          )}
          <section aria-label="Tracks in this version" className="app-versions__part">
            <h3 className="ta-label">In this version</h3>
            <ol className="app-versions__tracks">
              {then.entries.slice(0, limit).map((e, i) => (
                <li key={e.entryId}>
                  <span className="ta-data ta-tertiary">{i + 1}</span>
                  <Entry
                    title={e.title}
                    artist={e.artist}
                    unavailable={e.trackId === null}
                    note={diff?.added.has(e.entryId) ? "Not in the playlist now" : undefined}
                  />
                </li>
              ))}
            </ol>
          </section>
          {Math.max(then.entries.length, diff?.removed.length ?? 0) > limit && (
            <Button variant="ghost" onClick={() => setLimit(limit + ROWS)}>
              Show more tracks
            </Button>
          )}
        </>
      )}
    </Dialog>
  );
}

function Entry({
  title,
  artist,
  unavailable = !title,
  note,
}: {
  title: string | null | undefined;
  artist: string | null | undefined;
  unavailable?: boolean;
  note?: string | undefined;
}) {
  return (
    <span className="app-versions__entry">
      <span>{title ?? "Unavailable track"}</span>
      <span className="ta-secondary">
        {[artist, unavailable && "Unavailable", note].filter(Boolean).join(" · ")}
      </span>
    </span>
  );
}

// Export --------------------------------------------------------------------------

const FORMATS: { value: PlaylistFormat; label: string }[] = [
  { value: "m3u8", label: "M3U8" },
  { value: "m3u", label: "M3U" },
  { value: "xspf", label: "XSPF" },
];

export function ExportDialog({
  scope,
  playlist,
  onClose,
}: Common & {
  playlist: PlaylistSummary;
}) {
  const api = usePersonal()?.api(scope) ?? null;
  const notices = useNoticeStore();
  const [format, setFormat] = useState<PlaylistFormat>("m3u8");
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const file = useKeyed(api ? `${playlist.id}/${format}` : null, () =>
    (api as PersonalApi).exportPlaylist(playlist.id, format),
  );
  const save = () => {
    if (!file.data) return;
    setBusy(true);
    setFailed(null);
    playlistFiles
      .save(format, file.data)
      .then(
        (saved) => {
          // Cancelled in the system's Save as.
          if (saved === null) return;
          notices?.show({ id: "playlist", message: `Saved ${playlist.name} to ${saved}` });
          onClose();
        },
        (e: unknown) => setFailed(errorText(e)),
      )
      .finally(() => setBusy(false));
  };
  const skipped = file.data?.skipped ?? 0;
  return (
    <Dialog
      open
      onClose={onClose}
      title={`Export ${playlist.name}`}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={busy || !file.data} onClick={save}>
            Save file
          </Button>
        </>
      }
    >
      <div className="app-playlist-form">
        <Segmented
          label="File format"
          options={FORMATS}
          value={format}
          onChange={(f) => {
            setFormat(f);
            setFailed(null);
          }}
        />
        <p className="ta-secondary">
          The file lists where each track is inside your music folder. It doesn’t contain the music.
        </p>
        <p role="status">
          {!file.data
            ? file.error || !api
              ? ""
              : "Preparing the file…"
            : skipped
              ? `${playlistCount(skipped)} ${skipped === 1 ? "is" : "are"} unavailable and left out.`
              : "Every track is included."}
        </p>
        {!api && <Problem message={NEEDS_SERVER} />}
        {(failed ?? file.error) && <Problem message={failed ?? file.error ?? ""} />}
      </div>
    </Dialog>
  );
}

// Import --------------------------------------------------------------------------

const isAndroid = () => document.documentElement.dataset.nativeOs === "android";

type Choices = ReadonlyMap<number, number | null>;

const unresolved = (e: ImportEntry, i: number, choices: Choices) =>
  (e.status === "missing" || e.status === "ambiguous") && !choices.has(i);

export function ImportDialog({
  scope,
  sheet,
  onClose,
  onImported,
}: Common & {
  onImported: (id: string, name: string, tracks: number) => void;
}) {
  const api = usePersonal()?.api(scope) ?? null;
  const [file, setFile] = useState<{ name: string; review: Review } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const take = async (
    pick: () => Promise<{ name: string; text: string; format: PlaylistFormat } | null>,
  ) => {
    if (!api) return;
    setBusy(true);
    setError(null);
    try {
      const picked = await pick();
      if (picked)
        setFile({
          name: nameOf(picked.name),
          review: await api.review(picked.format, picked.text),
        });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  if (file && api)
    return (
      <ReviewDialog
        api={api}
        scope={scope}
        sheet={sheet}
        suggested={file.name}
        review={file.review}
        onClose={onClose}
        onImported={onImported}
      />
    );
  return (
    <Dialog
      open
      onClose={onClose}
      title="Import playlist"
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            icon={<FileUp size={16} />}
            disabled={busy || !api}
            onClick={() =>
              isAndroid() ? void take(playlistFiles.openAndroid) : input.current?.click()
            }
          >
            {busy ? "Reading…" : "Choose file…"}
          </Button>
        </>
      }
    >
      <div className="app-playlist-form">
        <p>
          Choose an M3U, M3U8 or XSPF file, up to 1.5 MB and 10,000 tracks. Tonearm looks for its
          tracks in {scope === "server" ? "your server library" : "the music on this device"} and
          shows you what it found before it makes a playlist.
        </p>
        <input
          ref={input}
          type="file"
          hidden
          aria-label="Playlist file"
          accept=".m3u,.m3u8,.xspf"
          onChange={(e) => {
            const chosen = e.target.files?.[0];
            e.target.value = "";
            if (chosen) void take(() => playlistFiles.read(chosen));
          }}
        />
        {!api && <Problem message={NEEDS_SERVER} />}
        {error && <Problem message={error} />}
      </div>
    </Dialog>
  );
}

const trackLabel = (t: Track) => `${t.title} · ${t.artist.name} · ${t.album.name}`;

function ReviewDialog({
  api,
  scope,
  sheet,
  suggested,
  review,
  onClose,
  onImported,
}: Common & {
  api: PersonalApi;
  suggested: string;
  review: Review;
  onImported: (id: string, name: string, tracks: number) => void;
}) {
  const store = usePlaylistStore();
  const problem = useProblem();
  const { entries } = review;
  const [name, setName] = useState(suggested);
  const [choices, setChoices] = useState<Choices>(new Map());
  // Tracks found by searching, so their rows can name them.
  const [picked, setPicked] = useState<ReadonlyMap<number, Track>>(new Map());
  const undecided = useMemo(
    () => entries.reduce((sum, e, i) => sum + (unresolved(e, i, choices) ? 1 : 0), 0),
    [entries, choices],
  );
  // Fixed when the dialog opens: a row shouldn't vanish the moment it's decided.
  const [tricky] = useState(() =>
    entries.flatMap((e, i) => (unresolved(e, i, new Map()) ? [i] : [])),
  );
  const [view, setView] = useState<"open" | "all">(tricky.length ? "open" : "all");
  const [limit, setLimit] = useState(ROWS);
  const [searching, setSearching] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const rows = (view === "open" ? tricky : entries.map((_, i) => i)).slice(0, limit);
  const total = view === "open" ? tricky.length : entries.length;
  const known = useDetails(
    [
      ...new Set(
        rows.flatMap((i) => {
          const e = entries[i];
          return e?.status === "ambiguous" ? e.candidates : [];
        }),
      ),
    ],
    trackById,
  );
  const count = useMemo(() => {
    try {
      return reviewedIds(review, choices).length;
    } catch {
      return 0;
    }
  }, [review, choices]);
  const choose = (i: number, id: number | null | undefined) =>
    setChoices((c) => {
      const next = new Map(c);
      if (id === undefined) next.delete(i);
      else next.set(i, id);
      return next;
    });
  const save = async () => {
    const trimmed = name.trim();
    if (!trimmed) return setError("Give the playlist a name.");
    setBusy(true);
    setError(null);
    let made;
    try {
      made = await api.importPlaylist(trimmed, review, choices);
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
      return;
    }
    // It exists now: a list that can't be read again mustn't offer to import twice.
    await Promise.all([store?.refresh(scope), store?.load(scope, made.id)]).catch((e: unknown) =>
      problem("Couldn't refresh the playlists", e),
    );
    onImported(made.id, made.name, made.trackCount);
  };
  const search = searching === null ? null : entries[searching];
  return (
    <>
      <Dialog
        open
        onClose={onClose}
        variant={sheet ? "sheet" : "dialog"}
        title="Import playlist"
        className="app-import"
        actions={
          <>
            <span className="app-import__count ta-secondary" role="status">
              {undecided
                ? `${undecided.toLocaleString()} still to decide`
                : count
                  ? playlistCount(count)
                  : "Nothing chosen"}
            </span>
            <Button onClick={onClose}>Cancel</Button>
            <Button
              variant="primary"
              disabled={busy || undecided > 0 || !count}
              onClick={() => void save()}
            >
              Import
            </Button>
          </>
        }
      >
        <div className="app-import__body">
          <TextField
            label="Name"
            value={name}
            maxLength={200}
            onChange={(e) => {
              setName(e.target.value);
              setError(null);
            }}
          />
          {error && <Problem message={error} />}
          {tricky.length > 0 && (
            <div className="app-import__tools">
              <Segmented
                label="Show"
                value={view}
                options={[
                  { value: "open", label: `Needs a look (${tricky.length.toLocaleString()})` },
                  { value: "all", label: `All (${entries.length.toLocaleString()})` },
                ]}
                onChange={(v) => {
                  setView(v);
                  setLimit(ROWS);
                }}
              />
              {undecided > 0 && (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() =>
                    setChoices((c) => {
                      const next = new Map(c);
                      entries.forEach((e, i) => unresolved(e, i, c) && next.set(i, null));
                      return next;
                    })
                  }
                >
                  Skip the undecided
                </Button>
              )}
            </div>
          )}
          <ol className="app-import__list">
            {rows.map((i) => {
              const entry = entries[i];
              return (
                entry && (
                  <ImportRow
                    key={i}
                    entry={entry}
                    choice={choices.get(i)}
                    known={known}
                    picked={picked}
                    onChoose={(id) => choose(i, id)}
                    onSearch={() => setSearching(i)}
                  />
                )
              );
            })}
          </ol>
          {total > limit && (
            <Button variant="ghost" onClick={() => setLimit(limit + ROWS)}>
              Show more of {total.toLocaleString()}
            </Button>
          )}
        </div>
      </Dialog>
      {searching !== null && search && (
        <SearchDialog
          kind="track"
          title="Choose a track"
          note={`For ${fileOf(search.path)}`}
          library={scope === "device" ? deviceLibrary : library}
          label="Choose"
          onTrack={(t) => {
            setPicked((m) => new Map(m).set(t.id, t));
            choose(searching, t.id);
            setSearching(null);
          }}
          onClose={() => setSearching(null)}
        />
      )}
    </>
  );
}

const SKIP = "skip";

function ImportRow({
  entry,
  choice,
  known,
  picked,
  onChoose,
  onSearch,
}: {
  entry: ImportEntry;
  /** Undefined until decided; null to skip. */
  choice: number | null | undefined;
  known: ReadonlyMap<number, Track | null>;
  picked: ReadonlyMap<number, Track>;
  onChoose: (id: number | null | undefined) => void;
  onSearch: () => void;
}) {
  const file = fileOf(entry.path) || "Entry without a location";
  if (entry.status === "matched" || entry.status === "duplicate") {
    const duplicate = entry.status === "duplicate";
    const on = duplicate ? typeof choice === "number" : choice !== null;
    return (
      <li className="app-import__row">
        <Checkbox
          label={file}
          hint={duplicate ? "Already in this list" : undefined}
          checked={on}
          onChange={(e) =>
            onChoose(
              duplicate
                ? e.target.checked
                  ? entry.candidates[0]
                  : undefined
                : e.target.checked
                  ? undefined
                  : null,
            )
          }
        />
      </li>
    );
  }
  const chosen = typeof choice === "number" ? picked.get(choice) : undefined;
  // Only what the list can name; anything else is a search away.
  const options = [
    ...(choice === undefined ? [{ value: "", label: "Choose a track or skip" }] : []),
    ...entry.candidates.flatMap((id) => {
      const t = known.get(id);
      return t ? [{ value: String(id), label: trackLabel(t) }] : [];
    }),
    ...(chosen && !entry.candidates.includes(chosen.id)
      ? [{ value: String(chosen.id), label: trackLabel(chosen) }]
      : []),
    { value: SKIP, label: "Skip" },
  ];
  return (
    <li className="app-import__row" data-open={choice === undefined || undefined}>
      <span className="app-import__file" title={entry.path}>
        {file}
      </span>
      <span className="ta-secondary">
        {entry.status === "missing"
          ? "Not found in this library"
          : `${entry.more ? "More than " : ""}${entry.candidates.length} possible tracks`}
      </span>
      <div className="app-import__choice">
        <SelectField
          label={`Track for ${file}`}
          hideLabel
          options={options}
          value={choice === undefined ? "" : choice === null ? SKIP : String(choice)}
          onChange={(e) =>
            onChoose(
              e.target.value === SKIP
                ? null
                : e.target.value === ""
                  ? undefined
                  : Number(e.target.value),
            )
          }
        />
        <IconButton label={`Search for ${file}`} icon={<Search size={18} />} onClick={onSearch} />
      </div>
    </li>
  );
}
