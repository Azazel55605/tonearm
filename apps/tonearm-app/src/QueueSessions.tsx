/** Undo and redo for this player's queue, and queues saved by name on this device. */
import { useCallback, useEffect, useRef, useState } from "react";
import { FolderOpen, MoreHorizontal, Play, Redo2, Save, Undo2 } from "lucide-react";
import {
  Button,
  Dialog,
  IconButton,
  ItemMenu,
  TextField,
  formatDuration,
  type MenuPoint,
} from "@tonearm/design";
import { errorText, player } from "./bridge";
import {
  sessions,
  type SavedSession,
  type SessionDirectory,
  type SessionGuard,
} from "./continuity";
import { ago } from "./listening";
import { useNoticeStore } from "./notices";

/** The automatic checkpoint, which can't be deleted. */
export const LAST_SESSION = "last";
export const QUEUE_NAME_LENGTH = 80;

/** A name that says when, so saving takes one press. */
export const suggestedQueueName = (now = new Date()) =>
  `Queue, ${now.toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })}`;

/** What a saved queue holds and where it continues. */
export function describeSession(s: SavedSession, now = Date.now()) {
  return [
    s.trackCount === 1 ? "1 track" : `${s.trackCount.toLocaleString("en")} tracks`,
    `continues at track ${s.index + 1}, ${formatDuration(s.positionMs / 1000)}`,
    s.radio && "with radio",
    ago(s.updatedAt, now).toLowerCase(),
  ]
    .filter(Boolean)
    .join(" · ");
}

/**
 * The saved queues and what can be undone, read again when the player says so. An edit uses the
 * guard of the directory on screen; one that conflicts shows why and is never sent again.
 */
export function useQueueSessions(onError: (message: string) => void) {
  const [directory, setDirectory] = useState<SessionDirectory | null>(null);
  const [busy, setBusy] = useState(false);
  const working = useRef(false);
  const version = useRef(0);
  const refresh = useCallback(async () => {
    const v = ++version.current;
    // Without the app's own player there is nothing to undo or save.
    const next = await sessions.get().catch(() => null);
    if (v === version.current && next) setDirectory(next);
  }, []);
  useEffect(() => {
    const first = setTimeout(() => void refresh(), 0);
    const stop = sessions.onChange(() => void refresh()).catch(() => undefined);
    return () => {
      clearTimeout(first);
      void stop.then((off) => off?.());
    };
  }, [refresh]);
  /** Runs one request at a time. True once it's done. */
  const run = async (action: (guard: SessionGuard) => Promise<unknown>) => {
    if (!directory || working.current) return false;
    working.current = true;
    setBusy(true);
    try {
      await action(directory.guard);
      return true;
    } catch (e) {
      onError(errorText(e));
      return false;
    } finally {
      await refresh();
      working.current = false;
      setBusy(false);
    }
  };
  return { directory, busy, run };
}

/** Nothing can be edited while this device follows another player's queue. */
export const editsLocked = (d: SessionDirectory, tracks: number) =>
  tracks > 0 && !d.canSave && !d.canUndo && !d.canRedo;

/** Undo, Redo and the saved queues, beside the other queue actions. */
export function QueueSessions({ tracks, narrow }: { tracks: number; narrow: boolean }) {
  const notices = useNoticeStore();
  const [problem, setProblem] = useState<string | null>(null);
  const [view, setView] = useState<"save" | "list" | null>(null);
  const [menu, setMenu] = useState<MenuPoint | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const { directory, busy, run } = useQueueSessions((message) =>
    // A dialog covers the notices.
    view ? setProblem(message) : notices?.show({ id: "queue-edit", tone: "problem", message }),
  );
  if (!directory || editsLocked(directory, tracks)) return null;
  const show = (next: "save" | "list" | null) => {
    setProblem(null);
    setView(next);
  };
  const history = [
    {
      label: "Undo queue change",
      icon: (size: number) => <Undo2 size={size} />,
      disabled: busy || !directory.canUndo,
      onSelect: () => void run((guard) => sessions.edit(guard, "undo")),
    },
    {
      label: "Redo queue change",
      icon: (size: number) => <Redo2 size={size} />,
      disabled: busy || !directory.canRedo,
      onSelect: () => void run((guard) => sessions.edit(guard, "redo")),
    },
  ];
  const variant = narrow ? "sheet" : "dialog";
  return (
    <>
      {!narrow &&
        history.map((h) => (
          <IconButton
            key={h.label}
            label={h.label}
            icon={h.icon(18)}
            disabled={h.disabled}
            onClick={h.onSelect}
          />
        ))}
      <IconButton
        label={narrow ? "Undo, redo and saved queues" : "Saved queues and more"}
        icon={<MoreHorizontal size={18} />}
        aria-haspopup="menu"
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ x: r.left, y: r.bottom + 4, touch: false });
          setMenuOpen(true);
        }}
      />
      <ItemMenu
        open={menuOpen}
        onClose={() => setMenuOpen(false)}
        title="Queue"
        at={menu}
        sheet={narrow}
        groups={[
          ...(narrow ? [history.map((h) => ({ ...h, icon: h.icon(16) }))] : []),
          [
            {
              label: "Save queue…",
              icon: <Save size={16} />,
              disabled: !directory.canSave,
              onSelect: () => show("save"),
            },
            {
              label: "Saved queues",
              icon: <FolderOpen size={16} />,
              onSelect: () => show("list"),
            },
          ],
        ]}
      />
      <Dialog
        open={view === "save"}
        onClose={() => show(null)}
        title="Save queue"
        variant={variant}
      >
        {view === "save" && (
          <SaveQueue
            busy={busy || !directory.canSave}
            problem={problem}
            onSave={(name) => {
              setProblem(null);
              void run((guard) => sessions.save(guard, name)).then((done) => {
                if (!done) return;
                show(null);
                notices?.show({ id: "queue-edit", message: `Saved ${name}` });
              });
            }}
          />
        )}
      </Dialog>
      <Dialog
        open={view === "list"}
        onClose={() => show(null)}
        title="Saved queues"
        variant={variant}
      >
        {view === "list" && (
          <SavedQueues
            list={directory.sessions}
            busy={busy}
            problem={problem}
            run={(action) => {
              setProblem(null);
              return run(action);
            }}
            onPlay={() =>
              void player.command("play").then(
                () => show(null),
                (e: unknown) => setProblem(errorText(e)),
              )
            }
          />
        )}
      </Dialog>
    </>
  );
}

function SaveQueue({
  busy,
  problem,
  onSave,
}: {
  busy: boolean;
  problem: string | null;
  onSave: (name: string) => void;
}) {
  const [name, setName] = useState(suggestedQueueName);
  return (
    <form
      className="app-saved-queues"
      onSubmit={(e) => {
        e.preventDefault();
        if (name.trim()) onSave(name.trim());
      }}
    >
      <p className="ta-secondary">
        Keeps the tracks, their order and your place on this device. To share or edit the list, save
        it as a playlist.
      </p>
      <TextField
        label="Name"
        value={name}
        maxLength={QUEUE_NAME_LENGTH}
        onChange={(e) => setName(e.target.value)}
        onFocus={(e) => e.currentTarget.select()}
      />
      {problem && <p role="alert">{problem}</p>}
      <div className="app-saved-queues__actions">
        <Button type="submit" variant="primary" disabled={busy || !name.trim()}>
          Save queue
        </Button>
      </div>
    </form>
  );
}

function SavedQueues({
  list,
  busy,
  problem,
  run,
  onPlay,
}: {
  list: SavedSession[];
  busy: boolean;
  problem: string | null;
  run: (action: (guard: SessionGuard) => Promise<unknown>) => Promise<boolean>;
  onPlay: () => void;
}) {
  const [opened, setOpened] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  return (
    <div className="app-saved-queues">
      {opened && (
        <div className="app-saved-queues__opened">
          <p role="status">{opened} is open and paused where you left it.</p>
          <Button variant="primary" icon={<Play size={16} />} disabled={busy} onClick={onPlay}>
            Play
          </Button>
        </div>
      )}
      {problem && <p role="alert">{problem}</p>}
      {list.length === 0 ? (
        <p className="ta-secondary">
          No saved queues yet. Save the current queue to come back to it later.
        </p>
      ) : (
        <>
          <p className="ta-secondary">
            Opening one replaces the current queue. Undo brings the current queue back.
          </p>
          <ul role="list">
            {list.map((s) => (
              <li key={s.id}>
                <div className="app-saved-queues__text">
                  <strong>{s.name}</strong>
                  <span className="ta-secondary">{describeSession(s)}</span>
                </div>
                <div className="app-saved-queues__actions">
                  {deleting === s.id ? (
                    <>
                      <Button size="sm" variant="ghost" onClick={() => setDeleting(null)}>
                        Keep
                      </Button>
                      <Button
                        size="sm"
                        disabled={busy}
                        aria-label={`Delete ${s.name} for good`}
                        onClick={() =>
                          void run(() => sessions.remove(s.id)).then(() => setDeleting(null))
                        }
                      >
                        Delete queue
                      </Button>
                    </>
                  ) : (
                    <>
                      {s.id !== LAST_SESSION && (
                        <Button
                          size="sm"
                          variant="ghost"
                          disabled={busy}
                          aria-label={`Delete ${s.name}`}
                          onClick={() => setDeleting(s.id)}
                        >
                          Delete
                        </Button>
                      )}
                      <Button
                        size="sm"
                        disabled={busy}
                        aria-label={`Open ${s.name}`}
                        onClick={() => {
                          setOpened(null);
                          void run((guard) => sessions.open(guard, s.id)).then(
                            (done) => done && setOpened(s.name),
                          );
                        }}
                      >
                        Open
                      </Button>
                    </>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
