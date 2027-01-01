import { useCallback, useEffect, useState, type FormEvent } from "react";
import { FolderMinus, FolderPlus, FolderSearch, RefreshCw, Trash2, Undo2 } from "lucide-react";
import { Button, Dialog, Glass, IconButton, TextField } from "@tonearm/design";
import { ApiError, api, errorMessage, formatDate, type LibraryRoot } from "../api";
import type { RootStatus } from "../management";
import { useScanEnd } from "../useScanEnd";
import { FilePath } from "../FilePath";
import { FolderPicker } from "./FolderPicker";

/** What the folder picker is choosing, if it's open. */
type Picking = { kind: "root" } | { kind: "exclude"; root: LibraryRoot } | null;

/** Managing library folders: add, exclude subfolders, include again, remove. */
export function LibraryFolders({ onChanged }: { onChanged?: () => void }) {
  const [roots, setRoots] = useState<LibraryRoot[] | null>(null);
  const [path, setPath] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [removing, setRemoving] = useState<LibraryRoot | null>(null);
  const [removeError, setRemoveError] = useState<string | null>(null);
  const [picking, setPicking] = useState<Picking>(null);
  const [checks, setChecks] = useState<RootStatus[]>([]);
  // What the last walk of each folder found. Older servers don't say.
  const loadChecks = useCallback(
    () =>
      api.folderActivity({ limit: 1 }).then(
        (a) => setChecks(a.roots),
        () => undefined,
      ),
    [],
  );
  useScanEnd(() => {
    void loadChecks();
    void api.roots().then(setRoots, () => undefined);
  });

  const load = useCallback(async () => {
    setRoots(await api.roots());
    onChanged?.();
  }, [onChanged]);

  useEffect(() => {
    void loadChecks();
    api.roots().then(setRoots, (e: unknown) => setError(errorMessage(e)));
  }, [loadChecks]);

  const add = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    try {
      await api.addRoot(path.trim());
      setPath("");
      await load();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "The folder couldn't be added.");
    }
  };

  const chooseFolder = async (chosen: string) => {
    if (!picking) return;
    if (picking.kind === "root") await api.addRoot(chosen);
    else await api.addExclude(picking.root.id, chosen);
    setPicking(null);
    await load();
  };

  const include = async (id: number) => {
    setError(null);
    try {
      await api.deleteExclude(id);
      await load();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "The folder couldn't be included again.");
    }
  };

  const rescan = async (r: LibraryRoot) => {
    setError(null);
    try {
      await api.startScan(false, { rootId: r.id, path: "" });
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  const remove = async () => {
    if (!removing) return;
    try {
      await api.deleteRoot(removing.id);
      setRemoving(null);
      await load();
    } catch (err) {
      setRemoveError(err instanceof ApiError ? err.message : "The folder couldn't be removed.");
    }
  };

  return (
    <>
      <Glass as="section" className="admin-panel" aria-labelledby="folders-title">
        <h2 id="folders-title" className="ta-title">
          Library folders
        </h2>
        <p className="ta-secondary">
          Folders on the server that hold music. Add as many as you like, and exclude subfolders you
          don&apos;t want scanned. Tonearm only reads them; it never changes your files.
        </p>
        {roots && roots.length > 0 && (
          <table className="ta-table admin-table">
            <thead>
              <tr>
                <th scope="col">Folder</th>
                <th scope="col" data-numeric>
                  Tracks
                </th>
                <th scope="col">
                  <span className="ta-visually-hidden">Actions</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {roots.map((r) => {
                const check = checks.find((c) => c.rootId === r.id);
                return (
                  <tr key={r.id}>
                    <td>
                      <FilePath className="ta-data admin-path" path={r.path} />
                      {!r.available && (
                        <span className="admin-note"> · Not found on the server</span>
                      )}
                      {r.available && r.trackCount === 0 && (
                        <span className="admin-note"> · Scan to add its music</span>
                      )}
                      {check?.issue ? (
                        <p className="admin-error">
                          {check.issue} Its tracks stay in the library. Scan again once it&apos;s
                          fixed.
                        </p>
                      ) : (
                        check?.checkedAt && (
                          <div className="admin-note">Checked {formatDate(check.checkedAt)}</div>
                        )
                      )}
                      {r.excludes.length > 0 && (
                        <ul className="admin-excludes" aria-label={`Excluded from ${r.path}`}>
                          {r.excludes.map((x) => (
                            <li key={x.id}>
                              <span className="ta-secondary">Excluded </span>
                              <span className="ta-data admin-path">
                                {x.path.startsWith(`${r.path}/`)
                                  ? x.path.slice(r.path.length + 1)
                                  : x.path}
                              </span>
                              <Button
                                variant="ghost"
                                icon={<Undo2 size={14} />}
                                onClick={() => void include(x.id)}
                              >
                                Include again
                              </Button>
                            </li>
                          ))}
                        </ul>
                      )}
                    </td>
                    <td data-numeric data-label="Tracks">
                      {r.trackCount.toLocaleString()}
                    </td>
                    <td className="admin-actions">
                      <IconButton
                        label={`Scan ${r.path}`}
                        icon={<RefreshCw size={16} />}
                        onClick={() => void rescan(r)}
                      />
                      <IconButton
                        label={`Exclude a subfolder of ${r.path}`}
                        icon={<FolderMinus size={16} />}
                        onClick={() => setPicking({ kind: "exclude", root: r })}
                      />
                      <IconButton
                        label={`Remove ${r.path}`}
                        icon={<Trash2 size={16} />}
                        onClick={() => {
                          setRemoveError(null);
                          setRemoving(r);
                        }}
                      />
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
        <form className="admin-inline-form" onSubmit={(e) => void add(e)}>
          <TextField
            label="Folder path"
            placeholder="/music"
            hint="An absolute path as the server sees it. In Docker, the path inside the container."
            value={path}
            error={error}
            onChange={(e) => setPath(e.target.value)}
            required
          />
          <Button type="submit" icon={<FolderPlus size={16} />} disabled={!path.trim()}>
            Add folder
          </Button>
          <Button
            variant="ghost"
            icon={<FolderSearch size={16} />}
            onClick={() => setPicking({ kind: "root" })}
          >
            Choose…
          </Button>
        </form>
      </Glass>

      <FolderPicker
        open={picking !== null}
        title={picking?.kind === "exclude" ? "Exclude a subfolder" : "Choose a library folder"}
        start={picking?.kind === "exclude" ? picking.root.path : undefined}
        within={picking?.kind === "exclude" ? picking.root.path : undefined}
        actionLabel={picking?.kind === "exclude" ? "Exclude this folder" : "Add this folder"}
        onChoose={chooseFolder}
        onClose={() => setPicking(null)}
      />

      <Dialog
        open={removing !== null}
        onClose={() => setRemoving(null)}
        title="Remove this library folder?"
        actions={
          <>
            <Button variant="ghost" onClick={() => setRemoving(null)}>
              Keep folder
            </Button>
            <Button variant="primary" onClick={() => void remove()}>
              Remove folder
            </Button>
          </>
        }
      >
        <p>
          Its {removing?.trackCount.toLocaleString()} tracks leave the library. The files on disk
          stay where they are.
        </p>
        <p className="ta-data ta-secondary">{removing?.path}</p>
        {removeError && (
          <p className="admin-error" role="alert">
            {removeError}
          </p>
        )}
      </Dialog>
    </>
  );
}
