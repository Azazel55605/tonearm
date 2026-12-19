import { useEffect, useState } from "react";
import { Glass, StatusBadge } from "@tonearm/design";
import versions from "../../../../../versions.json";
import { api, formatBytes, formatDate, formatHours, type LibraryStats, type ScanJob } from "../api";
import { fetchHealth, type HealthState } from "../health";

export function Overview({ onGo }: { onGo: (page: "library" | "scans") => void }) {
  const [health, setHealth] = useState<HealthState>({ kind: "loading" });
  const [stats, setStats] = useState<LibraryStats | null>(null);
  const [lastScan, setLastScan] = useState<ScanJob | null | undefined>(undefined);

  useEffect(() => {
    let live = true;
    void fetchHealth().then((h) => live && setHealth(h));
    void api.stats().then(
      (s) => live && setStats(s),
      () => {},
    );
    void api.scans().then(
      (s) => live && setLastScan(s[0] ?? null),
      () => live && setLastScan(null),
    );
    return () => {
      live = false;
    };
  }, []);

  return (
    <div className="admin-grid">
      <Glass className="admin-card" aria-live="polite">
        <span className="ta-label">Server</span>
        {health.kind === "loading" && <p className="ta-secondary">Checking…</p>}
        {health.kind === "ok" && (
          <>
            <p className="ta-title">Running</p>
            <p className="ta-data ta-secondary">
              Server {health.health.version} · Web {versions.web}
            </p>
          </>
        )}
        {health.kind === "error" && (
          <>
            <StatusBadge status="problem" label="Not reachable" />
            <p className="ta-secondary">{health.message}</p>
          </>
        )}
      </Glass>

      <Glass className="admin-card">
        <span className="ta-label">Library</span>
        {stats ? (
          stats.tracks === 0 ? (
            <>
              <p className="ta-title">No music yet</p>
              <p className="ta-secondary">Add a library folder, then scan it.</p>
              <button type="button" className="admin-link" onClick={() => onGo("library")}>
                Add a library folder
              </button>
            </>
          ) : (
            <>
              <p className="ta-title">
                {stats.albums.toLocaleString()} albums · {stats.tracks.toLocaleString()} tracks
              </p>
              <p className="ta-data ta-secondary">
                {stats.artists.toLocaleString()} artists · {formatHours(stats.durationMs)} ·{" "}
                {formatBytes(stats.sizeBytes)}
              </p>
              {stats.filesWithErrors > 0 && (
                <p className="ta-secondary">
                  {stats.filesWithErrors} {stats.filesWithErrors === 1 ? "file" : "files"}{" "}
                  couldn&apos;t be read. They are skipped until they change.
                </p>
              )}
            </>
          )
        ) : (
          <p className="ta-secondary">Loading…</p>
        )}
      </Glass>

      <Glass className="admin-card">
        <span className="ta-label">Last scan</span>
        {lastScan === undefined && <p className="ta-secondary">Loading…</p>}
        {lastScan === null && <p className="ta-secondary">No scans yet.</p>}
        {lastScan && (
          <>
            <p className="ta-title">{scanStatusText(lastScan)}</p>
            <p className="ta-data ta-secondary">{formatDate(lastScan.startedAt)}</p>
            <button type="button" className="admin-link" onClick={() => onGo("scans")}>
              See scans
            </button>
          </>
        )}
      </Glass>
    </div>
  );
}

export function scanStatusText(j: {
  status: string;
  added: number;
  updated: number;
  removed: number;
}) {
  switch (j.status) {
    case "running":
      return "Scanning…";
    case "failed":
      return "Failed";
    case "cancelled":
      return "Stopped";
    default: {
      const parts = [
        j.added && `${j.added} added`,
        j.updated && `${j.updated} updated`,
        j.removed && `${j.removed} removed`,
      ].filter(Boolean);
      return parts.length ? parts.join(", ") : "No changes";
    }
  }
}
