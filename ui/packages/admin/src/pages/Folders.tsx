import { useEffect, useState } from "react";
import { ChevronRight, Folder, FolderMinus, LayoutGrid, List } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Button,
  Dialog,
  EmptyState,
  IconButton,
  TrackList,
  TrackRow,
} from "@tonearm/design";
import { ApiError, api, artworkUrl, type FolderListing, type FolderRef, type Track } from "../api";

type Layout = "tiles" | "list";
const layoutKey = "tonearm.admin.folderLayout";

function storedLayout(): Layout {
  try {
    return localStorage.getItem(layoutKey) === "tiles" ? "tiles" : "list";
  } catch {
    return "list";
  }
}

function trackFormat(t: Track): string {
  const f = t.format;
  if (f.bitDepth && f.sampleRate) return `${f.bitDepth}/${Math.round(f.sampleRate / 100) / 10}`;
  return f.codec;
}

function count(n: number): string {
  return `${n.toLocaleString()} ${n === 1 ? "track" : "tracks"}`;
}

/**
 * The library as it is laid out on disk. Admins can exclude a subfolder
 * from here; `rootPath` maps library folder ids to their server paths.
 */
export function Folders({
  rootPaths,
  onExcluded,
}: {
  rootPaths: Map<number, string>;
  onExcluded: () => void;
}) {
  const [at, setAt] = useState<FolderRef | null>(null);
  const [listing, setListing] = useState<FolderListing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [excluding, setExcluding] = useState<FolderRef | null>(null);
  const [excludeError, setExcludeError] = useState<string | null>(null);
  const [version, setVersion] = useState(0);
  // The list is the default here: it has the Exclude buttons.
  const [layout, setLayout] = useState<Layout>(storedLayout);
  const chooseLayout = (l: Layout) => {
    setLayout(l);
    try {
      localStorage.setItem(layoutKey, l);
    } catch {
      // Not remembered.
    }
  };

  useEffect(() => {
    let live = true;
    api.folders(at ?? undefined).then(
      (l) => {
        if (!live) return;
        setListing(l);
        setError(null);
      },
      (e: unknown) => {
        if (live) setError(e instanceof ApiError ? e.message : "The folder couldn't be opened.");
      },
    );
    return () => {
      live = false;
    };
  }, [at, version]);

  const exclude = async () => {
    if (!excluding) return;
    try {
      await api.addExclude(excluding.rootId, excluding.path);
      setExcluding(null);
      setVersion((v) => v + 1);
      onExcluded();
    } catch (e) {
      setExcludeError(e instanceof ApiError ? e.message : "The folder couldn't be excluded.");
    }
  };

  if (error) {
    return (
      <p className="admin-error" role="alert">
        {error}
      </p>
    );
  }
  if (!listing) return null;

  const crumbs: (FolderRef | null)[] = [null, ...listing.parents];
  const here = listing.folder;

  return (
    <div className="admin-stack">
      <nav aria-label="Folder path" className="admin-crumbs">
        <ol>
          {crumbs.map((c) => (
            <li key={c ? `${c.rootId}:${c.path}` : "top"}>
              <button type="button" className="admin-link" onClick={() => setAt(c)}>
                {c ? c.name : "All folders"}
              </button>
              <ChevronRight size={14} aria-hidden="true" />
            </li>
          ))}
          <li aria-current="page">
            <span>{here ? here.name : "All folders"}</span>
            {here && <span className="ta-tertiary ta-data"> · {count(here.trackCount)}</span>}
          </li>
        </ol>
      </nav>

      {listing.folders.length === 0 && listing.tracks.length === 0 && (
        <EmptyState
          title="No music here yet"
          body={
            here
              ? "Nothing in this folder has been indexed."
              : "Add a library folder above, then scan it."
          }
        />
      )}

      {listing.folders.length > 0 && (
        <div className="admin-row admin-row--end">
          <div className="admin-segmented" role="group" aria-label="Show folders as">
            <IconButton
              label="Tiles"
              icon={<LayoutGrid size={16} />}
              pressed={layout === "tiles"}
              onClick={() => chooseLayout("tiles")}
            />
            <IconButton
              label="List"
              icon={<List size={16} />}
              pressed={layout === "list"}
              onClick={() => chooseLayout("list")}
            />
          </div>
        </div>
      )}

      {listing.folders.length > 0 && layout === "tiles" && (
        <AlbumGrid label="Folders">
          {listing.folders.map((f) => (
            <AlbumCard
              key={`${f.rootId}:${f.path}`}
              title={f.name}
              artist={count(f.trackCount)}
              artUrl={artworkUrl(f.artworkId, 256)}
              onOpen={() => setAt({ rootId: f.rootId, path: f.path, name: f.name })}
            />
          ))}
        </AlbumGrid>
      )}

      {listing.folders.length > 0 && layout === "list" && (
        <ul className="admin-folder-list" aria-label="Folders">
          {listing.folders.map((f) => (
            <li key={`${f.rootId}:${f.path}`} className="admin-folder-item">
              <button
                type="button"
                className="admin-folder-row"
                onClick={() => setAt({ rootId: f.rootId, path: f.path, name: f.name })}
              >
                {f.artworkId != null ? (
                  <img className="admin-folder-art" src={artworkUrl(f.artworkId, 96)} alt="" />
                ) : (
                  <span className="admin-folder-art admin-folder-art--empty" aria-hidden="true">
                    <Folder size={18} />
                  </span>
                )}
                <span className="admin-folder-row__name">{f.name}</span>
                <span className="ta-data ta-tertiary">{count(f.trackCount)}</span>
              </button>
              {f.path !== "" && (
                <IconButton
                  label={`Exclude ${f.name}`}
                  icon={<FolderMinus size={16} />}
                  onClick={() => {
                    setExcludeError(null);
                    setExcluding(f);
                  }}
                />
              )}
            </li>
          ))}
        </ul>
      )}

      {listing.tracks.length > 0 && (
        <TrackList label={`Tracks in ${here?.name ?? "this folder"}`}>
          {listing.tracks.map((t, i) => (
            <TrackRow
              key={t.id}
              index={t.trackNumber ?? i + 1}
              title={t.title}
              artist={`${t.artist.name} · ${t.fileName}`}
              durationSec={t.durationMs / 1000}
              format={trackFormat(t)}
            />
          ))}
        </TrackList>
      )}

      <Dialog
        open={excluding !== null}
        onClose={() => setExcluding(null)}
        title="Exclude this folder?"
        actions={
          <>
            <Button variant="ghost" onClick={() => setExcluding(null)}>
              Keep folder
            </Button>
            <Button variant="primary" onClick={() => void exclude()}>
              Exclude folder
            </Button>
          </>
        }
      >
        <p>
          Its music leaves the library now, and scans skip it until you include it again. The files
          on disk stay where they are.
        </p>
        <p className="ta-data ta-secondary admin-path">
          {excluding && `${rootPaths.get(excluding.rootId) ?? ""}/${excluding.path}`}
        </p>
        {excludeError && (
          <p className="admin-error" role="alert">
            {excludeError}
          </p>
        )}
      </Dialog>
    </div>
  );
}
