import { useState } from "react";
import { useDevice, useDeviceStore, type DeviceAction } from "../device";

/** The same native folder grants and scanner used on phones. */
export function TvDeviceFolders({ initial = false }: { initial?: boolean }) {
  const store = useDeviceStore();
  const device = useDevice();
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<number | null>(null);
  if (!store) return null;
  const act = async (action: DeviceAction) => {
    if (busy) return;
    setBusy(true);
    setConfirm(null);
    try {
      await store.act(action);
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="tv-settings__section" aria-label="Music on this TV">
      <h2 className="tv-row__title">Music on this TV</h2>
      <p className="tv-hint">
        Choose a music folder on this TV or a USB drive and allow read access. If your TV has no
        system folder picker, connect to a server in Settings.
      </p>
      {device.unavailable ? (
        <p className="tv-error" role="alert">
          This build can’t open device folders.
        </p>
      ) : (
        <div className="tv-chips">
          <button
            type="button"
            className="tv-pill tv-pill--primary"
            id="tv-add-folder"
            data-tv-default={initial || undefined}
            aria-busy={busy}
            onClick={() => void act({ kind: "addFolder" })}
          >
            Add folder
          </button>
        </div>
      )}
      {device.error && (
        <p className="tv-error" role="alert">
          {device.error}
        </p>
      )}
      {device.scan && (
        <p className="tv-hint" role="status">
          Scanning… {device.scan.found.toLocaleString()} tracks
        </p>
      )}
      {device.folders.map((folder) => (
        <div className="tv-device-folder" key={folder.id}>
          <h3 className="tv-settings__subtitle">
            {folder.name} · {folder.trackCount.toLocaleString()}{" "}
            {folder.trackCount === 1 ? "track" : "tracks"}
          </h3>
          {folder.location !== folder.name && <p className="tv-hint">{folder.location}</p>}
          {!!folder.issueCount && (
            <p className="tv-hint">
              Skipped {folder.issueCount.toLocaleString()} files. {folder.issues?.[0]?.message}
            </p>
          )}
          {confirm === folder.id && (
            <p className="tv-hint">
              Remove {folder.name} from this library? The files will stay on the drive.
            </p>
          )}
          <div className="tv-chips">
            {confirm === folder.id ? (
              <>
                <button
                  type="button"
                  className="tv-pill"
                  onClick={() => {
                    document.getElementById("tv-add-folder")?.focus();
                    void act({ kind: "removeFolder", id: folder.id });
                  }}
                >
                  Confirm removal
                </button>
                <button type="button" className="tv-pill" onClick={() => setConfirm(null)}>
                  Cancel
                </button>
              </>
            ) : (
              <>
                <button
                  type="button"
                  className="tv-pill"
                  id={`tv-rescan-${folder.id}`}
                  aria-disabled={busy || folder.scanning}
                  onClick={() => {
                    if (!folder.scanning) void act({ kind: "rescan", id: folder.id });
                  }}
                >
                  Scan again
                </button>
                <button
                  type="button"
                  className="tv-pill"
                  disabled={busy || folder.scanning}
                  onClick={() => setConfirm(folder.id)}
                >
                  Remove folder
                </button>
              </>
            )}
          </div>
        </div>
      ))}
    </section>
  );
}
