import { useCallback, useEffect, useMemo, useState, type FormEvent } from "react";
import { FolderMinus, FolderPlus, FolderSearch, Trash2, Undo2 } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Button,
  Dialog,
  EmptyState,
  Glass,
  IconButton,
  SelectField,
  Tabs,
  TextField,
} from "@tonearm/design";
import { ApiError, api, type Album, type LibraryRoot } from "../api";
import { FolderPicker } from "./FolderPicker";
import { AlbumView } from "./AlbumView";
import { Artists } from "./Artists";
import { Folders } from "./Folders";

type Sort = "title" | "artist" | "year" | "added";
type View = "albums" | "artists" | "folders";

/** What the folder picker is choosing, if it's open. */
type Picking = { kind: "root" } | { kind: "exclude"; root: LibraryRoot } | null;

function formatBadge(a: Album): string | undefined {
  const f = a.format;
  if (!f) return undefined;
  if (f.bitDepth && f.sampleRate) return `${f.bitDepth}/${Math.round(f.sampleRate / 100) / 10}`;
  return f.codec;
}

const fetchLibrary = (sort: Sort) => Promise.all([api.roots(), api.albums(sort, 0, 200)]);

export function Library({ onScan }: { onScan: () => void }) {
  const [roots, setRoots] = useState<LibraryRoot[] | null>(null);
  const [albums, setAlbums] = useState<Album[] | null>(null);
  const [total, setTotal] = useState(0);
  const [sort, setSort] = useState<Sort>("added");
  const [path, setPath] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [removing, setRemoving] = useState<LibraryRoot | null>(null);
  const [removeError, setRemoveError] = useState<string | null>(null);
  const [picking, setPicking] = useState<Picking>(null);
  const [view, setView] = useState<View>("albums");
  const [openAlbum, setOpenAlbum] = useState<number | null>(null);
  const [foldersVersion, setFoldersVersion] = useState(0);
  const rootPaths = useMemo(() => new Map((roots ?? []).map((r) => [r.id, r.path])), [roots]);

  const load = useCallback(async () => {
    const [r, a] = await fetchLibrary(sort);
    setRoots(r);
    setAlbums(a.items);
    setTotal(a.total);
  }, [sort]);

  useEffect(() => {
    fetchLibrary(sort).then(
      ([r, a]) => {
        setRoots(r);
        setAlbums(a.items);
        setTotal(a.total);
      },
      (e: unknown) => setError(e instanceof ApiError ? e.message : String(e)),
    );
  }, [sort]);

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
    setFoldersVersion((v) => v + 1);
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

  const remove = async () => {
    if (!removing) return;
    try {
      await api.deleteRoot(removing.id);
      setRemoving(null);
      setFoldersVersion((v) => v + 1);
      await load();
    } catch (err) {
      setRemoveError(err instanceof ApiError ? err.message : "The folder couldn't be removed.");
    }
  };

  return (
    <div className="admin-stack">
      <Glass as="section" className="admin-panel" aria-labelledby="folders-title">
        <h2 id="folders-title" className="ta-title">
          Library folders
        </h2>
        <p className="ta-secondary">
          Folders on the server that hold music. Add as many as you like, and exclude subfolders you
          don&apos;t want scanned. Tonearm only reads them; it never changes your files.
        </p>
        {roots && roots.length > 0 && (
          <table className="ta-table">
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
              {roots.map((r) => (
                <tr key={r.id}>
                  <td>
                    <span className="ta-data admin-path">{r.path}</span>
                    {!r.available && <span className="admin-note"> · Not found on the server</span>}
                    {r.available && r.trackCount === 0 && (
                      <span className="admin-note"> · Scan to add its music</span>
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
                  <td data-numeric>{r.trackCount.toLocaleString()}</td>
                  <td className="admin-actions">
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
              ))}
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

      <section aria-label="Browse the library">
        <Tabs<View>
          label="Browse by"
          value={view}
          onChange={setView}
          tabs={[
            {
              id: "albums",
              label: "Albums",
              content:
                openAlbum !== null ? (
                  <AlbumView
                    id={openAlbum}
                    backLabel="All albums"
                    onBack={() => setOpenAlbum(null)}
                  />
                ) : (
                  <div className="admin-stack">
                    <div className="admin-row">
                      <p className="ta-secondary">
                        <span className="ta-data">{total.toLocaleString()}</span> albums
                      </p>
                      <SelectField
                        label="Sort by"
                        className="admin-sort"
                        value={sort}
                        onChange={(e) => setSort(e.target.value as Sort)}
                        options={[
                          { value: "added", label: "Recently added" },
                          { value: "title", label: "Title" },
                          { value: "artist", label: "Artist" },
                          { value: "year", label: "Year" },
                        ]}
                      />
                    </div>
                    {albums && albums.length === 0 ? (
                      <EmptyState
                        title="No albums yet"
                        body={
                          roots?.length
                            ? "Scan the library to find the music in your folders."
                            : "Add a library folder above, then scan it."
                        }
                        action={
                          roots?.length ? (
                            <Button variant="primary" onClick={onScan}>
                              Go to scans
                            </Button>
                          ) : undefined
                        }
                      />
                    ) : (
                      albums && (
                        <AlbumGrid label="Albums">
                          {albums.map((a) => (
                            <AlbumCard
                              key={a.id}
                              title={a.title}
                              artist={a.artist.name}
                              artUrl={a.artwork ? `${a.artwork.url}?size=256` : undefined}
                              badge={formatBadge(a)}
                              onOpen={() => setOpenAlbum(a.id)}
                            />
                          ))}
                        </AlbumGrid>
                      )
                    )}
                    {albums && total > albums.length && (
                      <p className="ta-secondary">
                        Showing the first {albums.length} of {total.toLocaleString()} albums.
                      </p>
                    )}
                  </div>
                ),
            },
            { id: "artists", label: "Artists", content: <Artists /> },
            {
              id: "folders",
              label: "Folders",
              content: (
                <Folders
                  key={foldersVersion}
                  rootPaths={rootPaths}
                  onExcluded={() => void load()}
                />
              ),
            },
          ]}
        />
      </section>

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
    </div>
  );
}
