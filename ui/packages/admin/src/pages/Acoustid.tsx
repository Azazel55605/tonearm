import { useEffect, useState } from "react";
import { Fingerprint } from "lucide-react";
import { Button, Checkbox, Dialog, IconButton, TextField, formatDuration } from "@tonearm/design";
import { api, type AcoustidSummary, type RecordingDecision, type RecordingMatch } from "../api";

const labels = {
  unindexed: "Choose Scan now in Folders & scans to read this file’s recording tags.",
  pending: "No AcoustID lookup yet.",
  queued: "Waiting for identification…",
  matched: "Matched automatically.",
  selected: "Using your selection.",
  missing: "No linked MusicBrainz recording found.",
  retry: "The service is busy. Tonearm will retry automatically.",
  review: "Review these recordings before choosing one.",
  ignored: "Using file tags only.",
  failed: "Couldn’t identify this track. Check the audio and the server’s fingerprinting tools.",
};

function RecordingEditor({
  match,
  onChange,
}: {
  match: RecordingMatch;
  onChange: (match: RecordingMatch) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const save = async (choice: RecordingDecision) => {
    setBusy(true);
    setError("");
    try {
      onChange(await api.setRecording(match.trackId, choice));
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="admin-stack admin-lookup">
      <p>
        {match.artist} · {match.album} · {formatDuration(match.durationMs / 1000)}
      </p>
      {match.taggedId && <p className="ta-secondary">AcoustID in file · {match.taggedId}</p>}
      {match.hasFingerprint && <p className="ta-secondary">Fingerprint stored in file</p>}
      {match.taggedRecording && (
        <a
          href={`https://musicbrainz.org/recording/${encodeURIComponent(match.taggedRecording)}`}
          target="_blank"
          rel="noreferrer"
        >
          View tagged recording on MusicBrainz
        </a>
      )}
      <p role="status" className="ta-secondary">
        {labels[match.status]}
      </p>
      {match.candidates.map((c) => (
        <div className="admin-row" key={c.recordingId}>
          <div>
            <a
              href={`https://musicbrainz.org/recording/${c.recordingId}`}
              rel="noreferrer"
              target="_blank"
            >
              {c.artist} · {c.title}
            </a>
            <p className="ta-secondary">
              {Math.round(c.score * 100)}% match
              {c.duration ? " · " + formatDuration(c.duration) : ""}
            </p>
          </div>
          {c.recordingId === match.recordingId ? (
            <span>In use</span>
          ) : (
            <Button
              disabled={
                busy ||
                Boolean(
                  match.taggedRecording && match.taggedRecording.toLowerCase() !== c.recordingId,
                )
              }
              onClick={() => void save({ action: "select", recordingId: c.recordingId })}
            >
              Use recording
            </Button>
          )}
        </div>
      ))}
      {match.status !== "unindexed" && (
        <div className="admin-row admin-row--start">
          {match.enabled && !["queued", "retry"].includes(match.status) && (
            <Button disabled={busy} onClick={() => void save({ action: "lookup" })}>
              {match.status === "pending" ? "Identify recording" : "Look up again"}
            </Button>
          )}
          {match.status !== "ignored" && (match.enabled || match.status !== "pending") && (
            <Button disabled={busy} variant="ghost" onClick={() => void save({ action: "ignore" })}>
              Use file tags only
            </Button>
          )}
        </div>
      )}
      {!match.enabled && (
        <p className="ta-secondary">
          Enable AcoustID under Folders &amp; scans → Online metadata for online lookups.
        </p>
      )}
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

export function RecordingLookup({ id, title }: { id: number; title: string }) {
  const [open, setOpen] = useState(false);
  const [match, setMatch] = useState<RecordingMatch>();
  const [error, setError] = useState("");
  useEffect(() => {
    if (!open || (match && (!match.enabled || !["queued", "retry"].includes(match.status)))) return;
    let live = true;
    const timer = setTimeout(
      () => {
        void api.recording(id).then(
          (next) => {
            if (live) setMatch(next);
          },
          (e: Error) => {
            if (live) setError(e.message);
          },
        );
      },
      match ? (match.status === "queued" ? 2000 : 10000) : 0,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [id, open, match]);
  return (
    <>
      <IconButton
        label={`Recording details for ${title}`}
        icon={<Fingerprint size={18} />}
        onClick={() => {
          setOpen(true);
          setError("");
          setMatch(undefined);
        }}
      />
      {open && (
        <Dialog open title={title} onClose={() => setOpen(false)}>
          {match && <RecordingEditor match={match} onChange={setMatch} />}
          {error && (
            <p className="admin-error" role="alert">
              {error}
            </p>
          )}
          {!match && !error && <p>Loading recording…</p>}
        </Dialog>
      )}
    </>
  );
}

export function AcoustidSettings() {
  const [open, setOpen] = useState(false);
  return (
    <details className="admin-lookup" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>AcoustID · Identify recordings</summary>
      {open && <SettingsForm />}
    </details>
  );
}

function SettingsForm() {
  const [data, setData] = useState<AcoustidSummary>();
  const [enabled, setEnabled] = useState(false);
  const [automatic, setAutomatic] = useState(true);
  const [app, setApp] = useState("");
  const [user, setUser] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    void api.acoustid().then(
      (next) => {
        if (live) {
          setData(next);
          setEnabled(next.enabled);
          setAutomatic(next.mode === "missing");
        }
      },
      (e: Error) => {
        if (live) setError(e.message);
      },
    );
    return () => {
      live = false;
    };
  }, []);
  useEffect(() => {
    if (!data?.pending || busy) return;
    let live = true;
    const timer = setTimeout(() => {
      void api.acoustid().then(
        (next) => {
          if (live) {
            setData(next);
            if (!next.enabled) setEnabled(false);
          }
        },
        (e: Error) => {
          if (live) setError(e.message);
        },
      );
    }, 5000);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [data, busy]);
  const save = async (action: "save" | "forget" | "refresh") => {
    setBusy(true);
    setError("");
    try {
      const result =
        action === "refresh"
          ? await api.acoustid()
          : await api.setAcoustid({
              enabled: action !== "forget" && enabled,
              mode: automatic ? "missing" : "manual",
              ...(action === "forget"
                ? { forgetKeys: true }
                : {
                    ...(app.trim() && { applicationKey: app.trim() }),
                    ...(user.trim() && { userKey: user.trim() }),
                  }),
            });
      setData(result);
      if (action !== "refresh") {
        setApp("");
        setUser("");
        setEnabled(result.enabled);
      }
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="admin-stack">
      {data && (
        <>
          <p className="ta-secondary">
            {data.tagged} tracks with AcoustID tags · {data.fingerprints} with saved fingerprints
          </p>
          {data.unindexed > 0 && (
            <p>Choose Scan now to read recording tags on {data.unindexed} existing tracks.</p>
          )}
          <Checkbox
            label="Enable AcoustID"
            checked={enabled}
            disabled={busy}
            onChange={(e) => setEnabled(e.target.checked)}
            hint="Send the tagged ID or a fingerprint and duration to AcoustID. Tonearm uses a saved fingerprint when available and generates one locally otherwise. Audio stays on the server."
          />
          <Checkbox
            label="Identify tracks with missing tags automatically"
            checked={automatic}
            disabled={!enabled || busy}
            onChange={(e) => setAutomatic(e.target.checked)}
            hint="Only tracks missing a title, artist or album qualify. Tracks with a MusicBrainz recording ID are skipped."
          />
          <p className="ta-secondary">
            Get an{" "}
            <a href="https://acoustid.org/new-application" rel="noreferrer" target="_blank">
              application key
            </a>{" "}
            and a{" "}
            <a href="https://acoustid.org/api-key" rel="noreferrer" target="_blank">
              user key
            </a>{" "}
            for this shared library. AcoustID requires both from 1 January 2027.
          </p>
          <TextField
            type="password"
            autoComplete="off"
            label="Application key"
            disabled={busy}
            value={app}
            placeholder={
              data.hasApplicationKey ? "Saved · leave blank to keep" : "AcoustID application key"
            }
            onChange={(e) => setApp(e.target.value)}
          />
          <TextField
            type="password"
            autoComplete="off"
            label="User key"
            disabled={busy}
            value={user}
            placeholder={data.hasUserKey ? "Saved · leave blank to keep" : "AcoustID user key"}
            onChange={(e) => setUser(e.target.value)}
          />
          <div className="admin-row admin-row--start">
            <Button
              disabled={busy || (enabled && !data.hasApplicationKey && !app.trim())}
              onClick={() => void save("save")}
            >
              Save AcoustID settings
            </Button>
            {data.hasApplicationKey && (
              <Button variant="ghost" disabled={busy} onClick={() => void save("forget")}>
                Disable and forget keys
              </Button>
            )}
            <Button variant="ghost" disabled={busy} onClick={() => void save("refresh")}>
              Refresh recordings
            </Button>
          </div>
          <p className="ta-secondary" role="status">
            {data.enabled ? "On" : "Off"} · {data.matched} matched · {data.pending} pending ·{" "}
            {data.missing} without a match · {data.failed} failed
          </p>
          {data.message && <p role="status">{data.message}</p>}
          <p className="ta-secondary">
            To identify a track manually, open its fingerprint button in an album or folder.
          </p>
          {data.reviewCount > 0 && (
            <h3 className="ta-label">Review recordings ({data.reviewCount})</h3>
          )}
          {data.review.map((match) => (
            <details key={match.trackId} className="admin-lookup">
              <summary>
                {match.artist} · {match.title}
              </summary>
              <RecordingEditor match={match} onChange={() => void save("refresh")} />
            </details>
          ))}
        </>
      )}
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
