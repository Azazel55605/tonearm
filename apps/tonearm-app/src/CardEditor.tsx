/** Making a card, or changing what an existing one plays, its label and who can use it. */
import { useState } from "react";
import { Button, Dialog, TextField } from "@tonearm/design";
import { errorText } from "./bridge";
import { ChoiceList, SelectionPicker } from "./CardChoices";
import { kindNames } from "./cardHost";
import {
  musicCards,
  type CardDraft,
  type CardPreview,
  type CardSelection,
  type MusicCard,
} from "./musicCards";

export const LABEL_MAX = 100;

export interface EditorStart {
  card: MusicCard | null;
  selection: CardSelection | null;
  /** The name of what the selection plays; null when it can't be read any more. */
  title: string | null;
}

const same = (a: CardSelection | null | undefined, b: CardSelection | null | undefined) =>
  a?.type === b?.type && a?.id === b?.id;

export function CardEditor({
  start,
  narrow,
  onSaved,
  onClose,
}: {
  start: EditorStart;
  narrow: boolean;
  onSaved: (card: CardPreview, isNew: boolean) => void;
  onClose: () => void;
}) {
  // The version on screen. A conflict replaces it, and saving asks again.
  const [base, setBase] = useState(start.card);
  const [before, setBefore] = useState(start.title);
  const [selection, setSelection] = useState(start.selection);
  const [title, setTitle] = useState(start.title);
  const [label, setLabel] = useState(start.card?.label ?? "");
  const [shared, setShared] = useState(start.card?.shared ?? false);
  const [picking, setPicking] = useState(!start.selection || (!!start.card && !start.title));
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const moved = !!base && !same(base.selection, selection);
  const text = label.trim();
  const long = [...text].length > LABEL_MAX;

  const save = async () => {
    if (!selection || long) return;
    if (moved && !confirming) return setConfirming(true);
    const draft: CardDraft = { selection, shared, ...(text && { label: text }) };
    setBusy(true);
    setError(null);
    try {
      onSaved(await (base ? musicCards.reassign(base, draft) : musicCards.create(draft)), !base);
    } catch (e) {
      setConfirming(false);
      setBusy(false);
      setError(errorText(e));
      if (!base) return;
      // Someone may have changed it since: show that version, then ask again.
      const list = await musicCards.list().catch(() => null);
      const now = list?.find((c) => c.id === base.id);
      if (!now || now.revision === base.revision) return;
      const info = await musicCards.preview(base.id).catch(() => null);
      setBase(now);
      setBefore(info?.info.title ?? null);
      setError(
        `This card changed on another device${info ? ` and now plays ${info.info.title}` : ""}. Check your changes and save again.`,
      );
    }
  };

  return (
    <Dialog
      open
      onClose={onClose}
      title={confirming ? "Change what this card plays?" : base ? "Change card" : "Make music card"}
      variant={narrow ? "sheet" : "dialog"}
      className="app-card-editor"
      actions={
        <>
          <Button disabled={busy} onClick={confirming ? () => setConfirming(false) : onClose}>
            {confirming ? "Go back" : "Cancel"}
          </Button>
          <Button
            variant="primary"
            disabled={busy || !selection || long}
            onClick={() => void save()}
          >
            {busy ? "Saving…" : base ? "Change card" : "Make card"}
          </Button>
        </>
      }
    >
      {confirming ? (
        <p>
          Every printed copy and sticker of this card will play <strong>{title}</strong>
          {before ? (
            <>
              {" "}
              instead of <strong>{before}</strong>
            </>
          ) : null}
          . What&apos;s printed on them stays the same.
        </p>
      ) : (
        <div className="app-card-body">
          {selection && title && (
            <div className="app-card-plays">
              <span className="app-card-what">
                <span className="ta-label">{kindNames[selection.type]}</span>
                <strong>{title}</strong>
              </span>
              <Button
                size="sm"
                aria-expanded={picking}
                disabled={busy}
                onClick={() => setPicking(!picking)}
              >
                {picking ? "Keep this" : "Choose something else"}
              </Button>
            </div>
          )}
          {base && !title && (
            <p className="ta-secondary">What this card played is gone. Choose something new.</p>
          )}
          {picking && (
            <SelectionPicker
              onPick={(next, name) => {
                setSelection(next);
                setTitle(name);
                setPicking(false);
              }}
            />
          )}
          {selection && !picking && (
            <>
              <TextField
                label="Label"
                hint="Printed on the card. Leave it empty to use the title."
                placeholder={title ?? ""}
                value={label}
                error={long ? `Use up to ${LABEL_MAX} characters.` : null}
                disabled={busy}
                onChange={(e) => setLabel(e.target.value)}
              />
              <ChoiceList
                label="Who can play it"
                value={shared ? "shared" : "mine"}
                onChange={(v) => setShared(v === "shared")}
                disabled={busy}
                options={[
                  { value: "mine", label: "Only me and my paired readers" },
                  {
                    value: "shared",
                    label: "Also let other signed-in users on this server play this card",
                    hint: "They need a copy of the code, and can't change the card.",
                  },
                ]}
              />
            </>
          )}
          {error && (
            <p className="app-error" role="alert">
              {error}
            </p>
          )}
        </div>
      )}
    </Dialog>
  );
}
