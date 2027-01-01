/** Downloads: the Library button, the activity panel, the Manage page and its settings. */
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  ChevronDown,
  CircleAlert,
  Download,
  Pause,
  Pin,
  Play,
  Power,
  RotateCw,
  Trash2,
  X,
} from "lucide-react";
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
  Advanced,
} from "@tonearm/design";
import { artUrl, library, type Track } from "./bridge";
import {
  ActivityContext,
  useOpenDownloads,
  entryDone,
  entryTotal,
  formatSize,
  isActive,
  qualityChoices,
  useDownloadStore,
  useDownloads,
  usedBytes,
  type AudioQuality,
  type DownloadEntry,
  type DownloadSnapshot,
  type DownloadStore,
} from "./downloads";
import { Head } from "./screens";
import { useConnection } from "./connection";
import { KeepMaterials } from "./KeepMaterials";
import {
  DynamicActions,
  DynamicSettings,
  DynamicSummary,
  blockedText,
  dynamicEntries,
  qualityName,
  sourceNames,
} from "./DynamicDownloads";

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
  playlist: "Playlist",
  library: "Library",
  favourites: "Favourites",
  mix: "Mix",
};

/** Keep paused and power- or network-blocked rows out of the activity ring. */
const isRunning = (e: DownloadEntry, s: DownloadSnapshot) =>
  !s.paused &&
  (e.state === "downloading" ||
    (e.state === "waiting" &&
      !(e.dynamicSource ? s.dynamic?.blockedBy : s.waitingWifi || s.settings.offlineMode)));

/** Progress of everything still to download, 0–1, or null when nothing is. */
export function overallProgress(s: DownloadSnapshot): number | null {
  const running = s.entries.filter((e) => isRunning(e, s));
  if (!running.length) return null;
  const total = running.reduce((sum, e) => sum + entryTotal(e), 0);
  const done = running.reduce((sum, e) => sum + entryDone(e, s), 0);
  return total ? done / total : 0;
}

export function statusText(e: DownloadEntry, s: DownloadSnapshot): string {
  const sizes = `${formatSize(entryDone(e, s))} of ${formatSize(entryTotal(e))}`;
  switch (e.state) {
    case "waiting":
      if (e.dynamicSource) return blockedText(s) ?? "Waiting";
      return s.settings.offlineMode
        ? "Waiting to go online"
        : s.waitingWifi
          ? "Waiting for Wi-Fi"
          : "Waiting";
    case "downloading":
      return sizes;
    case "paused":
      return `Paused · ${sizes}`;
    case "failed": {
      // The native missing count excludes tracks whose old quality still plays.
      const n = (e.failure?.tracks ?? 0) + e.tracks.filter((t) => t.replacing).length;
      return `Couldn't download ${n} ${n === 1 ? "track" : "tracks"}`;
    }
    case "done": {
      const n = e.tracks.length;
      return `${n.toLocaleString()} ${n === 1 ? "track" : "tracks"} · ${formatSize(entryTotal(e))}`;
    }
  }
}

function EntryActions({ e, store }: { e: DownloadEntry; store: DownloadStore }) {
  // These files leave by themselves once their replacements are saved.
  if (e.dynamicSource === "previous") return null;
  const turnOff = e.dynamicSource && (
    <IconButton
      size="sm"
      label={`Turn off this source: ${sourceNames[e.dynamicSource]}`}
      icon={<Power size={16} />}
      onClick={() => store.remove(e.key)}
    />
  );
  const cancel = turnOff || (
    <IconButton
      size="sm"
      label={`Cancel downloading ${e.title}`}
      icon={<X size={16} />}
      onClick={() => store.remove(e.key)}
    />
  );
  const remove = turnOff || (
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
  const source = e.dynamicSource;
  const title = source ? sourceNames[source] : e.title;
  const detail = !source
    ? `${kindLabel[e.kind]}${e.subtitle ? ` · ${e.subtitle}` : ""}`
    : source === "previous"
      ? "Playable until the replacements are saved"
      : e.quality && qualityName(e.quality);
  const albumId = e.kind === "album" ? Number(e.key.split(":")[1]) : 0;
  return (
    <li className="app-dl-entry" data-state={e.state}>
      <Artwork src={artUrl(e.artworkId, 192)} seed={e.seed} alt="" className="app-dl-entry__art" />
      <div className="app-dl-entry__text">
        <span className="app-dl-entry__title">{title}</span>
        {detail && <span className="ta-tertiary">{detail}</span>}
        {running && (
          <Progress label={`${title} downloaded`} value={total ? entryDone(e, s) / total : 0} />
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
            label={`Play downloaded ${title}`}
            icon={<Play size={16} />}
            onClick={() => play()}
          />
        )}
        <EntryActions e={e} store={store} />
      </div>
      {expandable && (
        <div className="app-dl-entry__more">
          {albumId > 0 && <KeepMaterials albumId={albumId} title={e.title} />}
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
            <ul className="app-dl-tracks" aria-label={`Tracks in ${title}`}>
              {e.tracks.map((t) => {
                const stored = s.stored[t.id] !== undefined;
                const size = t.replacing
                  ? "Changing quality"
                  : stored
                    ? formatSize(t.bytes)
                    : "Not downloaded";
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
                      <span className="ta-tertiary">
                        {[t.artist, source && size].filter(Boolean).join(" · ")}
                      </span>
                    </span>
                    {source ? (
                      <Button
                        size="sm"
                        variant="ghost"
                        icon={<Pin size={14} />}
                        aria-label={`Keep ${t.title} offline`}
                        onClick={() =>
                          void store.pinDynamic(t.id).catch((err: unknown) => store.problem(err))
                        }
                      >
                        Keep offline
                      </Button>
                    ) : (
                      <span className="ta-data ta-tertiary">{size}</span>
                    )}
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
  const active = s.entries.filter((e) => isActive(e) && !e.dynamicSource);
  const rotating = dynamicEntries(s).filter(isActive);
  return (
    <div className="app-dl-activity">
      {active.length + rotating.length === 0 && (
        <p className="ta-secondary">
          {s.paused ? "Downloads are paused." : "Nothing is downloading."}
        </p>
      )}
      {active.length > 0 && (
        <ul className="app-dl-list" aria-label="Downloads in progress">
          {active.map((e) => (
            <EntryRow key={e.key} e={e} s={s} store={store} />
          ))}
        </ul>
      )}
      {rotating.length > 0 && (
        <section aria-labelledby="dynamic-activity">
          <h3 id="dynamic-activity" className="ta-label">
            Dynamic downloads
          </h3>
          <ul className="app-dl-list" aria-label="Dynamic downloads in progress">
            {rotating.map((e) => (
              <EntryRow key={e.key} e={e} s={s} store={store} />
            ))}
          </ul>
        </section>
      )}
      <div className="app-dl-activity__actions">
        {(s.paused || active.length + rotating.length > 0) && (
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
  const running = s.entries.filter((e) => isRunning(e, s)).length;
  const label = [
    "Downloads",
    running ? `${running} downloading` : null,
    failed ? "one or more failed" : null,
  ]
    .filter(Boolean)
    .join(", ");
  // The ring closes into a tick once everything has arrived.
  const busy = progress !== null;
  const [was, setWas] = useState(busy);
  const [done, setDone] = useState(false);
  if (was !== busy) {
    setWas(busy);
    setDone(was && !s.paused && !failed);
  }
  useEffect(() => {
    if (!done) return;
    const timer = setTimeout(() => setDone(false), 2000);
    return () => clearTimeout(timer);
  }, [done]);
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
          {done ? (
            <svg viewBox="0 0 24 24" className="app-dl-button__tick">
              <path d="m6 12.5 4 4 8-9" pathLength={1} />
            </svg>
          ) : (
            <Download size={18} />
          )}
          {(progress !== null || done) && (
            <svg viewBox="0 0 30 30" className="app-dl-button__ring" aria-hidden="true">
              <circle cx="15" cy="15" r={r} className="app-dl-button__track" />
              <circle
                cx="15"
                cy="15"
                r={r}
                className="app-dl-button__progress"
                strokeDasharray={circumference}
                strokeDashoffset={circumference * (1 - (progress ?? 1))}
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
  android = false,
}: { onPlay?: (tracks: Track[], start: number) => void; android?: boolean } = {}) {
  const store = useDownloadStore();
  const s = useDownloads();
  const [sort, setSort] = useState<Sort>("recent");
  const [confirm, setConfirm] = useState(false);
  const used = usedBytes(s);
  const limit = s.settings.limitBytes;
  const manual = s.entries.filter((e) => !e.dynamicSource);
  const rotating = dynamicEntries(s);
  const rotation = !!s.dynamic?.policy || rotating.length > 0;
  return (
    <div className="app-downloads">
      <Head label="Library" title="Downloads" />
      {s.error && (
        <p role="alert" className="app-error">
          {s.error}
        </p>
      )}
      {s.syncError && (
        <p role="alert" className="app-error">
          {s.syncError}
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
      {rotation && (
        <section className="app-dyn-group" aria-labelledby="dynamic-group">
          <h2 id="dynamic-group" className="ta-title">
            Dynamic downloads
          </h2>
          <DynamicSummary s={s} />
          {s.dynamic && <DynamicActions android={android} />}
          {rotating.length > 0 && (
            <ul className="app-dl-list" aria-label="Dynamic downloads">
              {rotating.map((e) => (
                <EntryRow key={e.key} e={e} s={s} store={store} expandable onPlay={onPlay} />
              ))}
            </ul>
          )}
          {manual.length > 0 && <h2 className="ta-title">Manual downloads</h2>}
        </section>
      )}
      {manual.length === 0 ? (
        !rotation && (
          <EmptyState
            icon={<Download size={22} />}
            title="Nothing downloaded yet"
            body="Choose Download in the menu of any album, artist, folder or track: right-click it, long-press it, or use its ⋯ button."
          />
        )
      ) : (
        <>
          <div className="app-toolbar">
            <p className="ta-secondary">
              <span className="ta-data">{manual.length.toLocaleString()}</span>{" "}
              {manual.length === 1 ? "download" : "downloads"}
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
            {sortEntries(manual, sort).map((e) => (
              <EntryRow key={e.key} e={e} s={s} store={store} expandable onPlay={onPlay} />
            ))}
          </ul>
        </>
      )}
      {s.entries.length > 0 && (
        <Button variant="ghost" icon={<Trash2 size={16} />} onClick={() => setConfirm(true)}>
          Remove all downloads
        </Button>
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
          This removes{" "}
          {manual.length > 0 &&
            `${manual.length.toLocaleString()} ${manual.length === 1 ? "download" : "downloads"}`}
          {manual.length > 0 && rotation && " and "}
          {rotation && "all dynamic downloads"} ({formatSize(used)}) from this device.
          {rotation && " Dynamic downloads are turned off."} Your library on the server isn&apos;t
          affected.
        </p>
      </Dialog>
    </div>
  );
}

const GB = 1_000_000_000;
const limitLabel = (gb: number) => (gb >= 1000 ? `${gb / 1000} TB` : `${gb} GB`);
export const storageLimits = [
  { value: "none", label: "No limit" },
  ...[1, 2, 5, 10, 20, 50, 100, 250, 500, 1000].map((gb) => ({
    value: String(gb * GB),
    label: limitLabel(gb),
  })),
];

/** Every track in the server's library, folder by folder; stops early when `cancelled`. */
async function libraryTracks(cancelled: () => boolean): Promise<Track[] | null> {
  const tracks = new Map<number, Track>();
  for (const root of (await library.folders()).folders) {
    if (cancelled()) return null;
    for (const track of await library.folderTracks(root)) tracks.set(track.id, track);
  }
  return cancelled() ? null : [...tracks.values()];
}

type LibraryStep =
  { kind: "idle" } | { kind: "reading" } | { kind: "confirm"; tracks: Track[] } | { kind: "stop" };

function StreamingSettings({ android }: { android: boolean }) {
  const store = useDownloadStore();
  const { settings, cacheUsed = 0 } = useDownloads();
  const [clearing, setClearing] = useState(false);
  return (
    <Glass as="section" className="app-dl-settings" aria-labelledby="streaming-quality-title">
      <h2 className="ta-title" id="streaming-quality-title">
        Streaming and offline playback
      </h2>
      <Checkbox
        label="Offline mode"
        checked={settings.offlineMode ?? false}
        hint="Show downloads and music on this device. Pause server requests and downloads until you go online."
        onChange={(e) => store.setSettings({ offlineMode: e.target.checked })}
      />
      <SelectField
        label={android ? "Wi-Fi streaming quality" : "Streaming quality"}
        options={qualityChoices}
        hint="For files on your server. MP3 uses less data and requires FFmpeg."
        value={settings.streamQuality ?? "original"}
        onChange={(e) => store.setSettings({ streamQuality: e.target.value as AudioQuality })}
      />
      {android && (
        <SelectField
          label="Mobile data quality"
          options={qualityChoices}
          value={settings.mobileQuality ?? "original"}
          onChange={(e) => store.setSettings({ mobileQuality: e.target.value as AudioQuality })}
        />
      )}
      <Advanced>
        <SelectField
          label="Streaming cache"
          hint={`${formatSize(cacheUsed)} used. Older streams are removed first. Downloads stay on this device.`}
          value={String(settings.cacheBytes ?? GB)}
          options={[
            { value: "0", label: "Off" },
            { value: "250000000", label: "250 MB" },
            { value: "500000000", label: "500 MB" },
            ...storageLimits.slice(1, 7),
          ]}
          onChange={(e) => store.setSettings({ cacheBytes: Number(e.target.value) })}
        />
        <Checkbox
          label="Prefetch the following track"
          hint={
            android
              ? "On Wi-Fi, cache one more track after the next song."
              : "Cache one more track after the next song."
          }
          disabled={settings.cacheBytes === 0}
          checked={settings.cacheBytes !== 0 && (settings.prefetch ?? true)}
          onChange={(e) => store.setSettings({ prefetch: e.target.checked })}
        />
        <Button size="sm" variant="ghost" disabled={!cacheUsed} onClick={() => setClearing(true)}>
          Clear streaming cache…
        </Button>
      </Advanced>
      <Dialog
        open={clearing}
        onClose={() => setClearing(false)}
        title="Clear streaming cache?"
        actions={
          <>
            <Button onClick={() => setClearing(false)}>Cancel</Button>
            <Button
              variant="primary"
              onClick={() => {
                store.clearCache();
                setClearing(false);
              }}
            >
              Clear cache
            </Button>
          </>
        }
      >
        <p>This frees up {formatSize(cacheUsed)}. Your downloads stay available offline.</p>
      </Dialog>
    </Glass>
  );
}

/** Settings → Downloads. */
export function DownloadSettingsSection({
  android,
  onManage,
}: {
  android: boolean;
  onManage: () => void;
}) {
  const store = useDownloadStore();
  const s = useDownloads();
  const { settings, entries, error } = s;
  const connection = useConnection();
  const offline = !!settings.offlineMode || connection.status === "offline";
  const [syncing, setSyncing] = useState(false);
  const sync = async () => {
    setSyncing(true);
    try {
      await store.sync();
    } catch (e) {
      store.problem(e);
    } finally {
      setSyncing(false);
    }
  };
  useEffect(() => {
    if (store.account) void store.refresh();
  }, [store]);
  const [step, setStep] = useState<LibraryStep>({ kind: "idle" });
  const reading = useRef(0);
  const whole = entries.find((e) => e.key === "library");
  const used = usedBytes(s);

  async function readLibrary() {
    const run = ++reading.current;
    setStep({ kind: "reading" });
    try {
      const tracks = await libraryTracks(() => reading.current !== run);
      if (tracks && reading.current === run) setStep({ kind: "confirm", tracks });
    } catch (e) {
      if (reading.current === run) {
        store.problem(e);
        setStep({ kind: "idle" });
      }
    }
  }
  const cancelReading = () => {
    reading.current += 1;
    setStep({ kind: "idle" });
  };
  const start = (tracks: Track[]) => {
    setStep({ kind: "idle" });
    store
      .add(
        {
          key: "library",
          kind: "library",
          title: "Entire library",
          subtitle: "",
          artworkId: null,
          seed: "library",
        },
        tracks,
      )
      .catch((e: unknown) => store.problem(e));
  };
  const total = whole ? entryTotal(whole) : 0;
  const converting = settings.downloadQuality && settings.downloadQuality !== "original";
  const confirmBytes =
    step.kind === "confirm"
      ? step.tracks.reduce(
          (sum, t) =>
            sum +
            (converting && t.durationMs
              ? (t.durationMs * Number(settings.downloadQuality)) / 8 + 4096
              : t.fileSize),
          0,
        )
      : 0;
  const limit = settings.limitBytes;

  return (
    <div className="app-stacks">
      <StreamingSettings android={android} />
      <Glass as="section" className="app-dl-settings" aria-labelledby="downloads-title">
        <h2 id="downloads-title" className="ta-title">
          Downloads
        </h2>
        <p className="ta-secondary">
          <span className="ta-data">{formatSize(used)}</span> used on this device
          {limit !== null ? ` of your ${formatSize(limit)} limit` : ""}.
        </p>
        <Button onClick={onManage} icon={<Download size={16} />}>
          Manage downloads
        </Button>

        <SelectField
          label="Download quality"
          options={qualityChoices}
          hint="Applies to new downloads. Existing collections keep their quality when they sync."
          value={settings.downloadQuality ?? "original"}
          onChange={(e) => store.setSettings({ downloadQuality: e.target.value as AudioQuality })}
        />
        <p className="ta-secondary">
          Downloaded folders include new tracks and subfolders automatically. Albums, artists,
          playlists, favourite tracks and mixes also stay up to date.
        </p>
        {(s.dynamic?.policy || entries.some((e) => e.kind !== "track")) && (
          <Button
            size="sm"
            icon={<RotateCw size={16} />}
            disabled={offline || s.paused || syncing}
            onClick={() => void sync()}
          >
            {syncing ? "Syncing…" : "Sync downloads now"}
          </Button>
        )}
        {s.syncError && (
          <p role="alert" className="app-error">
            {s.syncError}
          </p>
        )}
        <DynamicSettings android={android} />
        <div className="app-dl-library">
          <h3 className="ta-label">Entire library</h3>
          {whole && whole.state !== "done" ? (
            <>
              <Progress
                label="Entire library downloaded"
                value={whole.state === "waiting" || !total ? 0 : entryDone(whole, s) / total}
              />
              <span className="ta-secondary">{statusText(whole, s)}</span>
              <div className="app-dl-library__actions">
                {whole.state === "paused" ? (
                  <Button
                    size="sm"
                    icon={<Play size={16} />}
                    onClick={() => store.resume("library")}
                  >
                    Resume
                  </Button>
                ) : whole.state === "failed" ? (
                  <Button
                    size="sm"
                    icon={<RotateCw size={16} />}
                    onClick={() => store.retry("library")}
                  >
                    Try again
                  </Button>
                ) : (
                  <Button
                    size="sm"
                    icon={<Pause size={16} />}
                    onClick={() => store.pause("library")}
                  >
                    Pause
                  </Button>
                )}
                <Button
                  size="sm"
                  variant="ghost"
                  icon={<X size={16} />}
                  onClick={() => setStep({ kind: "stop" })}
                >
                  Stop downloading
                </Button>
              </div>
            </>
          ) : whole ? (
            <span className="ta-secondary">
              Downloaded · {statusText(whole, s)}. Remove it in Manage downloads.
            </span>
          ) : step.kind === "reading" ? (
            <div className="app-dl-library__actions">
              <span className="ta-secondary" role="status">
                Reading the library…
              </span>
              <Button size="sm" variant="ghost" icon={<X size={16} />} onClick={cancelReading}>
                Cancel
              </Button>
            </div>
          ) : (
            <>
              <span className="ta-secondary">
                Saves every track on the server to this device, to play without a connection.
              </span>
              <Button
                icon={<Download size={16} />}
                disabled={offline}
                onClick={() => void readLibrary()}
              >
                Download entire library…
              </Button>
            </>
          )}
        </div>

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
          hint="New downloads that don't fit are refused. What's saved stays."
          value={limit === null ? "none" : String(limit)}
          onChange={(e) =>
            store.setSettings({
              limitBytes: e.target.value === "none" ? null : Number(e.target.value),
            })
          }
          options={storageLimits}
        />

        <Dialog
          open={step.kind === "confirm"}
          onClose={() => setStep({ kind: "idle" })}
          title="Download the entire library?"
          actions={
            <>
              <Button onClick={() => setStep({ kind: "idle" })}>Cancel</Button>
              <Button
                variant="primary"
                onClick={() => {
                  if (step.kind === "confirm") start(step.tracks);
                }}
              >
                Download library
              </Button>
            </>
          }
        >
          {step.kind === "confirm" && (
            <p>
              <span className="ta-data">{step.tracks.length.toLocaleString()}</span>{" "}
              {step.tracks.length === 1 ? "track" : "tracks"} (
              <span className="ta-data">
                {converting ? "about " : ""}
                {formatSize(confirmBytes)}
              </span>
              ) will be saved on this device. Tracks you already downloaded aren&apos;t downloaded
              again.
              {limit !== null && confirmBytes > limit
                ? ` That's more than your ${formatSize(limit)} storage limit, so it will stop when the limit is reached.`
                : ""}
              {android && settings.wifiOnly ? " It downloads over Wi-Fi only." : ""}
            </p>
          )}
        </Dialog>
        <Dialog
          open={step.kind === "stop"}
          onClose={() => setStep({ kind: "idle" })}
          title="Stop downloading the library?"
          actions={
            <>
              <Button onClick={() => setStep({ kind: "idle" })}>Keep downloading</Button>
              <Button
                variant="primary"
                onClick={() => {
                  store.remove("library");
                  setStep({ kind: "idle" });
                }}
              >
                Stop and remove
              </Button>
            </>
          }
        >
          <p>
            Tracks it already saved are removed, unless another download uses them. To keep them,
            pause instead.
          </p>
        </Dialog>
      </Glass>
    </div>
  );
}
