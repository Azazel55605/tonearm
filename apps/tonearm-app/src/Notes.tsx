/** Notes and reviews on a track or album: yours to edit, others' to read. */
import { useId, useState } from "react";
import { NotebookPen, Pencil } from "lucide-react";
import { Button, Checkbox, Dialog, TextAreaField } from "@tonearm/design";
import { errorText } from "./bridge";
import type { PersonalNote, Subject } from "./personal";
import { scopeOf, useKeyed, usePersonal, type PersonalApi } from "./personalTools";
import { Problem } from "./screens";
import { NEEDS_SERVER } from "./sources";

const NOTE_MAX = 5000;
const dateOf = (ms: number) =>
  new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });

/** Your note with Edit, then signed reviews. Nothing while the item's library is away. */
export function NotesSection({ item, title }: { item: Subject; title: string }) {
  const id = useId();
  const tools = usePersonal();
  const api = tools?.api(scopeOf(item.id)) ?? null;
  const { data, error } = useKeyed(
    api ? `notes/${item.kind}/${item.id}` : null,
    () => (api as PersonalApi).notes(item),
    tools?.version,
  );
  if (!api) return null;
  if (error) return <Problem message={error} />;
  if (!data) return null;
  const mine = data.find((n) => n.mine) ?? null;
  const reviews = data.filter((n) => !n.mine);
  const edit = () => tools?.note(item, title, mine);
  return (
    <section className="app-notes" aria-labelledby={id}>
      <h2 id={id} className="ta-title">
        {reviews.length ? "Notes and reviews" : "Notes"}
      </h2>
      {mine ? (
        <article className="app-note" aria-label="Your note">
          <p className="app-note__text">{mine.text}</p>
          <footer className="app-note__foot ta-secondary">
            <span>
              {mine.published ? "Published as a review" : "Only you can read this"} ·{" "}
              {dateOf(mine.updatedAt)}
            </span>
            <Button size="sm" variant="ghost" icon={<Pencil size={14} />} onClick={edit}>
              Edit note
            </Button>
          </footer>
        </article>
      ) : (
        <Button icon={<NotebookPen size={16} />} onClick={edit}>
          Write a note
        </Button>
      )}
      {reviews.map((n, i) => (
        <article key={i} className="app-note" aria-label={`Review by ${n.author}`}>
          <p className="app-note__text">{n.text}</p>
          <footer className="app-note__foot ta-secondary">
            {n.author} · {dateOf(n.updatedAt)}
          </footer>
        </article>
      ))}
    </section>
  );
}

/** Kept apart from the details page, so a new track doesn't take away what's being written. */
export function NoteDialog({
  item,
  title,
  mine,
  sheet,
  onClose,
}: {
  item: Subject;
  title: string;
  mine: PersonalNote | null;
  sheet: boolean;
  onClose: () => void;
}) {
  const tools = usePersonal();
  const scope = scopeOf(item.id);
  const api = tools?.api(scope) ?? null;
  const [text, setText] = useState(mine?.text ?? "");
  const [published, setPublished] = useState(mine?.published ?? false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const empty = !text.trim();
  const save = (body: string) => {
    if (!api) return;
    setBusy(true);
    api.saveNote(item, body, scope === "server" && published && !!body).then(
      () => {
        tools?.changed();
        onClose();
      },
      (e: unknown) => {
        setBusy(false);
        setError(errorText(e));
      },
    );
  };
  return (
    <Dialog
      open
      onClose={onClose}
      variant={sheet ? "sheet" : "dialog"}
      title={mine ? "Edit note" : "Write a note"}
      actions={
        <>
          {mine && (
            <Button variant="ghost" disabled={busy || !api} onClick={() => save("")}>
              Delete note
            </Button>
          )}
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            disabled={busy || empty || !api}
            onClick={() => save(text.trim())}
          >
            Save
          </Button>
        </>
      }
    >
      <div className="app-playlist-form">
        <p className="ta-secondary">{title}</p>
        <TextAreaField
          label="Note"
          rows={7}
          value={text}
          autoFocus
          maxLength={NOTE_MAX}
          hint={`${text.length.toLocaleString()} of ${NOTE_MAX.toLocaleString()} characters`}
          onChange={(e) => {
            setText(e.target.value);
            setError(null);
          }}
        />
        {scope === "server" && (
          <Checkbox
            label="Publish as a review"
            hint="Everyone with an account on this server can read it, signed with your name."
            checked={published}
            onChange={(e) => setPublished(e.target.checked)}
          />
        )}
        {!api && <Problem message={NEEDS_SERVER} />}
        {error && <Problem message={error} />}
      </div>
    </Dialog>
  );
}
