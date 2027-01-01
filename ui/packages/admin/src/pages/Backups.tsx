import { useCallback, useEffect, useRef, useState } from "react";
import { Button, Checkbox, Dialog, Glass, TextField } from "@tonearm/design";
import { api, errorMessage, formatBytes, formatDate, plainReason } from "../api";
import type { BackupPreview, BackupStatus } from "../management";

const countLabels: [string, string][] = [
  ["tracks", "Tracks"],
  ["albums", "Albums"],
  ["artwork", "Covers"],
  ["users", "Users"],
  ["playlists", "Playlists"],
  ["plays", "Plays"],
  ["favourites", "Favourites"],
  ["stations", "Radio stations"],
  ["overrides", "Folder details"],
  ["receivers", "Receivers"],
];

/** Snapshot names are safe in a shell, but quoting them costs nothing. */
const quoted = (s: string) => `'${s.replaceAll("'", `'\\''`)}'`;

/** Snapshots of the catalog and settings: schedule, make, check, and how to restore. */
export function Backups() {
  const [status, setStatus] = useState<BackupStatus | null>(null);
  const [edit, setEdit] = useState<{ enabled: boolean; hours: string; retain: string } | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [checking, setChecking] = useState<string | null>(null);
  const [preview, setPreview] = useState<BackupPreview | null>(null);
  const live = useRef(true);

  const load = useCallback(async () => {
    const next = await api.backups();
    if (live.current) setStatus(next);
  }, []);
  useEffect(() => {
    live.current = true;
    const first = setTimeout(
      () => void load().catch((e: unknown) => live.current && setError(errorMessage(e))),
      0,
    );
    return () => {
      live.current = false;
      clearTimeout(first);
    };
  }, [load]);
  // Often while one is being made; otherwise only so a scheduled one shows up.
  const running = status?.running ?? false;
  useEffect(() => {
    const timer = setInterval(
      () => {
        if (!document.hidden) void load().catch(() => undefined);
      },
      running ? 2000 : 60_000,
    );
    return () => clearInterval(timer);
  }, [load, running]);

  const run = async (action: () => Promise<string | null>) => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      setNotice(await action());
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      await load().catch(() => undefined);
      setBusy(false);
    }
  };

  const problem = error && (
    <p className="admin-error" role="alert">
      {error}
    </p>
  );
  if (!status)
    return (
      <Glass as="section" className="admin-panel" aria-labelledby="backups-title">
        <h2 id="backups-title" className="ta-title">
          Backups
        </h2>
        {problem || <p role="status">Loading…</p>}
      </Glass>
    );

  const { schedule } = status;
  const form = edit ?? {
    enabled: schedule.enabled,
    hours: String(schedule.intervalHours),
    retain: String(schedule.retain),
  };
  const whole = (text: string, max: number) =>
    /^\d+$/.test(text.trim()) && Number(text) >= 1 && Number(text) <= max;
  const hoursOk = whole(form.hours, 8760);
  const retainOk = whole(form.retain, 365);
  return (
    <Glass as="section" className="admin-panel" aria-labelledby="backups-title">
      <h2 id="backups-title" className="ta-title">
        Backups
      </h2>
      <p className="ta-secondary">
        A snapshot holds the catalog, accounts, playlists, history and settings, but no music. It
        isn&apos;t encrypted and contains password hashes and file paths, so keep it somewhere
        private.
      </p>
      <dl className="admin-facts">
        <div>
          <dt>Saved in</dt>
          <dd className="ta-data admin-path">{status.directory}</dd>
        </div>
        <div>
          <dt>Last good backup</dt>
          <dd>{schedule.lastSuccess ? formatDate(schedule.lastSuccess) : "None yet"}</dd>
        </div>
        <div>
          <dt>Next backup</dt>
          <dd>
            {status.nextAt === null
              ? "Not scheduled"
              : status.nextAt === 0
                ? "Within a minute"
                : formatDate(status.nextAt)}
          </dd>
        </div>
      </dl>
      {status.directoryError && (
        <p className="admin-error" role="alert">
          The backup folder can&apos;t be used: {plainReason(status.directoryError)}
        </p>
      )}
      {schedule.lastError && !running && (
        <p className="admin-error" role="alert">
          The last attempt
          {schedule.lastAttempt ? ` on ${formatDate(schedule.lastAttempt)}` : ""} failed:{" "}
          {plainReason(schedule.lastError)}
        </p>
      )}
      <form
        className="admin-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!hoursOk || !retainOk) return;
          void run(async () => {
            await api.saveBackups({
              enabled: form.enabled,
              intervalHours: Number(form.hours),
              retain: Number(form.retain),
            });
            await load();
            setEdit(null);
            return "Schedule saved.";
          });
        }}
      >
        <Checkbox
          label="Back up on a schedule"
          checked={form.enabled}
          onChange={(e) => setEdit({ ...form, enabled: e.target.checked })}
        />
        <div className="admin-pair">
          <TextField
            label="Hours between backups"
            inputMode="numeric"
            value={form.hours}
            error={hoursOk ? null : "Enter 1 to 8,760 hours."}
            onChange={(e) => setEdit({ ...form, hours: e.target.value })}
          />
          <TextField
            label="Snapshots to keep"
            hint="Older ones are deleted after a new backup is checked."
            inputMode="numeric"
            value={form.retain}
            error={retainOk ? null : "Enter 1 to 365 snapshots."}
            onChange={(e) => setEdit({ ...form, retain: e.target.value })}
          />
        </div>
        <div className="admin-row admin-row--start">
          <Button type="submit" variant="primary" disabled={!edit || busy || !hoursOk || !retainOk}>
            Save schedule
          </Button>
          <Button
            variant="ghost"
            disabled={busy || running}
            onClick={() =>
              void run(async () => {
                await api.createBackup();
                return null;
              })
            }
          >
            {running ? "Backing up…" : "Back up now"}
          </Button>
        </div>
      </form>
      {problem}
      {(notice || running) && <p role="status">{running ? "Making a backup…" : notice}</p>}

      <h3 className="ta-title">Snapshots</h3>
      {status.snapshots.length === 0 ? (
        <p className="ta-secondary">No snapshots yet.</p>
      ) : (
        <ul className="admin-changes" role="list">
          {status.snapshots.map((s) => (
            <li key={s.id} className="admin-snapshot">
              <span>{formatDate(s.createdAt)}</span>
              <span className="ta-data ta-secondary">{formatBytes(s.bytes)}</span>
              <Button
                size="sm"
                variant="ghost"
                disabled={checking !== null}
                aria-label={`Check the snapshot from ${formatDate(s.createdAt)}`}
                onClick={() => {
                  setChecking(s.id);
                  setError(null);
                  api
                    .previewBackup(s.id)
                    .then(setPreview, (e: unknown) =>
                      setError(`This snapshot can't be restored: ${errorMessage(e)}`),
                    )
                    .finally(() => setChecking(null));
                }}
              >
                {checking === s.id ? "Checking…" : "Check and restore…"}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <Dialog
        open={preview !== null}
        onClose={() => setPreview(null)}
        title="Restore a snapshot"
        className="ta-dialog--wide"
      >
        {preview && <Restore preview={preview} />}
      </Dialog>
    </Glass>
  );
}

function Restore({ preview: p }: { preview: BackupPreview }) {
  const [copied, setCopied] = useState<string | null>(null);
  const command = `tonearm-server restore ${quoted(p.id)} ${quoted(p.sha256)}`;
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(command);
      setCopied("Copied.");
    } catch {
      // Browsers only allow copying on HTTPS and localhost.
      setCopied("Your browser didn't allow copying. Select the command and copy it.");
    }
  };
  const list = (title: string, items: string[]) => (
    <section>
      <h3 className="ta-label">{title}</h3>
      <ul>
        {items.map((i) => (
          <li key={i}>{i}</li>
        ))}
      </ul>
    </section>
  );
  return (
    <div className="admin-stack admin-restore">
      <p>
        The snapshot from {formatDate(p.createdAt)} is complete and undamaged. That doesn&apos;t
        prove where it came from, so only restore snapshots you trust.
      </p>
      <dl className="admin-facts">
        {countLabels.map(
          ([key, label]) =>
            p.counts[key] !== undefined && (
              <div key={key}>
                <dt>{label}</dt>
                <dd className="ta-data">{p.counts[key].toLocaleString()}</dd>
              </div>
            ),
        )}
      </dl>
      <section>
        <h3 className="ta-label">Music folders it expects</h3>
        <ul>
          {p.mounts.map((m) => (
            <li key={m.path}>
              <span className="ta-data admin-path">{m.path}</span>{" "}
              <span className="ta-secondary">
                {m.available ? "A folder exists here" : "Not found on this server"}
              </span>
            </li>
          ))}
        </ul>
        <p className="ta-secondary">
          Check that your music is really mounted at these paths before you start the server again.
        </p>
      </section>
      <div className="admin-restore__lists">
        {list("Restores", p.includes)}
        {list("Doesn't restore", p.excludes)}
        {list("Replaces these files", p.replaces)}
        {list("Afterwards", [...p.reentry, "Turn the backup schedule on again"])}
      </div>
      <section>
        <h3 className="ta-label">Restore it</h3>
        <p>
          Stop the server first. Then run this with the same image, settings folder and backup
          folder. The server keeps the current files in a folder whose name starts with{" "}
          <span className="ta-data">before-restore-</span>.
        </p>
        <pre className="admin-command ta-data" tabIndex={0} aria-label="Restore command">
          {command}
        </pre>
        <div className="admin-row admin-row--start">
          <Button onClick={() => void copy()}>Copy command</Button>
          {copied && <span role="status">{copied}</span>}
        </div>
      </section>
    </div>
  );
}
