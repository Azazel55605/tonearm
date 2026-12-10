/** Downloads: the Library button, the activity panel, the Manage page and its settings. */
import { useState, type ReactNode } from "react";
import { ChevronDown, CircleAlert, Download, Pause, Play, RotateCw, Trash2, X } from "lucide-react";
import {
  Artwork,
  Button,
  Checkbox,
  Dialog,
  EmptyState,
  Glass,
  IconButton,
  Progress,
  SelectField,
} from "@tonearm/design";
import { artUrl, library, type Track } from "./bridge";
import {
  ActivityContext,
  useOpenDownloads,
  entryDone,
  entryTotal,
  formatSize,
  isActive,
  useDownloadStore,
  useDownloads,
  usedBytes,
  type DownloadEntry,
  type DownloadSnapshot,
  type DownloadStore,
} from "./downloads";
import { Head } from "./screens";

/** Holds the activity panel; `onManage` opens the Manage page. */
export function DownloadsProvider({
  onManage,
  children,
}: {
  onManage: () => void;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  return (
    <ActivityContext.Provider value={() => setOpen(true)}>
      {children}
      <Dialog
        open={open}
        onClose={() => setOpen(false)}
        title="Downloads"
        variant="sheet"
        swipeToClose
      >
        {open && (
          <Activity
            onManage={() => {
              setOpen(false);
              onManage();
            }}
          />
        )}
      </Dialog>
    </ActivityContext.Provider>
  );
}

const kindLabel = {
  track: "Track",
  album: "Album",
  artist: "Artist",
  folder: "Folder",
  library: "Library",
};

/** Progress of everything still to download, 0–1, or null when nothing is. */
export function overallProgress(s: DownloadSnapshot): number | null {
  const running = s.entries.filter((e) => e.state !== "done" && e.state !== "failed");
  if (!running.length) return null;
  const total = running.reduce((sum, e) => sum + entryTotal(e), 0);
  const done = running.reduce((sum, e) => sum + entryDone(e, s), 0);
  return total ? done / total : 0;
}

export function statusText(e: DownloadEntry, s: DownloadSnapshot): string {
  const sizes = `${formatSize(entryDone(e, s))} of ${formatSize(entryTotal(e))}`;
  switch (e.state) {
    case "waiting":
      return s.waitingWifi ? "Waiting for Wi-Fi" : "Waiting";
    case "downloading":
      return sizes;
    case "paused":
      return `Paused · ${sizes}`;
    case "failed": {
      const n = e.failure?.tracks ?? 0;
      return `Couldn't download ${n} ${n === 1 ? "track" : "tracks"}`;
    }
    case "done": {
      const n = e.tracks.length;
      return `${n.toLocaleString()} ${n === 1 ? "track" : "tracks"} · ${formatSize(entryTotal(e))}`;
    }
  }
}

function EntryActions({ e, store }: { e: DownloadEntry; store: DownloadStore }) {
  const cancel = (
    <IconButton
      size="sm"
      label={`Cancel downloading ${e.title}`}
      icon={<X size={16} />}
      onClick={() => store.remove(e.key)}
    />
  );
  const remove = (
    <IconButton
      size="sm"
      label={`Remove the download of ${e.title}`}
      icon={<Trash2 size={16} />}
      onClick={() => store.remove(e.key)}
    />
  );
  switch (e.state) {
    case "waiting":
      return cancel;
    case "downloading":
      return (
        <>
          <IconButton
            size="sm"
            label={`Pause ${e.title}`}
            icon={<Pause size={16} />}
            onClick={() => store.pause(e.key)}
          />
          {cancel}
        </>
      );
    case "paused":
      return (
        <>
          <IconButton
            size="sm"
            label={`Resume ${e.title}`}
            icon={<Play size={16} />}
            onClick={() => store.resume(e.key)}
          />
          {cancel}
        </>
      );
    case "failed":
      return (
        <>
          <IconButton
            size="sm"
            label={`Retry ${e.title}`}
            icon={<RotateCw size={16} />}
            onClick={() => store.retry(e.key)}
          />
          {remove}
        </>
      );
    case "done":
      return remove;
  }
}

function EntryRow({
  e,
  s,
  store,
  expandable = false,
  onPlay,
}: {
  e: DownloadEntry;
  s: DownloadSnapshot;
  store: DownloadStore;
  expandable?: boolean;
  onPlay?: ((tracks: Track[], start: number) => void) | undefined;
}) {
  const [open, setOpen] = useState(false);
  const play = (id?: number) => {
    void store
      .playable(e.key)
      .then((tracks) => {
        if (tracks.length)
          onPlay?.(
            tracks,
            Math.max(
              0,
              tracks.findIndex((t) => t.id === id),
            ),
          );
      })
      .catch((err: unknown) => store.problem(err));
  };
  const running = e.state === "downloading" || e.state === "paused" || e.state === "waiting";
  const total = entryTotal(e);
  return (
    <li className="app-dl-entry" data-state={e.state}>
      <Artwork src={artUrl(e.artworkId, 192)} seed={e.seed} alt="" className="app-dl-entry__art" />
      <div className="app-dl-entry__text">
        <span className="app-dl-entry__title">{e.title}</span>
        <span className="ta-tertiary">
          {kindLabel[e.kind]}
          {e.subtitle ? ` · ${e.subtitle}` : ""}
        </span>
        {running && (
          <Progress
            label={`${e.title} downloaded`}
            value={e.state === "waiting" ? 0 : total ? entryDone(e, s) / total : 0}
          />
        )}
        <span className="ta-secondary">{statusText(e, s)}</span>
        {e.failure && (
          <span className="app-dl-entry__failure ta-secondary">
            <CircleAlert size={14} aria-hidden="true" />
            {e.failure.reason}
          </span>
        )}
      </div>
      <div className="app-dl-entry__actions">
        {onPlay && e.tracks.some((t) => s.stored[t.id] !== undefined) && (
          <IconButton
            size="sm"
            label={`Play downloaded ${e.title}`}
            icon={<Play size={16} />}
            onClick={() => play()}
          />
        )}
        <EntryActions e={e} store={store} />
      </div>
      {expandable && (
        <div className="app-dl-entry__more">
          <Button
            size="sm"
            variant="ghost"
            icon={<ChevronDown size={16} />}
            aria-expanded={open}
            onClick={() => setOpen(!open)}
          >
            {open ? "Hide tracks" : "Show tracks"}
          </Button>
          {open && (
            <ul className="app-dl-tracks" aria-label={`Tracks in ${e.title}`}>
              {e.tracks.map((t) => {
                const stored = s.stored[t.id] !== undefined;
                return (
                  <li key={t.id}>
                    <span className="app-dl-tracks__play">
                      {stored && onPlay && (
                        <IconButton
                          size="sm"
                          label={`Play ${t.title}`}
                          icon={<Play size={14} />}
                          onClick={() => play(t.id)}
                        />
                      )}
                    </span>
                    <span className="app-dl-tracks__text">
                      <span>{t.title}</span>
                      <span className="ta-tertiary">{t.artist}</span>
                    </span>
                    <span className="ta-data ta-tertiary">
                      {stored ? formatSize(t.bytes) : "Not downloaded"}
                    </span>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      )}
    </li>
  );
}

/** The activity panel: downloads that are running, waiting, paused or failed. */
function Activity({ onManage }: { onManage: () => void }) {
  const store = useDownloadStore();
  const s = useDownloads();
  const active = s.entries.filter(isActive);
  return (
    <div className="app-dl-activity">
      {active.length === 0 ? (
        <p className="ta-secondary">Nothing is downloading.</p>
      ) : (
        <ul className="app-dl-list" aria-label="Downloads in progress">
          {active.map((e) => (
            <EntryRow key={e.key} e={e} s={s} store={store} />
          ))}
        </ul>
      )}
      <div className="app-dl-activity__actions">
        {active.length > 0 && (
          <Button
            variant="ghost"
            icon={s.paused ? <Play size={16} /> : <Pause size={16} />}
            onClick={() => store.setPaused(!s.paused)}
          >
            {s.paused ? "Resume all" : "Pause all"}
          </Button>
        )}
        <Button onClick={onManage}>Manage downloads</Button>
      </div>
    </div>
  );
}

/** The Library header's Downloads button: a ring while downloading, a dot when one failed. */
export function DownloadsButton() {
  const open = useOpenDownloads();
  const s = useDownloads();
  const progress = s.paused ? null : overallProgress(s);
  const failed = s.entries.some((e) => e.state === "failed");
  const running = s.entries.filter((e) => e.state !== "done" && e.state !== "failed").length;
  const label = [
    "Downloads",
    running ? `${running} downloading` : null,
    failed ? "one or more failed" : null,
  ]
    .filter(Boolean)
    .join(", ");
  const r = 13;
  const circumference = 2 * Math.PI * r;
  return (
    <IconButton
      label={label}
      aria-haspopup="dialog"
      className="app-dl-button"
      onClick={() => open?.()}
      icon={
        <span className="app-dl-button__icon">
          <Download size={18} />
          {progress !== null && (
            <svg viewBox="0 0 30 30" className="app-dl-button__ring" aria-hidden="true">
              <circle cx="15" cy="15" r={r} className="app-dl-button__track" />
              <circle
                cx="15"
                cy="15"
                r={r}
                className="app-dl-button__progress"
                strokeDasharray={circumference}
                strokeDashoffset={circumference * (1 - progress)}
              />
            </svg>
          )}
          {failed && <span className="app-dl-button__dot" />}
        </span>
      }
    />
  );
}

const sorts = [
  { value: "recent", label: "Recently downloaded" },
  { value: "name", label: "Name" },
  { value: "size", label: "Size" },
] as const;
type Sort = (typeof sorts)[number]["value"];

function sortEntries(entries: DownloadEntry[], sort: Sort) {
  const list = entries.slice();
  if (sort === "recent") return list.sort((a, b) => b.addedAt - a.addedAt);
  if (sort === "name")
    return list.sort((a, b) => a.title.localeCompare(b.title, undefined, { numeric: true }));
  return list.sort((a, b) => entryTotal(b) - entryTotal(a));
}

/** Manage downloads: storage, every entry, and removing them. */
export function DownloadsScreen({
  onPlay,
}: { onPlay?: (tracks: Track[], start: number) => void } = {}) {
  const store = useDownloadStore();
  const s = useDownloads();
  const [sort, setSort] = useState<Sort>("recent");
  const [confirm, setConfirm] = useState(false);
  const used = usedBytes(s);
  const limit = s.settings.limitBytes;
  return (
    <div className="app-downloads">
      <Head label="Library" title="Downloads" />
      {s.error && (
        <p role="alert" className="app-error">
          {s.error}
        </p>
      )}
      {s.waitingWifi && <p role="status">Waiting for Wi-Fi</p>}
      <section className="app-dl-storage" aria-label="Storage">
        <p>
          <span className="ta-data app-dl-storage__used">{formatSize(used)}</span>{" "}
          <span className="ta-secondary">
            used by downloads{limit !== null ? ` of your ${formatSize(limit)} limit` : ""}
          </span>
        </p>
        {limit !== null && <Progress label="Storage limit used" value={used / limit} />}
      </section>
      {s.entries.length === 0 ? (
        <EmptyState
          icon={<Download size={22} />}
          title="Nothing downloaded yet"
          body="Choose Download in the menu of any album, artist, folder or track: right-click it, long-press it, or use its ⋯ button."
        />
      ) : (
        <>
          <div className="app-toolbar">
            <p className="ta-secondary">
              <span className="ta-data">{s.entries.length.toLocaleString()}</span>{" "}
              {s.entries.length === 1 ? "download" : "downloads"}
            </p>
            <SelectField
              label="Sort by"
              className="app-order"
              value={sort}
              onChange={(e) => setSort(e.target.value as Sort)}
              options={[...sorts]}
            />
          </div>
          <ul className="app-dl-list" aria-label="Downloads">
            {sortEntries(s.entries, sort).map((e) => (
              <EntryRow key={e.key} e={e} s={s} store={store} expandable onPlay={onPlay} />
            ))}
          </ul>
          <Button variant="ghost" icon={<Trash2 size={16} />} onClick={() => setConfirm(true)}>
            Remove all downloads
          </Button>
        </>
      )}
      <Dialog
        open={confirm}
        onClose={() => setConfirm(false)}
        title="Remove all downloads?"
        actions={
          <>
            <Button onClick={() => setConfirm(false)}>Cancel</Button>
            <Button
              variant="primary"
              onClick={() => {
                store.removeAll();
                setConfirm(false);
              }}
            >
              Remove all
            </Button>
          </>
        }
      >
        <p>
          This removes {s.entries.length.toLocaleString()}{" "}
          {s.entries.length === 1 ? "download" : "downloads"} ({formatSize(used)}) from this device.
          Your library on the server isn&apos;t affected.
        </p>
      </Dialog>
    </div>
  );
}

const GB = 1_000_000_000;
const limits = [
  { value: "none", label: "No limit" },
  ...[5, 10, 25, 50].map((n) => ({ value: String(n * GB), label: `${n} GB` })),
];

/** Settings → Downloads. */
export function DownloadSettingsSection({
  android,
  onManage,
}: {
  android: boolean;
  onManage: () => void;
}) {
  const store = useDownloadStore();
  const { settings, entries, error } = useDownloads();
  const [collecting, setCollecting] = useState(false);
  async function downloadLibrary() {
    setCollecting(true);
    try {
      const tracks = new Map<number, Track>();
      for (const root of (await library.folders()).folders) {
        for (const track of await library.folderTracks(root)) tracks.set(track.id, track);
      }
      await store.add(
        {
          key: "library",
          kind: "library",
          title: "Entire library",
          subtitle: "",
          artworkId: null,
          seed: "library",
        },
        [...tracks.values()],
      );
    } catch (e) {
      store.problem(e);
    } finally {
      setCollecting(false);
    }
  }
  return (
    <Glass as="section" className="app-dl-settings" aria-label="Downloads">
      <h2 className="ta-title">Downloads</h2>
      <Button onClick={onManage} icon={<Download size={16} />}>
        Manage downloads
      </Button>
      <Button
        onClick={() => void downloadLibrary()}
        disabled={collecting || entries.some((e) => e.key === "library")}
      >
        {collecting ? "Reading library…" : "Download entire library"}
      </Button>
      {error && (
        <p role="alert" className="app-error">
          {error}
        </p>
      )}
      {android && (
        <Checkbox
          label="Download over Wi-Fi only"
          hint="Saves mobile data. Downloads wait until you're on Wi-Fi."
          checked={settings.wifiOnly}
          onChange={(e) => store.setSettings({ wifiOnly: e.target.checked })}
        />
      )}
      <SelectField
        label="Storage limit"
        value={settings.limitBytes === null ? "none" : String(settings.limitBytes)}
        onChange={(e) =>
          store.setSettings({
            limitBytes: e.target.value === "none" ? null : Number(e.target.value),
          })
        }
        options={limits}
      />
    </Glass>
  );
}
