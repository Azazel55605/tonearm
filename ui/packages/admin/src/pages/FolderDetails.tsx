import { useCallback, useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { Button, Checkbox, Dialog, SelectField, TextAreaField } from "@tonearm/design";
import { api, artworkUrl, errorMessage, formatDate, type Folder } from "../api";
import type { FolderChange, FolderSettings } from "../management";
import { useScanEnd } from "../useScanEnd";

const CHANGES = 20;
const changeLabels: Record<FolderChange["kind"], string> = {
  added: "Added",
  updated: "Updated",
  removed: "Removed",
  moved: "Moved",
};

/** One folder's description, cover and playback defaults, and what changed in it. */
export function FolderDetails({
  folder,
  covers,
  onClose,
  onSaved,
}: {
  /** Null while closed. */
  folder: Folder | null;
  /** Artwork found inside, to choose a cover from. */
  covers: number[];
  onClose: () => void;
  onSaved: () => void;
}) {
  return (
    <Dialog
      open={folder !== null}
      onClose={onClose}
      title={folder ? `Details of ${folder.name}` : "Folder details"}
      className="ta-dialog--wide"
    >
      {folder && (
        <Details
          key={`${folder.rootId}/${folder.path}`}
          folder={folder}
          covers={covers}
          onSaved={onSaved}
        />
      )}
    </Dialog>
  );
}

function Details({
  folder,
  covers,
  onSaved,
}: {
  folder: Folder;
  covers: number[];
  onSaved: () => void;
}) {
  const [settings, setSettings] = useState<FolderSettings>(
    () =>
      folder.settings ?? {
        rootId: folder.rootId,
        path: folder.path,
        description: "",
        artworkId: null,
        playOrder: "album",
        recursive: true,
        shuffle: false,
        excludedFromDiscovery: false,
      },
  );
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const change = (next: Partial<FolderSettings>) => {
    setStatus(null);
    setSettings((s) => ({ ...s, ...next }));
  };
  const run = async (action: () => Promise<string>) => {
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      setStatus(await action());
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const chosen = settings.artworkId;
  const choices = [
    ...new Set(chosen !== null && !covers.includes(chosen) ? [chosen, ...covers] : covers),
  ];
  return (
    <div className="admin-stack">
      <form
        className="admin-form"
        onSubmit={(e) => {
          e.preventDefault();
          void run(async () => {
            setSettings(await api.saveFolder(settings));
            onSaved();
            return "Folder details saved.";
          });
        }}
      >
        <TextAreaField
          label="Description"
          hint="Shown above the folder in the apps."
          maxLength={2000}
          value={settings.description}
          onChange={(e) => change({ description: e.target.value })}
        />
        <fieldset className="admin-covers">
          <legend className="ta-field__label">Cover</legend>
          <label>
            <input
              type="radio"
              name="cover"
              checked={chosen === null}
              onChange={() => change({ artworkId: null })}
            />
            <span className="admin-covers__auto">Automatic</span>
          </label>
          {choices.map((id, i) => (
            <label key={id}>
              <input
                type="radio"
                name="cover"
                checked={chosen === id}
                onChange={() => change({ artworkId: id })}
              />
              <img src={artworkUrl(id, 192)} alt={`Cover ${i + 1} from this folder`} />
            </label>
          ))}
        </fieldset>
        <SelectField
          label="Play order"
          value={settings.playOrder}
          onChange={(e) => change({ playOrder: e.target.value as FolderSettings["playOrder"] })}
          options={[
            { value: "album", label: "Album, disc and track number" },
            { value: "filename", label: "File name" },
          ]}
        />
        <Checkbox
          label="Play subfolders too"
          hint="Downloads always include subfolders."
          checked={settings.recursive}
          onChange={(e) => change({ recursive: e.target.checked })}
        />
        <Checkbox
          label="Shuffle by default"
          checked={settings.shuffle}
          onChange={(e) => change({ shuffle: e.target.checked })}
        />
        <Checkbox
          label="Leave out of mixes, radio and random tracks"
          hint="Covers subfolders as well. Browsing, search, smart playlists and downloads still include them."
          checked={settings.excludedFromDiscovery}
          onChange={(e) => change({ excludedFromDiscovery: e.target.checked })}
        />
        {error && (
          <p className="admin-error" role="alert">
            {error}
          </p>
        )}
        {status && <p role="status">{status}</p>}
        <div className="admin-row admin-row--start">
          <Button type="submit" variant="primary" disabled={busy}>
            Save details
          </Button>
          <Button
            variant="ghost"
            icon={<RefreshCw size={16} />}
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await api.startScan(true, folder);
                return "Scanning this folder. Follow it on the Folders & scans page.";
              })
            }
          >
            Rescan folder
          </Button>
        </div>
      </form>
      <Changes at={folder} />
    </div>
  );
}

function Changes({ at }: { at: Folder }) {
  const [changes, setChanges] = useState<FolderChange[] | null>(null);
  const [more, setMore] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { rootId, path } = at;
  const load = useCallback(
    async (before?: number) => {
      try {
        const { changes: next } = await api.folderActivity({
          root: rootId,
          path,
          limit: CHANGES,
          ...(before !== undefined && { before }),
        });
        setChanges((old) => (before === undefined ? next : [...(old ?? []), ...next]));
        setMore(next.length === CHANGES);
        setError(null);
      } catch (e) {
        setError(errorMessage(e));
      }
    },
    [rootId, path],
  );
  useEffect(() => {
    const first = setTimeout(() => void load(), 0);
    return () => clearTimeout(first);
  }, [load]);
  useScanEnd(() => void load());
  return (
    <section className="admin-stack" aria-labelledby="folder-changes">
      <h3 id="folder-changes" className="ta-title">
        Recent changes
      </h3>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {changes?.length === 0 && <p className="ta-secondary">No changes recorded.</p>}
      {changes && changes.length > 0 && (
        <ul className="admin-changes" role="list">
          {changes.map((c) => (
            <li key={c.id}>
              <span>
                {changeLabels[c.kind] ?? c.kind}{" "}
                <span className="ta-secondary">{formatDate(c.at)}</span>
              </span>
              <span className="ta-data ta-secondary admin-path">{c.path}</span>
              {c.previous && (
                <span className="ta-data ta-secondary admin-path">from {c.previous}</span>
              )}
            </li>
          ))}
        </ul>
      )}
      {more && (
        <div className="admin-row admin-row--start">
          <Button size="sm" variant="ghost" onClick={() => void load(changes?.at(-1)?.id)}>
            Show older changes
          </Button>
        </div>
      )}
    </section>
  );
}
