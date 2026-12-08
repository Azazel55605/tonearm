import { useEffect, useState } from "react";
import { CornerLeftUp, Folder } from "lucide-react";
import { Button, Dialog } from "@tonearm/design";
import { ApiError, api, type ServerDirListing } from "../api";

export interface FolderPickerProps {
  open: boolean;
  title: string;
  /** Where browsing starts, e.g. a library folder. Defaults to the server's top folder. */
  start?: string | undefined;
  /** Folders above this can't be opened, e.g. when choosing a subfolder to exclude. */
  within?: string | undefined;
  /** What the primary button says, e.g. "Add this folder". */
  actionLabel: string;
  onChoose: (path: string) => Promise<void> | void;
  onClose: () => void;
}

/** Browses folders on the server so paths don't have to be typed. */
export function FolderPicker({
  open,
  title,
  start,
  within,
  actionLabel,
  onChoose,
  onClose,
}: FolderPickerProps) {
  const [listing, setListing] = useState<ServerDirListing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const go = (path?: string) => {
    setError(null);
    api.serverFolders(path).then(setListing, (e: unknown) => {
      setError(e instanceof ApiError ? e.message : "The folder couldn't be opened.");
    });
  };

  useEffect(() => {
    if (!open) return;
    let live = true;
    api.serverFolders(start).then(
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
  }, [open, start]);

  const canGoUp = listing?.parent != null && (within === undefined || listing.path !== within);
  const canChoose = listing !== null && (within === undefined || listing.path !== within);

  const choose = async () => {
    if (!listing) return;
    setBusy(true);
    setError(null);
    try {
      await onChoose(listing.path);
    } catch (e) {
      setError(e instanceof ApiError ? e.message : "That didn't work. Try again.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={title}
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" disabled={!canChoose || busy} onClick={() => void choose()}>
            {actionLabel}
          </Button>
        </>
      }
    >
      <div className="admin-picker">
        <div className="admin-row admin-row--start">
          <Button
            variant="ghost"
            icon={<CornerLeftUp size={16} />}
            disabled={!canGoUp}
            onClick={() => go(listing?.parent ?? undefined)}
          >
            Up
          </Button>
          <span className="ta-data admin-path" aria-live="polite">
            {listing?.path ?? "…"}
          </span>
        </div>
        {listing && listing.dirs.length === 0 && (
          <p className="ta-secondary">No folders inside this one.</p>
        )}
        {listing && listing.dirs.length > 0 && (
          <ul className="admin-picker__list" aria-label="Folders">
            {listing.dirs.map((d) => (
              <li key={d.path}>
                <button type="button" className="admin-folder-row" onClick={() => go(d.path)}>
                  <Folder size={16} aria-hidden="true" />
                  <span className="admin-folder-row__name">{d.name}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
        {listing?.truncated && (
          <p className="admin-note">Only the first folders are shown. Type the path instead.</p>
        )}
        {error && (
          <p className="admin-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}
