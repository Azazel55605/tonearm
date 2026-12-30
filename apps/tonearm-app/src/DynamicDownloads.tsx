/** Dynamic downloads: rotating music within a storage budget. The settings, the preview and turning it off. */
import { useEffect, useId, useRef, useState } from "react";
import { ChevronDown, Pencil, Power, RefreshCw } from "lucide-react";
import { Button, Checkbox, Dialog, Progress, Segmented, SelectField } from "@tonearm/design";
import { errorText } from "./bridge";
import {
  formatSize,
  qualityChoices,
  useDownloadStore,
  useDownloads,
  type AudioQuality,
  type DownloadEntry,
  type DownloadSnapshot,
  type DynamicChange,
  type DynamicPolicy,
  type DynamicPreview,
  type DynamicSource,
  type DynamicState,
} from "./downloads";

const SOURCES: { id: DynamicSource; hint: string }[] = [
  { id: "favourites", hint: "Your favourites, latest first" },
  { id: "frequent", hint: "Most played in the last 90 days" },
  { id: "recent", hint: "New in the server library" },
  { id: "discovery", hint: "Up to 30 picks, new each day" },
];

export const sourceNames: Record<DynamicSource | "previous", string> = {
  recent: "Recently added",
  favourites: "Favourite tracks",
  frequent: "Frequently played",
  discovery: "Discovery",
  previous: "Previous downloads",
};

export const qualityName = (quality: AudioQuality) =>
  qualityChoices.find((q) => q.value === quality)?.label ?? quality;

const tracksText = (n: number) => `${n.toLocaleString()} ${n === 1 ? "track" : "tracks"}`;

/** Rotating entries by source, with the files they replace last. */
export function dynamicEntries(s: DownloadSnapshot): DownloadEntry[] {
  const order = [...SOURCES.map((x) => x.id), "previous" as const];
  return order.flatMap((source) => s.entries.filter((e) => e.dynamicSource === source));
}

const blockedTexts: Record<NonNullable<DynamicState["blockedBy"]>, string> = {
  paused: "Waiting for paused downloads to resume",
  offline: "Waiting to go online",
  wifi: "Waiting for Wi-Fi",
  unmetered: "Waiting for an unmetered connection",
  charging: "Waiting until this device is charging",
  background: "Waiting. Reopen Tonearm to continue",
};

/** Why rotating downloads wait, or null when nothing holds them back. */
export const blockedText = (s: DownloadSnapshot) =>
  s.dynamic?.blockedBy ? blockedTexts[s.dynamic.blockedBy] : null;

/** What dynamic downloads are doing now, for an enabled policy. */
export function dynamicStatus(s: DownloadSnapshot): string {
  const { dynamic } = s;
  if (!dynamic?.policy) return "Off";
  if (dynamic.refreshing) return "Choosing tracks…";
  const entries = dynamicEntries(s).filter((e) => e.dynamicSource !== "previous");
  const pending = dynamic.updatedAt === null || entries.some((e) => e.state !== "done");
  if (!pending) {
    if (dynamic.error) return "Couldn't refresh dynamic downloads";
    if (dynamic.budgetBytes === 0) return "No space left within the download limit";
    return entries.length ? "Up to date" : "No tracks selected yet";
  }
  const blocked = blockedText(s);
  if (blocked) return blocked;
  if (entries.some((e) => e.state === "downloading")) return "Downloading";
  if (entries.some((e) => e.state === "failed")) return "Some tracks couldn't be downloaded";
  if (entries.length && entries.every((e) => e.state === "done" || e.state === "paused"))
    return "Paused";
  return dynamic.updatedAt === null ? "Waiting to choose tracks" : "Waiting to download";
}

/** Storage, state and problems of an enabled policy. */
export function DynamicSummary({ s }: { s: DownloadSnapshot }) {
  const d = s.dynamic;
  if (!d?.policy) return null;
  const wanted = d.policy.budgetBytes;
  return (
    <div className="app-dyn-summary">
      <p>
        <span className="ta-data">{formatSize(d.storedBytes)}</span>{" "}
        <span className="ta-secondary">of {formatSize(wanted)} used automatically</span>
      </p>
      <Progress label="Dynamic download storage used" value={d.storedBytes / wanted} />
      <p className="ta-secondary">{dynamicStatus(s)}</p>
      {d.budgetBytes < wanted && (
        <p className="ta-secondary">
          Your storage limit leaves {formatSize(d.budgetBytes)} for these, because manual downloads
          come first.
        </p>
      )}
      {d.spaceLimited && (
        <p className="ta-secondary">
          This device is low on storage, so fewer tracks fit
          {d.freeBytes === null ? "" : ` (${formatSize(d.freeBytes)} free)`}.
        </p>
      )}
      {d.error && d.error !== s.syncError && (
        <p role="alert" className="app-error">
          {d.error}
        </p>
      )}
    </div>
  );
}

// Editor ----------------------------------------------------------------------

const GB = 1_000_000_000;
const budgets = [0.5, 1, 2, 5, 10, 20, 50, 100, 250].map((gb) => gb * GB);
const budgetLabel = (bytes: number) =>
  bytes >= GB && bytes % GB === 0 ? `${bytes / GB} GB` : formatSize(bytes);

interface Draft extends Omit<DynamicPolicy, "sources"> {
  discoveryMode: NonNullable<DynamicPolicy["discoveryMode"]>;
  on: Record<DynamicSource, boolean>;
  /** Kept while a source is off, so turning it back on restores the choice. */
  quality: Record<DynamicSource, AudioQuality>;
}

function draftOf(policy: DynamicPolicy | null, quality: AudioQuality, android: boolean): Draft {
  // Desktops often can't tell what a connection costs, so only phones start restricted.
  const from: DynamicPolicy = policy ?? {
    budgetBytes: 2 * GB,
    sources: { favourites: quality, recent: quality },
    network: android ? "unmetered" : "any",
    chargingOnly: android,
  };
  const each = <T,>(f: (id: DynamicSource) => T) =>
    Object.fromEntries(SOURCES.map(({ id }) => [id, f(id)])) as Record<DynamicSource, T>;
  return {
    budgetBytes: from.budgetBytes,
    network: from.network,
    chargingOnly: from.chargingOnly,
    discoveryMode: from.discoveryMode ?? "forYou",
    on: each((id) => from.sources[id] !== undefined),
    quality: each((id) => from.sources[id] ?? quality),
  };
}

const policyOf = ({ on, quality, ...rest }: Draft): DynamicPolicy => ({
  ...rest,
  sources: Object.fromEntries(
    SOURCES.filter(({ id }) => on[id]).map(({ id }) => [id, quality[id]]),
  ),
});

const previewHelp: Record<string, string> = {
  paused: "Downloads are paused. Resume them to see a preview.",
  offline: "Offline mode is on. Go online to see a preview.",
  wifi: "Connect to Wi-Fi to see a preview.",
  unmetered: "Connect to an unmetered network to see a preview, or allow another network.",
  background: "Reopen Tonearm to see a preview.",
};
/** The native side names the closed gate in brackets; anything else is already readable. */
function previewProblem(e: unknown) {
  const text = errorText(e);
  return previewHelp[/are waiting \((\w+)\)/.exec(text)?.[1] ?? ""] ?? text;
}

/** Loads previews one at a time; a result for an older request is dropped. */
function usePreview() {
  const store = useDownloadStore();
  const latest = useRef(0);
  const [state, setState] = useState<{
    busy: boolean;
    data: DynamicPreview | null;
    error: string | null;
  }>({ busy: false, data: null, error: null });
  const clear = () => {
    latest.current += 1;
    setState({ busy: false, data: null, error: null });
  };
  const load = async (policy: DynamicPolicy | null) => {
    const token = ++latest.current;
    setState({ busy: true, data: null, error: null });
    try {
      const data = await store.previewDynamic(policy);
      if (token === latest.current) setState({ busy: false, data, error: null });
    } catch (e) {
      if (token === latest.current) setState({ busy: false, data: null, error: previewProblem(e) });
    }
  };
  useEffect(
    () => () => {
      latest.current += 1;
    },
    [],
  );
  return { ...state, load, clear };
}

const PAGE = 50;

function ChangeList({ label, items }: { label: string; items: DynamicChange[] }) {
  const [open, setOpen] = useState(false);
  const [shown, setShown] = useState(PAGE);
  const id = useId();
  if (!items.length) return <p>{label}</p>;
  return (
    <div>
      <button
        type="button"
        className="app-dyn-changes"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen(!open)}
      >
        <span>{label}</span>
        <ChevronDown size={16} aria-hidden="true" />
      </button>
      <div id={id} hidden={!open}>
        {open && (
          <>
            <ul className="app-dyn-list" aria-label={label}>
              {items.slice(0, shown).map((t) => (
                <li key={`${t.source}:${t.id}`}>
                  <span>
                    {t.title}
                    {t.artist && <span className="ta-tertiary"> · {t.artist}</span>}
                  </span>
                  <span className="ta-tertiary">
                    {sourceNames[t.source]} · {qualityName(t.quality)} · {formatSize(t.bytes)}
                  </span>
                </li>
              ))}
            </ul>
            {items.length > shown && (
              <Button size="sm" variant="ghost" onClick={() => setShown(shown + PAGE)}>
                Show more
              </Button>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function PreviewResult({ p, policy }: { p: DynamicPreview; policy: DynamicPolicy }) {
  return (
    <div className="app-dyn-preview">
      <p>{p.kept === 1 ? "1 track stays as it is" : `${tracksText(p.kept)} stay as they are`}</p>
      <ChangeList
        label={
          p.add.length
            ? `${tracksText(p.add.length)} to download · ${formatSize(p.downloadBytes)}`
            : "Nothing to download"
        }
        items={p.add}
      />
      <ChangeList
        label={
          p.remove.length
            ? `${tracksText(p.remove.length)} to remove · frees ${formatSize(p.reclaimBytes)}`
            : "Nothing to remove"
        }
        items={p.remove}
      />
      <dl className="app-dyn-sources">
        {SOURCES.filter(({ id }) => policy.sources[id] !== undefined).map(({ id }) => {
          const use = p.sources[id] ?? { tracks: 0, bytes: 0 };
          return (
            <div key={id}>
              <dt>{sourceNames[id]}</dt>
              <dd className="ta-secondary">
                {use.tracks ? `${tracksText(use.tracks)} · ${formatSize(use.bytes)}` : "No tracks"}
              </dd>
            </div>
          );
        })}
      </dl>
      {p.blockedBy === "lowSpace" ? (
        <p role="alert">
          There isn&apos;t enough free storage to replace these tracks. Only{" "}
          {formatSize(p.freeBytes)} is free, and {formatSize(p.reserveBytes)} always stays free.
          Free some space first.
        </p>
      ) : p.spaceLimited ? (
        <p>
          This device has {formatSize(p.freeBytes)} free, so fewer tracks fit.{" "}
          {formatSize(p.reserveBytes)} always stays free.
        </p>
      ) : (
        p.budgetBytes < policy.budgetBytes && (
          <p>
            Your storage limit lowers the budget. Manual downloads and album extras take{" "}
            {formatSize(p.pinnedBytes)} of it first.
          </p>
        )
      )}
      <p className="ta-tertiary">Sizes are estimates. The tracks are chosen again when you save.</p>
    </div>
  );
}

function DynamicEditor({
  open,
  android,
  onClose,
}: {
  open: boolean;
  android: boolean;
  onClose: () => void;
}) {
  const store = useDownloadStore();
  const { settings, dynamic } = useDownloads();
  const saved = dynamic?.policy ?? null;
  const [draft, setDraft] = useState(() =>
    draftOf(saved, settings.downloadQuality ?? "original", android),
  );
  const preview = usePreview();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const change = (patch: Partial<Draft>) => {
    setDraft({ ...draft, ...patch });
    setError(null);
    preview.clear();
  };
  const policy = policyOf(draft);
  const empty = Object.keys(policy.sources).length === 0;
  const unchanged =
    saved !== null &&
    JSON.stringify(policyOf(draftOf(saved, "original", android))) === JSON.stringify(policy);
  const releases =
    saved !== null &&
    (policy.budgetBytes < saved.budgetBytes ||
      SOURCES.some(({ id }) => saved.sources[id] !== undefined && !draft.on[id]));
  const choices = budgets.includes(draft.budgetBytes)
    ? budgets
    : [...budgets, draft.budgetBytes].sort((a, b) => a - b);
  const limit = settings.limitBytes;

  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      await store.setDynamic(policy);
      onClose();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Dynamic downloads"
      className="app-dyn-sheet"
      variant="sheet"
      swipeToClose
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            disabled={empty || unchanged || saving}
            onClick={() => void save()}
          >
            {saving ? "Saving…" : saved ? "Save changes" : "Turn on"}
          </Button>
        </>
      }
    >
      <div className="app-dyn-editor">
        <SelectField
          label="Storage budget"
          hint={`Older picks make room for new ones. Manual downloads come first.${
            limit !== null && limit < draft.budgetBytes
              ? ` Your ${formatSize(limit)} storage limit still applies.`
              : ""
          }`}
          value={String(draft.budgetBytes)}
          options={choices.map((b) => ({ value: String(b), label: budgetLabel(b) }))}
          onChange={(e) => change({ budgetBytes: Number(e.target.value) })}
        />
        <section aria-labelledby="dynamic-sources">
          <h3 id="dynamic-sources" className="ta-label">
            Music to keep on this device
          </h3>
          {SOURCES.map(({ id, hint }) => (
            <div key={id} className="app-dyn-source">
              <Checkbox
                label={sourceNames[id]}
                hint={hint}
                checked={draft.on[id]}
                onChange={(e) => change({ on: { ...draft.on, [id]: e.target.checked } })}
              />
              {draft.on[id] && (
                <SelectField
                  label={`Quality of ${sourceNames[id]}`}
                  hideLabel
                  value={draft.quality[id]}
                  options={qualityChoices}
                  onChange={(e) =>
                    change({
                      quality: { ...draft.quality, [id]: e.target.value as AudioQuality },
                    })
                  }
                />
              )}
              {id === "discovery" && draft.on.discovery && (
                <Segmented
                  label="Discovery picks"
                  value={draft.discoveryMode}
                  options={[
                    { value: "forYou", label: "For you" },
                    { value: "unheard", label: "Unheard" },
                    { value: "rediscover", label: "Rediscover" },
                  ]}
                  onChange={(discoveryMode) => change({ discoveryMode })}
                />
              )}
            </div>
          ))}
          <p className="ta-secondary">
            {empty
              ? "Choose at least one source."
              : "MP3 takes less space and needs FFmpeg on the server."}
          </p>
        </section>
        <SelectField
          label="Download over"
          hint={
            <>
              {draft.network === "wifi"
                ? "Wi-Fi can still be metered, such as a phone hotspot."
                : draft.network === "unmetered"
                  ? "Includes Ethernet. Waits if this device can't tell whether the connection is metered."
                  : "Includes mobile data where available."}
              {android && settings.wifiOnly && draft.network !== "wifi"
                ? " “Download over Wi-Fi only” is on in Settings, so Wi-Fi is required too."
                : ""}
            </>
          }
          value={draft.network}
          options={[
            { value: "any", label: "Any network" },
            { value: "wifi", label: "Wi-Fi only" },
            { value: "unmetered", label: "Unmetered networks only" },
          ]}
          onChange={(e) => change({ network: e.target.value as DynamicPolicy["network"] })}
        />
        <Checkbox
          label="Only while charging"
          checked={draft.chargingOnly}
          onChange={(e) => change({ chargingOnly: e.target.checked })}
        />
        <section className="app-dyn-result" aria-label="Preview" aria-busy={preview.busy}>
          <Button
            size="sm"
            icon={<RefreshCw size={16} />}
            disabled={empty || preview.busy}
            onClick={() => void preview.load(policy)}
          >
            {preview.busy ? "Loading preview…" : "Preview changes"}
          </Button>
          <div role="status">
            {preview.error && (
              <p>
                {preview.error} You can still save. Tracks are chosen once everything they wait for
                is ready.
              </p>
            )}
            {preview.data && (
              <p>
                <span className="ta-data">{formatSize(preview.data.plannedBytes)}</span>{" "}
                <span className="ta-secondary">
                  in total, of {formatSize(preview.data.budgetBytes)} available for dynamic
                  downloads
                </span>
              </p>
            )}
          </div>
          {preview.data && <PreviewResult p={preview.data} policy={policy} />}
        </section>
        {releases && (
          <p>
            Saving can remove automatic copies right away. Manual downloads stay on this device.
          </p>
        )}
        {error && (
          <p role="alert" className="app-error">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}

function TurnOff({ open, onClose }: { open: boolean; onClose: () => void }) {
  const store = useDownloadStore();
  const s = useDownloads();
  // Undefined while it loads. Without a preview the size on this device still says enough.
  const [data, setData] = useState<DynamicPreview | null>();
  const busy = data === undefined;
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Mounted afresh for each opening, so this asks once.
  useEffect(() => {
    let live = true;
    store.previewDynamic(null).then(
      (preview) => live && setData(preview),
      () => live && setData(null),
    );
    return () => {
      live = false;
    };
  }, [store]);
  const off = async () => {
    setSaving(true);
    setError(null);
    try {
      await store.setDynamic(null);
      onClose();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  };
  const bytes = data?.reclaimBytes ?? s.dynamic?.storedBytes ?? 0;
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Turn off dynamic downloads?"
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={saving || busy} onClick={() => void off()}>
            Turn off
          </Button>
        </>
      }
    >
      <p>
        {busy
          ? "Checking what will be removed…"
          : data && !data.remove.length
            ? "No automatic copies are saved yet, so nothing is removed."
            : `This removes ${data ? `${data.remove.length.toLocaleString()} automatic ${data.remove.length === 1 ? "copy" : "copies"}` : "the automatic copies"} (${formatSize(bytes)}) from this device.`}{" "}
        Manual downloads stay. To save a track for good, choose Keep offline in its menu first.
      </p>
      {error && (
        <p role="alert" className="app-error">
          {error}
        </p>
      )}
    </Dialog>
  );
}

/** Opens the editor or asks before turning the feature off. */
export function DynamicActions({ android }: { android: boolean }) {
  const { account } = useDownloadStore();
  const on = !!useDownloads().dynamic?.policy;
  // A new number starts a fresh draft, while closing keeps the dialog mounted to restore focus.
  const [dialog, setDialog] = useState<{ kind: "edit" | "off"; open: boolean; run: number }>({
    kind: "edit",
    open: false,
    run: 0,
  });
  const show = (kind: "edit" | "off") => setDialog({ kind, open: true, run: dialog.run + 1 });
  const close = () => setDialog((d) => ({ ...d, open: false }));
  const key = `${account}:${dialog.run}`;
  return (
    <>
      <div className="app-dl-library__actions">
        <Button size="sm" icon={<Pencil size={16} />} onClick={() => show("edit")}>
          {on ? "Edit dynamic downloads…" : "Set up dynamic downloads…"}
        </Button>
        {on && (
          <Button size="sm" variant="ghost" icon={<Power size={16} />} onClick={() => show("off")}>
            Turn off…
          </Button>
        )}
      </div>
      {dialog.run > 0 &&
        (dialog.kind === "edit" ? (
          <DynamicEditor key={key} open={dialog.open} android={android} onClose={close} />
        ) : (
          <TurnOff key={key} open={dialog.open} onClose={close} />
        ))}
    </>
  );
}

/** The part of Settings → Downloads. Hidden until the app reports support for it. */
export function DynamicSettings({ android }: { android: boolean }) {
  const s = useDownloads();
  if (!s.dynamic) return null;
  return (
    <div className="app-dl-library" role="group" aria-labelledby="dynamic-title">
      <h3 id="dynamic-title" className="ta-label">
        Dynamic downloads · {s.dynamic.policy ? "On" : "Off"}
      </h3>
      {s.dynamic.policy ? (
        <DynamicSummary s={s} />
      ) : (
        <span className="ta-secondary">
          Keeps a changing selection of your favourites, new music and frequent plays on this
          device, within a storage budget you choose.
        </span>
      )}
      <DynamicActions android={android} />
    </div>
  );
}
