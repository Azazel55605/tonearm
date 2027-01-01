import { useEffect, useEffectEvent, useRef, useState } from "react";
import { Button, Checkbox, Progress } from "@tonearm/design";
import { api, errorMessage, type OriginAction, type OriginStatus } from "../api";

/** The server owns this pass. Closing the page only stops progress updates. */
export function OriginPlacement({
  revision,
  onChanged,
}: {
  revision: number;
  onChanged: () => void;
}) {
  const [status, setStatus] = useState<OriginStatus>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const serial = useRef(0);
  const running = status?.state === "running";
  const refresh = useEffectEvent(async (live: () => boolean) => {
    if (busy || document.hidden) return;
    const token = ++serial.current;
    try {
      const current = await api.originStatus();
      if (!live() || token !== serial.current) return;
      setStatus(current);
      setError("");
      if (
        status &&
        (Math.floor(current.placed / 10) !== Math.floor(status.placed / 10) ||
          current.generation !== status.generation ||
          (running && current.state !== "running"))
      )
        onChanged();
    } catch (e) {
      if (live() && token === serial.current) setError(errorMessage(e));
    }
  });
  useEffect(() => {
    let live = true;
    const poll = () => {
      if (!document.hidden) void refresh(() => live);
    };
    const first = window.setTimeout(poll, 0);
    const timer = window.setInterval(poll, running ? 4000 : 20000);
    document.addEventListener("visibilitychange", poll);
    return () => {
      live = false;
      window.clearTimeout(first);
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", poll);
    };
  }, [running, revision]);
  const change = async (action: OriginAction) => {
    const token = ++serial.current;
    setBusy(true);
    setError("");
    try {
      const next = await api.controlOrigins(action);
      if (token !== serial.current) return;
      setStatus(next);
      if (next.state !== "running") onChanged();
    } catch (e) {
      if (token === serial.current) setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="admin-stack">
      <p className="ta-secondary">
        Automatic placement checks the whole library. It sends artist names or IDs to MusicBrainz
        and place names or IDs to Open-Meteo. Existing pins stay put. Uncertain matches wait for
        review.
      </p>
      {status && (
        <>
          <div className="admin-row admin-row--start">
            {running ? (
              <Button disabled={busy} onClick={() => void change({ action: "stop" })}>
                Stop placement
              </Button>
            ) : (
              <Button
                disabled={busy || !status.musicBrainz}
                onClick={() => void change({ action: "start" })}
              >
                Place artists automatically
              </Button>
            )}
            <Checkbox
              label="Place new artists after scans"
              checked={status.afterScans}
              disabled={busy || !status.musicBrainz}
              onChange={(e) => void change({ action: "afterScans", enabled: e.target.checked })}
            />
          </div>
          {!status.musicBrainz && (
            <p className="ta-secondary">
              Turn on MusicBrainz under Online metadata to look up artists. You can still enter
              places by hand.
            </p>
          )}
          {running && status.total > 0 && (
            <Progress
              value={(status.total - status.pending) / status.total}
              label="Artist placement"
            />
          )}
          {status.state !== "idle" && (
            <div role="status">
              {status.total === 0 ? (
                "No new artists to place."
              ) : (
                <>
                  {running
                    ? "Checking artists"
                    : status.state === "done"
                      ? "Placement finished"
                      : "Placement stopped"}{" "}
                  · {(status.total - status.pending).toLocaleString()} of{" "}
                  {status.total.toLocaleString()} checked · {status.placed.toLocaleString()} placed
                  · {status.review.toLocaleString()} for review
                  {status.skipped > 0 && " · " + status.skipped.toLocaleString() + " skipped"}
                  {status.failed > 0 && " · " + status.failed.toLocaleString() + " failed"}
                </>
              )}
              {running && status.message && (
                <p className="ta-secondary">
                  {status.message} Automatic retry at{" "}
                  {new Date(status.retryAt * 1000).toLocaleTimeString()}.
                </p>
              )}
            </div>
          )}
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
