import { useState } from "react";
import { Dialog, TextField } from "@tonearm/design";
import { sessions, type SavedSession } from "../continuity";
import {
  LAST_SESSION,
  QUEUE_NAME_LENGTH,
  describeSession,
  editsLocked,
  suggestedQueueName,
  useQueueSessions,
} from "../QueueSessions";
import { errorText } from "../bridge";
import { tvTextField } from "../tvRemote";
import { useTv } from "./context";
import { tvPlayer } from "./player";

type Step =
  | { kind: "menu" }
  | { kind: "save"; name: string }
  | { kind: "list" }
  | { kind: "session"; session: SavedSession; deleting?: boolean }
  | { kind: "opened"; name: string };

/** One button for the queue's history and saved queues, stepped through with the remote. */
export function TvQueueSessions() {
  const { playback, say } = useTv();
  const { directory, busy, run } = useQueueSessions(say);
  const [step, setStep] = useState<Step | null>(null);
  if (!directory || editsLocked(directory, playback?.total ?? 0)) return null;
  const close = () => setStep(null);
  const edit = (action: "undo" | "redo", done: string) =>
    void run((guard) => sessions.edit(guard, action)).then((ok) => {
      if (!ok) return;
      close();
      say(done);
    });
  const save = (name: string) =>
    void run((guard) => sessions.save(guard, name)).then((ok) => {
      if (!ok) return;
      close();
      say(`Saved ${name}`);
    });
  const title = !step
    ? ""
    : {
        menu: "Queue",
        save: "Save queue",
        list: "Saved queues",
        session: step.kind === "session" ? step.session.name : "",
        opened: step.kind === "opened" ? step.name : "",
      }[step.kind];
  const item = (label: string, onClick: () => void, disabled = false, first = false) => (
    <button
      type="button"
      className="tv-menu__item"
      disabled={busy || disabled}
      data-tv-default={first || undefined}
      onClick={onClick}
    >
      {label}
    </button>
  );
  return (
    <>
      <button
        type="button"
        id="tv-queue-sessions"
        className="tv-pill"
        onClick={() => setStep({ kind: "menu" })}
      >
        Queue options
      </button>
      <Dialog open={!!step} onClose={close} title={title} className="tv-menu">
        {step && (
          <div className="tv-menu__actions" key={step.kind}>
            {step.kind === "menu" && (
              <>
                {item("Undo queue change", () => edit("undo", "Undone"), !directory.canUndo, true)}
                {item("Redo queue change", () => edit("redo", "Redone"), !directory.canRedo)}
                {item(
                  "Save queue",
                  () => setStep({ kind: "save", name: suggestedQueueName() }),
                  !directory.canSave,
                )}
                {item("Saved queues", () => setStep({ kind: "list" }))}
              </>
            )}
            {step.kind === "save" && (
              <>
                <TextField
                  label="Name"
                  value={step.name}
                  maxLength={QUEUE_NAME_LENGTH}
                  onChange={(e) => setStep({ kind: "save", name: e.target.value })}
                  {...tvTextField("queueName", step.name, (name) =>
                    setStep({ kind: "save", name }),
                  )}
                />
                {item(
                  "Save queue",
                  () => save(step.name.trim()),
                  !step.name.trim() || !directory.canSave,
                  true,
                )}
              </>
            )}
            {step.kind === "list" &&
              (directory.sessions.length ? (
                directory.sessions.map((s, i) => (
                  <button
                    key={s.id}
                    type="button"
                    className="tv-menu__item tv-saved-queue"
                    data-tv-default={i === 0 || undefined}
                    onClick={() => setStep({ kind: "session", session: s })}
                  >
                    <span>{s.name}</span>
                    <span className="tv-choice__detail">{describeSession(s)}</span>
                  </button>
                ))
              ) : (
                <p className="tv-hint">No saved queues yet.</p>
              ))}
            {step.kind === "session" && (
              <>
                <p className="tv-hint">{describeSession(step.session)}</p>
                {step.deleting ? (
                  <>
                    {item(
                      "Keep it",
                      () => setStep({ kind: "session", session: step.session }),
                      false,
                      true,
                    )}
                    {item(
                      "Delete for good",
                      () =>
                        void run(() => sessions.remove(step.session.id)).then(
                          (ok) => ok && setStep({ kind: "list" }),
                        ),
                    )}
                  </>
                ) : (
                  <>
                    {item(
                      "Open paused",
                      () =>
                        void run((guard) => sessions.open(guard, step.session.id)).then(
                          (ok) => ok && setStep({ kind: "opened", name: step.session.name }),
                        ),
                      false,
                      true,
                    )}
                    {step.session.id !== LAST_SESSION &&
                      item("Delete", () => setStep({ ...step, deleting: true }))}
                  </>
                )}
              </>
            )}
            {step.kind === "opened" && (
              <>
                <p className="tv-hint">Open and paused where you left it.</p>
                {item(
                  "Play",
                  () =>
                    void tvPlayer.transport("play").then(close, (e: unknown) => say(errorText(e))),
                  false,
                  true,
                )}
              </>
            )}
          </div>
        )}
      </Dialog>
    </>
  );
}
