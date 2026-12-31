/** Bookmarks and chapters of a track, and the A and B markers that repeat a passage. */
import { useEffect, useEffectEvent, useRef, useState, type FormEvent } from "react";
import { BookmarkPlus, Pencil, Trash2 } from "lucide-react";
import {
  Button,
  Dialog,
  IconButton,
  MIN_LOOP_SEC,
  TextField,
  formatDuration,
  type LoopControl,
} from "@tonearm/design";
import { errorText, inTauri, type Track } from "./bridge";
import type { Target } from "./castBridge";
import { chapters, passage, type Bookmark, type Passage } from "./personal";
import {
  NAME_MAX,
  scopeOf,
  useKeyed,
  usePersonal,
  useProblem,
  type PersonalApi,
} from "./personalTools";
import { Problem } from "./screens";
import { NEEDS_SERVER } from "./sources";
import type { Player } from "./usePlayer";

const time = (ms: number) => formatDuration(ms / 1000);

type Editing = { id?: string; name: string; positionMs: number };

export function MarksDialog({
  track,
  positionMs,
  canJump,
  sheet,
  onJump,
  onClose,
}: {
  track: Track;
  /** Where it's playing, or null when it isn't the current track. */
  positionMs: number | null;
  /** False for a live station's track, which plays for everyone. */
  canJump: boolean;
  sheet: boolean;
  onJump: (track: Track, positionMs: number) => void;
  onClose: () => void;
}) {
  const tools = usePersonal();
  const problem = useProblem();
  const api = tools?.api(scopeOf(track.id)) ?? null;
  const key = api ? `marks/${track.id}` : null;
  const marks = useKeyed(key, () => (api as PersonalApi).bookmarks(track.id));
  const parts = useKeyed(key, () => chapters(track.id));
  const [editing, setEditing] = useState<Editing | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const jump = (ms: number) => {
    onJump(track, ms);
    onClose();
  };
  const save = (e: FormEvent) => {
    e.preventDefault();
    if (!editing || !api) return;
    const name = editing.name.trim();
    if (!name) return setError("Enter a name.");
    setBusy(true);
    api
      .saveBookmark(track.id, editing.positionMs, name, editing.id)
      .then(
        () => {
          setEditing(null);
          setError(null);
          marks.reload();
        },
        (err: unknown) => setError(errorText(err)),
      )
      .finally(() => setBusy(false));
  };
  const remove = (b: Bookmark) =>
    api
      ?.deleteBookmark(b.id)
      .catch((e: unknown) => problem(`Couldn't delete ${b.name}`, e))
      .finally(marks.reload);
  const edit = (next: Editing) => {
    setError(null);
    setEditing(next);
  };
  return (
    <Dialog
      open
      onClose={onClose}
      variant={sheet ? "sheet" : "dialog"}
      swipeToClose={sheet}
      title="Bookmarks and chapters"
      className="app-marks"
    >
      <div className="app-marks__body">
        <p className="ta-secondary">
          {track.title} · {track.artist.name}
        </p>
        {!api && <Problem message={NEEDS_SERVER} />}
        <section aria-label="Bookmarks" className="app-marks__section">
          <h3 className="ta-label">Bookmarks</h3>
          {marks.error && <Problem message={marks.error} />}
          {marks.data?.length === 0 && !editing && (
            <p className="ta-secondary">
              {positionMs === null
                ? "No bookmarks yet. Play this track to save a moment in it."
                : "No bookmarks yet."}
            </p>
          )}
          {!!marks.data?.length && (
            <ul className="app-marks__list">
              {marks.data.map((b) => (
                <li key={b.id}>
                  <button
                    type="button"
                    className="app-marks__jump"
                    disabled={!canJump}
                    onClick={() => jump(b.positionMs)}
                  >
                    <span className="ta-data ta-secondary">{time(b.positionMs)}</span>
                    <span>{b.name}</span>
                  </button>
                  <IconButton
                    label={`Edit ${b.name}`}
                    icon={<Pencil size={16} />}
                    onClick={() => edit({ id: b.id, name: b.name, positionMs: b.positionMs })}
                  />
                  <IconButton
                    label={`Delete ${b.name}`}
                    icon={<Trash2 size={16} />}
                    onClick={() => void remove(b)}
                  />
                </li>
              ))}
            </ul>
          )}
          {editing ? (
            <form className="app-marks__form" onSubmit={save}>
              <TextField
                label={`Name for ${time(editing.positionMs)}`}
                value={editing.name}
                autoFocus
                maxLength={NAME_MAX}
                error={error}
                onChange={(e) => {
                  setError(null);
                  setEditing({ ...editing, name: e.target.value });
                }}
              />
              <div className="app-marks__buttons">
                {editing.id && positionMs !== null && (
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => setEditing({ ...editing, positionMs })}
                  >
                    Move to {time(positionMs)}
                  </Button>
                )}
                <Button size="sm" onClick={() => setEditing(null)}>
                  Cancel
                </Button>
                <Button size="sm" variant="primary" type="submit" disabled={busy}>
                  Save bookmark
                </Button>
              </div>
            </form>
          ) : (
            api &&
            positionMs !== null && (
              <Button
                icon={<BookmarkPlus size={16} />}
                onClick={() => edit({ name: `Bookmark at ${time(positionMs)}`, positionMs })}
              >
                Bookmark {time(positionMs)}
              </Button>
            )
          )}
        </section>
        {!!parts.data?.length && (
          <section aria-label="Chapters" className="app-marks__section">
            <h3 className="ta-label">Chapters</h3>
            <ol className="app-marks__list">
              {parts.data.map((c, i) => (
                <li key={`${c.positionMs}-${i}`}>
                  <button
                    type="button"
                    className="app-marks__jump"
                    disabled={!canJump}
                    aria-current={
                      positionMs !== null &&
                      positionMs >= c.positionMs &&
                      positionMs < (parts.data?.[i + 1]?.positionMs ?? Infinity)
                        ? "true"
                        : undefined
                    }
                    onClick={() => jump(c.positionMs)}
                  >
                    <span className="ta-data ta-secondary">{time(c.positionMs)}</span>
                    <span>{c.title || `Chapter ${i + 1}`}</span>
                  </button>
                </li>
              ))}
            </ol>
          </section>
        )}
      </div>
    </Dialog>
  );
}

/** A passage can repeat only in a file this device plays itself, with a known length. */
export const canLoop = (track: Track | null, native: boolean): track is Track =>
  !!track && native && !track.provider && !track.ambient && track.durationMs > MIN_LOOP_SEC * 1000;

/**
 * The loop markers of the current track. The engine owns the passage; only an A waiting for
 * its B is kept here, and it's dropped with the track or output it was set on.
 */
export function useLoop(
  track: Track | null,
  native: boolean,
  positionMs: number,
  output: string,
): LoopControl | undefined {
  const problem = useProblem();
  const [active, setActive] = useState<Passage | null>(null);
  const [draft, setDraft] = useState<{ key: string; a: number } | null>(null);
  useEffect(() => {
    if (!inTauri()) return;
    let live = true;
    let heard = false;
    const receive = (value: Passage | null) => {
      if (!live) return;
      heard = true;
      setActive(value);
      if (value) setDraft(null);
    };
    const off = passage.listen(receive);
    off.catch(() => undefined);
    // An event that came first is newer than this answer.
    passage.get().then(
      (value) => !heard && receive(value),
      () => undefined,
    );
    return () => {
      live = false;
      void off.then(
        (stop) => stop(),
        () => undefined,
      );
    };
  }, []);
  const key = canLoop(track, native) ? `${track.id}/${output}` : null;
  if (draft && draft.key !== key) setDraft(null);
  if (!key || !track) return undefined;
  const now = Math.max(0, Math.round(Math.min(positionMs, track.durationMs)));
  const range = active?.id === String(track.id) ? active : null;
  const waiting = draft?.key === key ? draft.a : null;
  const least = MIN_LOOP_SEC * 1000;
  const send = (next: [number, number] | null) =>
    void passage
      .set(track.id, next)
      .catch((e: unknown) =>
        problem(next ? "Couldn't repeat this passage" : "Couldn't clear the loop", e),
      );
  return {
    markers: range
      ? { a: range.a / 1000, b: range.b / 1000 }
      : waiting === null
        ? null
        : { a: waiting / 1000, b: null },
    onSetA: () => {
      // Inside a loop, A moves; anywhere else a new passage starts.
      if (range && range.b - now >= least) return send([now, range.b]);
      if (range) send(null);
      setDraft({ key, a: now });
    },
    onSetB: () => {
      const a = range?.a ?? waiting;
      if (a !== null && now - a >= least) send([a, now]);
    },
    onClear: () => {
      setDraft(null);
      if (range) send(null);
    },
  };
}

/** How long a track may take to start before a jump into it is given up. */
const START_MS = 30_000;

/**
 * Starts a track at a moment in it. The seek waits until the track really plays: sent
 * sooner it would move the track before it.
 */
export function usePlayFrom(p: Player, target: Target | null, live: boolean) {
  const pending = useRef<{
    id: number;
    ms: number;
    before: number | null;
    until: number;
    target: Target | null;
  } | null>(null);
  const id = p.current?.id ?? null;
  const started = p.playing && (target !== null || p.signalPath.stages.length > 0);
  const { error, seek } = p;
  const move = useEffectEvent((ms: number) => seek(ms / 1000));
  useEffect(() => {
    const next = pending.current;
    if (!next) return;
    // A replacement output may already be playing the requested track.
    // Only the player that received the load should get this seek.
    if (
      target !== next.target ||
      error ||
      Date.now() > next.until ||
      (id !== next.id && id !== next.before)
    ) {
      pending.current = null;
      return;
    }
    if (id !== next.id || !started) return;
    pending.current = null;
    move(next.ms);
  }, [id, started, error, target]);
  return (tracks: Track[], start: number, ms: number) => {
    const track = tracks[start];
    if (!track) return;
    pending.current = null;
    // A station's track is everyone's: jumping starts it here instead.
    if (track.id === id && p.state !== "stopped" && !live) {
      seek(ms / 1000);
      if (!p.playing) p.playPause();
      return;
    }
    pending.current = { id: track.id, ms, before: id, until: Date.now() + START_MS, target };
    p.playTracks(tracks, start);
  };
}
