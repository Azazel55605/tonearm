import { useCallback, useEffect, useState, type ReactNode } from "react";
import { RefreshCw, Square } from "lucide-react";
import { Button, Glass, Progress } from "@tonearm/design";
import { ApiError, api, formatDate, watchScans, type ScanJob, type ScanProgress } from "../api";
import { OnlineMetadata } from "./OnlineMetadata";
import { ArtistOrigins } from "./ArtistOrigins";
import { People } from "./People";
import { scanStatusText } from "./Overview";

const PHASE: Record<ScanProgress["phase"], string> = {
  walking: "Looking for files",
  reading: "Reading tags and artwork",
  cleaning: "Removing what's gone",
  done: "Finished",
};

function duration(job: ScanJob): string {
  if (!job.finishedAt) return "—";
  const s = job.finishedAt - job.startedAt;
  return s < 1 ? "under 1 s" : s < 60 ? `${s} s` : `${Math.floor(s / 60)} min ${s % 60} s`;
}

/** Starting a scan, metadata and history. `beside` shares the first row with the scan card. */
export function Scans({ beside }: { beside?: ReactNode }) {
  const [jobs, setJobs] = useState<ScanJob[] | null>(null);
  const [metadataRevision, setMetadataRevision] = useState(0);
  const [live, setLive] = useState<ScanProgress | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setJobs(await api.scans());
  }, []);

  useEffect(() => {
    api.scans().then(setJobs, () => {});
    return watchScans((p) => {
      setLive(p);
      if (p.status !== "running") void load();
    });
  }, [load]);

  const running = live?.status === "running";

  const start = async (full: boolean) => {
    setError(null);
    try {
      await api.startScan(full);
      await load();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "The scan couldn't start.");
    }
  };

  const cancel = async () => {
    try {
      await api.cancelScan();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "The scan couldn't be stopped.");
    }
  };

  return (
    <div className="admin-stack">
      <div className="admin-columns">
        {beside}
        <Glass as="section" className="admin-panel" aria-labelledby="scan-now" aria-live="polite">
          <h2 id="scan-now" className="ta-title">
            {running ? PHASE[live.phase] : "Scan the library"}
          </h2>
          {running ? (
            <>
              <Progress
                label="Scan progress"
                value={
                  live.phase === "reading" && live.filesToRead > 0
                    ? live.filesDone / live.filesToRead
                    : undefined
                }
              />
              <p className="ta-data ta-secondary">
                {live.phase === "reading"
                  ? `${live.filesDone.toLocaleString()} of ${live.filesToRead.toLocaleString()} files`
                  : `${live.filesFound.toLocaleString()} files found`}
                {" · "}
                {live.added} added · {live.updated} updated · {live.removed} removed
                {live.errors > 0 && ` · ${live.errors} unreadable`}
              </p>
              <div className="admin-row admin-row--start">
                <Button icon={<Square size={14} />} onClick={() => void cancel()}>
                  Stop scan
                </Button>
              </div>
            </>
          ) : (
            <>
              <p className="ta-secondary">
                A scan reads only folders with new, changed or deleted files. A full rescan reads
                everything again, which is slower.
              </p>
              <div className="admin-row admin-row--start">
                <Button
                  variant="primary"
                  icon={<RefreshCw size={16} />}
                  onClick={() => void start(false)}
                >
                  Scan now
                </Button>
                <Button variant="ghost" onClick={() => void start(true)}>
                  Full rescan
                </Button>
              </div>
            </>
          )}
          {error && (
            <p className="admin-error" role="alert">
              {error}
            </p>
          )}
        </Glass>
      </div>

      <OnlineMetadata onChange={() => setMetadataRevision((n) => n + 1)} />
      <People />
      <ArtistOrigins revision={metadataRevision} />

      <section className="admin-stack" aria-labelledby="scan-history">
        <h2 id="scan-history" className="ta-title">
          Recent scans
        </h2>
        {jobs && jobs.length === 0 && <p className="ta-secondary">No scans yet.</p>}
        {jobs && jobs.length > 0 && (
          <Glass className="admin-panel admin-panel--flush">
            <table className="ta-table admin-table">
              <thead>
                <tr>
                  <th scope="col">Started</th>
                  <th scope="col">Result</th>
                  <th scope="col" data-numeric>
                    Files
                  </th>
                  <th scope="col" data-numeric>
                    Unreadable
                  </th>
                  <th scope="col" data-numeric>
                    Took
                  </th>
                </tr>
              </thead>
              <tbody>
                {jobs.map((j) => (
                  <tr key={j.id}>
                    <td>
                      {formatDate(j.startedAt)}
                      {j.fullRescan && <span className="admin-note"> · Full</span>}
                    </td>
                    <td data-label="Result">
                      {scanStatusText(j)}
                      {j.message && <div className="admin-note">{j.message}</div>}
                    </td>
                    <td data-numeric data-label="Files">
                      {j.filesFound.toLocaleString()}
                    </td>
                    <td data-numeric data-label="Unreadable">
                      {j.errors.toLocaleString()}
                    </td>
                    <td data-numeric data-label="Took">
                      {duration(j)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Glass>
        )}
      </section>
    </div>
  );
}
