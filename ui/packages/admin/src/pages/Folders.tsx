import { useEffect, useState } from "react";
import { Folder, FolderMinus, LayoutGrid, List, SlidersHorizontal, FolderOpen } from "lucide-react";
import {
  AlbumCard,
  AlbumGrid,
  Breadcrumbs,
  Button,
  Dialog,
  EmptyState,
  IconButton,
  TrackList,
} from "@tonearm/design";
import {
  ApiError,
  api,
  artworkUrl,
  formatLength,
  type FolderListing,
  type FolderRef,
} from "../api";
import { AlbumHeader, trackRows } from "./AlbumView";
import { FolderDetails } from "./FolderDetails";

type Layout = "tiles" | "list";
const layoutKey = "tonearm.admin.folderLayout";

function storedLayout(): Layout {
  try {
    return localStorage.getItem(layoutKey) === "tiles" ? "tiles" : "list";
  } catch {
    return "list";
  }
}

function count(n: number): string {
  return `${n.toLocaleString()} ${n === 1 ? "track" : "tracks"}`;
}

/**
 * The library as it is laid out on disk. Admins can exclude a subfolder
 * from here; `rootPath` maps library folder ids to their server paths.
 */
export function Folders({ rootPaths }: { rootPaths: Map<number, string> }) {
  const [trail, setTrail] = useState<FolderRef[]>([]);
  const at = trail.at(-1);
  const [result, setResult] = useState<{
    at: typeof at;
    listing?: FolderListing;
    error?: string;
  }>();
  const listing = result?.at === at ? result?.listing : undefined;
  const error = result?.at === at ? result?.error : undefined;
  const open = (folder: FolderRef) => setTrail([...trail, folder]);
  const [excluding, setExcluding] = useState<FolderRef | null>(null);
  const [excludeError, setExcludeError] = useState<string | null>(null);
  const [version, setVersion] = useState(0);
  const [details, setDetails] = useState(false);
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
    api.folders(at).then(
      (l) => {
        if (!live) return;
        setResult({ at, listing: l });
      },
      (e: unknown) => {
        if (live)
          setResult({
            at,
            error: e instanceof ApiError ? e.message : "The folder couldn't be opened.",
          });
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
    } catch (e) {
      setExcludeError(e instanceof ApiError ? e.message : "The folder couldn't be excluded.");
    }
  };

  return (
    <div className="admin-stack">
      <div className="admin-row admin-row--start">
        <Breadcrumbs
          label="Folder path"
          items={[null, ...trail].map((folder, i) => ({
            label: folder?.name ?? "All folders",
            icon: folder ? undefined : <Folder size={15} aria-hidden="true" />,
            onSelect: i < trail.length ? () => setTrail(trail.slice(0, i)) : undefined,
          }))}
        />
        {listing?.folder && (
          <>
            <span className="ta-tertiary ta-data">{count(listing.folder.trackCount)}</span>
            <Button
              size="sm"
              variant="ghost"
              icon={<SlidersHorizontal size={16} />}
              onClick={() => setDetails(true)}
            >
              Folder details
            </Button>
          </>
        )}
      </div>
      {listing?.folder?.settings?.description && (
        <p className="admin-description">{listing.folder.settings.description}</p>
      )}
      <FolderDetails
        folder={details ? (listing?.folder ?? null) : null}
        covers={[
          ...new Set(
            [...(listing?.tracks ?? []), ...(listing?.folders ?? []), listing?.folder].flatMap(
              (x) => x?.artworkId ?? [],
            ),
          ),
        ]}
        onClose={() => setDetails(false)}
        onSaved={() => setVersion((v) => v + 1)}
      />

      {error && (
        <div>
          <p className="admin-error" role="alert">
            {error}
          </p>
          <Button
            onClick={() => {
              setResult(undefined);
              setVersion((v) => v + 1);
            }}
          >
            Retry
          </Button>
        </div>
      )}
      {!listing && !error && (
        <p className="ta-secondary" role="status">
          Loading folder…
        </p>
      )}
      {listing && (
        <>
          {listing.folders.length === 0 && listing.tracks.length === 0 && (
            <EmptyState
              icon={<FolderOpen size={22} />}
              title="No music here yet"
              body={
                at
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
                  onOpen={() => open(f)}
                />
              ))}
            </AlbumGrid>
          )}

          {listing.folders.length > 0 && layout === "list" && (
            <ul className="admin-folder-list" aria-label="Folders">
              {listing.folders.map((f) => (
                <li key={`${f.rootId}:${f.path}`} className="admin-folder-item">
                  <button type="button" className="admin-folder-row" onClick={() => open(f)}>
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

          {listing.tracks.length > 0 && at && (
            <AlbumHeader
              artworkId={listing.folder?.artworkId ?? null}
              label="Folder"
              title={at.name}
              facts={`${count(listing.tracks.length)} · ${formatLength(
                listing.tracks.reduce((sum, t) => sum + t.durationMs, 0),
              )}`}
            />
          )}
          {listing.tracks.length > 0 && (
            <TrackList label={`Tracks in ${at?.name ?? "this folder"}`}>
              {trackRows(listing.tracks)}
            </TrackList>
          )}
        </>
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
