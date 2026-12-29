import { useCallback, useEffect, useRef, useState } from "react";
import { Button, Checkbox, Dialog, Glass, formatDuration } from "@tonearm/design";
import { api, ApiError, errorMessage } from "../api";
import type { PendingMove } from "../management";
import { useScanEnd } from "../useScanEnd";

const folderOf = (path: string) => path.slice(0, path.lastIndexOf("/")) || "/";
const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);
const files = (n: number) => `${n.toLocaleString()} ${n === 1 ? "file" : "files"}`;

function grouped(moves: PendingMove[]) {
  const groups = new Map<string, { from: string; to: string; moves: PendingMove[] }>();
  for (const m of moves) {
    const from = folderOf(m.fromPath);
    const to = folderOf(m.toPath);
    const key = JSON.stringify([from, to]);
    const group = groups.get(key) ?? { from, to, moves: [] };
    group.moves.push(m);
    groups.set(key, group);
  }
  return [...groups];
}

/** Files found at a new path, waiting for an admin to say what happened. */
export function Moves() {
  const [moves, setMoves] = useState<PendingMove[]>([]);
  /** Choices that differ from the default: certain pairs on, ambiguous ones off. */
  const [choices, setChoices] = useState(() => new Map<string, boolean>());
  const [separating, setSeparating] = useState<string[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const live = useRef(true);
  const version = useRef(0);

  const load = useCallback(async () => {
    const request = ++version.current;
    try {
      const next = await api.moves();
      if (!live.current || request !== version.current) return;
      setMoves(next.moves);
      setSeparating(null);
    } catch (e) {
      // Older servers have no moves to review.
      if (
        live.current &&
        request === version.current &&
        !(e instanceof ApiError && e.status === 404)
      )
        setError(errorMessage(e));
    }
  }, []);
  useEffect(() => {
    live.current = true;
    const first = setTimeout(() => void load(), 0);
    return () => {
      live.current = false;
      clearTimeout(first);
    };
  }, [load]);
  useScanEnd(() => {
    setSeparating(null);
    void load();
  });

  const isOn = (m: PendingMove) => choices.get(m.id) ?? !m.ambiguous;
  const selected = moves.filter(isOn);
  const toggle = (rows: PendingMove[], on: boolean) => {
    const next = new Map(choices);
    for (const m of rows) {
      next.set(m.id, on);
      // One file moved to one place, so choosing a pair rules out its rivals.
      if (on && m.ambiguous)
        for (const other of moves)
          if (other.id !== m.id && (other.fromPath === m.fromPath || other.toPath === m.toPath))
            next.set(other.id, false);
    }
    setChoices(next);
  };

  const decide = async (action: "relink" | "separate", ids: string[]) => {
    setBusy(true);
    setError(null);
    try {
      const { scanId, reviewed } = await api.decideMoves(action, ids);
      setSeparating(null);
      setStatus(`${files(reviewed)} reviewed. Updating the library…`);
      let job = await api.scan(scanId);
      while (job.status === "running" && live.current) {
        await new Promise((r) => setTimeout(r, 1500));
        job = await api.scan(scanId);
      }
      setStatus(
        [
          job.status === "completed" ? `${files(reviewed)} reviewed.` : "The scan didn't finish.",
          job.errors > 0 && `${files(job.errors)} couldn't be read.`,
          job.message,
        ]
          .filter(Boolean)
          .join(" "),
      );
    } catch (e) {
      setSeparating(null);
      setStatus(null);
      setError(errorMessage(e));
    } finally {
      // Also after a conflict: the pairs on screen may be stale.
      await load();
      setBusy(false);
    }
  };

  if (!moves.length && !status && !error) return null;
  return (
    <Glass as="section" className="admin-panel" aria-labelledby="moves-title">
      <h2 id="moves-title" className="ta-title">
        Moved files
      </h2>
      {moves.length > 0 && (
        <p className="ta-secondary">
          These files are gone from one place, and identical ones are at another. Link them to keep
          their playlists, favourites and history. Until you decide, both folders wait and the
          tracks may not play.
        </p>
      )}
      {status && <p role="status">{status}</p>}
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
      {grouped(moves).map(([key, group]) => {
        const certain = group.moves.filter((m) => !m.ambiguous);
        const unsure = group.moves.filter((m) => m.ambiguous);
        const on = certain.filter(isOn).length;
        return (
          <section key={key} className="admin-move" aria-label={`Moved from ${group.from}`}>
            <p>
              <span className="ta-secondary">From </span>
              <span className="ta-data admin-path">{group.from}</span>
              <br />
              <span className="ta-secondary">to </span>
              <span className="ta-data admin-path">{group.to}</span>
            </p>
            {certain.length > 0 && (
              <>
                <Checkbox
                  label={`${files(certain.length)} with one match`}
                  hint={on > 0 && on < certain.length ? `${on} selected` : undefined}
                  checked={on === certain.length}
                  disabled={busy}
                  onChange={(e) => toggle(certain, e.target.checked)}
                />
                <details>
                  <summary>Choose files one by one</summary>
                  <Pairs moves={certain} isOn={isOn} busy={busy} toggle={toggle} />
                </details>
              </>
            )}
            {unsure.length > 0 && (
              <>
                <p>
                  These files have more than one possible match. Choose the right pairs yourself.
                </p>
                <Pairs moves={unsure} isOn={isOn} busy={busy} toggle={toggle} />
              </>
            )}
          </section>
        );
      })}
      {moves.length > 0 && (
        <div className="admin-row admin-row--start">
          <Button
            variant="primary"
            disabled={busy || selected.length === 0}
            onClick={() =>
              void decide(
                "relink",
                selected.map((m) => m.id),
              )
            }
          >
            Link {files(selected.length)}
          </Button>
          <Button
            variant="ghost"
            disabled={busy || selected.length === 0}
            onClick={() => setSeparating(selected.map((m) => m.id))}
          >
            Treat as different files…
          </Button>
        </div>
      )}
      <Dialog
        open={separating !== null}
        onClose={() => setSeparating(null)}
        title="Treat these as different files?"
        actions={
          <>
            <Button variant="ghost" onClick={() => setSeparating(null)}>
              Go back
            </Button>
            <Button
              variant="primary"
              disabled={busy}
              onClick={() => separating && void decide("separate", separating)}
            >
              Remove old, add new
            </Button>
          </>
        }
      >
        <p>
          The next scan treats the {files(separating?.length ?? 0)} at the new paths as new tracks
          unless another possible match still needs review. Playlists, favourites and history
          don&apos;t carry over to new tracks. The files on disk stay as they are.
        </p>
      </Dialog>
    </Glass>
  );
}

function Pairs({
  moves,
  isOn,
  busy,
  toggle,
}: {
  moves: PendingMove[];
  isOn: (m: PendingMove) => boolean;
  busy: boolean;
  toggle: (rows: PendingMove[], on: boolean) => void;
}) {
  return (
    <div className="admin-move__pairs">
      {moves.map((m) => (
        <Checkbox
          key={m.id}
          label={
            m.ambiguous || nameOf(m.fromPath) !== nameOf(m.toPath)
              ? `${nameOf(m.fromPath)} to ${nameOf(m.toPath)}`
              : nameOf(m.fromPath)
          }
          hint={
            m.offsets.length > 1
              ? `CUE sheet with ${m.offsets.length} tracks, starting at ${m.offsets.map((ms) => formatDuration(ms / 1000)).join(", ")}`
              : undefined
          }
          checked={isOn(m)}
          disabled={busy}
          onChange={(e) => toggle([m], e.target.checked)}
        />
      ))}
    </div>
  );
}
