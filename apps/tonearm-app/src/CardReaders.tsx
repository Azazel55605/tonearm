/** Settings → Music cards: external readers and their current destinations. */
import { useEffect, useState } from "react";
import { Copy, Plus, QrCode } from "lucide-react";
import { Button, Checkbox, Dialog, Glass, Segmented, TextField } from "@tonearm/design";
import { errorText } from "./bridge";
import { ChoiceList, outputChoice, outputKey } from "./CardChoices";
import { copyCardText } from "./cardHost";
import { musicCards, type CardOutput, type Pairing } from "./musicCards";
import { useNoticeStore } from "./notices";

type ReaderPolicy = Extract<Pairing["policy"], { type: "reader" }>;
type Reader = Pairing & { policy: ReaderPolicy };
const isReader = (p: Pairing): p is Reader => p.policy.type === "reader";

const READERS = [
  { value: "keyboard", label: "USB QR scanner" },
  { value: "nfc", label: "USB NFC reader" },
  { value: "manual", label: "Try it by hand" },
] as const;
type ReaderKind = (typeof READERS)[number]["value"];

/** Commands for the computer the reader is plugged into. */
export function readerCommands(kind: ReaderKind, url: string): string {
  const address = url.replace(/\/+$/, "");
  // Keep the address a single shell argument, including reverse proxy paths.
  const base = /^[a-zA-Z0-9._:/-]+$/.test(address)
    ? address
    : "'" + address.replaceAll("'", "'\\''") + "'";
  if (kind === "nfc")
    return [
      "python3 -m venv .venv-reader",
      ".venv-reader/bin/python -m pip install -r integrations/reader/requirements.txt",
      `.venv-reader/bin/python integrations/reader/reader.py ${base} --nfc usb`,
    ].join("\n");
  return `python3 integrations/reader/reader.py ${base}${kind === "keyboard" ? " --scanner" : ""}`;
}

function CopyText({ label, text, what }: { label: string; text: string; what: string }) {
  const [said, setSaid] = useState<string | null>(null);
  return (
    <div className="app-reader-copy">
      <span className="ta-label">{label}</span>
      <pre className="ta-data" tabIndex={0} aria-label={label}>
        {text}
      </pre>
      <div className="app-card-actions">
        <Button
          size="sm"
          icon={<Copy size={16} />}
          onClick={() =>
            void copyCardText(text).then(
              () => setSaid("Copied"),
              () => setSaid("Couldn't copy it. Select the text instead."),
            )
          }
        >
          Copy {what}
        </Button>
        {said && <span role="status">{said}</span>}
      </div>
    </div>
  );
}

function PairReader({
  url,
  reader,
  narrow,
  onPaired,
  onClose,
}: {
  url: string;
  reader: Reader | null;
  narrow: boolean;
  onPaired: () => void;
  onClose: () => void;
}) {
  const [name, setName] = useState(reader?.policy.name ?? "");
  const [outputs, setOutputs] = useState<CardOutput[] | null>(null);
  const [chosen, setChosen] = useState<string | null>(reader ? outputKey(reader.policy) : null);
  const [privately, setPrivately] = useState(reader?.policy.pauseHistory ?? false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Only ever kept here: closing the dialog forgets it.
  const [token, setToken] = useState<string | null>(null);
  const [kind, setKind] = useState<ReaderKind>("keyboard");
  const [round, setRound] = useState(0);
  useEffect(() => {
    let live = true;
    musicCards.outputs().then(
      (list) => live && setOutputs(list),
      (e: unknown) => live && setError(errorText(e)),
    );
    return () => {
      live = false;
    };
  }, [round]);
  const output = outputs?.find((o) => outputKey(o) === chosen && o.available);
  const pair = async () => {
    if (!output) return;
    setBusy(true);
    setError(null);
    try {
      const policy: ReaderPolicy = {
        type: "reader",
        name: name.trim(),
        output: output.output,
        pauseHistory: privately,
      };
      if (reader) {
        await musicCards.updateReader(reader.id, policy);
        onClose();
      } else {
        setToken((await musicCards.pair(policy)).token);
      }
      onPaired();
    } catch (e) {
      setError(errorText(e));
      setRound((r) => r + 1);
    } finally {
      setBusy(false);
    }
  };
  if (token)
    return (
      <Dialog
        open
        onClose={onClose}
        title="Set up the reader"
        variant={narrow ? "sheet" : "dialog"}
        className="app-card-editor"
        actions={
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        }
      >
        <div className="app-card-body">
          <p>
            Copy the key now. It&apos;s shown only once, and anyone who has it can play your cards
            in this room.
          </p>
          <CopyText label="Reader key" text={token} what="key" />
          <Segmented label="Reader" options={READERS} value={kind} onChange={setKind} />
          <CopyText
            label="On the computer with the reader"
            text={readerCommands(kind, url)}
            what={kind === "nfc" ? "commands" : "command"}
          />
          <p className="ta-secondary">
            Run it in a copy of the Tonearm repository. It asks for the key when it starts.
          </p>
        </div>
      </Dialog>
    );
  return (
    <Dialog
      open
      onClose={onClose}
      title={reader ? "Change reader output" : "Pair a reader"}
      variant={narrow ? "sheet" : "dialog"}
      className="app-card-editor"
      actions={
        <>
          <Button disabled={busy} onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="primary"
            disabled={busy || !name.trim() || !output}
            onClick={() => void pair()}
          >
            {reader ? (busy ? "Saving…" : "Save changes") : busy ? "Pairing…" : "Pair reader"}
          </Button>
        </>
      }
    >
      <div className="app-card-body">
        {reader && (
          <p className="ta-secondary">
            The next card plays on the new output. The reader keeps its key.
          </p>
        )}
        <TextField
          label="Name"
          placeholder="Kitchen reader"
          maxLength={100}
          value={name}
          disabled={busy}
          onChange={(e) => setName(e.target.value)}
        />
        {!outputs && !error && <p role="status">Looking for rooms…</p>}
        {outputs?.length === 0 && (
          <p className="ta-secondary">No rooms yet. Add a receiver or open Tonearm in the room.</p>
        )}
        {!!outputs?.length && (
          <ChoiceList
            label="Plays on"
            options={outputs.map((o) => outputChoice(o))}
            value={chosen}
            onChange={setChosen}
            disabled={busy}
          />
        )}
        <Checkbox
          label="Keep its plays out of my listening history"
          checked={privately}
          disabled={busy}
          onChange={(e) => setPrivately(e.target.checked)}
        />
        {error && (
          <p className="app-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}

export function CardReadersSection({
  url,
  narrow,
  onCards,
}: {
  /** The server's base address, for the reader's command. */
  url: string;
  narrow: boolean;
  onCards: () => void;
}) {
  const notices = useNoticeStore();
  const [readers, setReaders] = useState<Reader[] | null>(null);
  const [outputs, setOutputs] = useState<CardOutput[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [pairing, setPairing] = useState<Reader | "new" | null>(null);
  const [removing, setRemoving] = useState<Reader | null>(null);
  const [busy, setBusy] = useState(false);
  const [round, setRound] = useState(0);
  const reload = () => setRound((r) => r + 1);
  useEffect(() => {
    let live = true;
    musicCards.pairings().then(
      (list) => {
        if (!live) return;
        setReaders(list.filter(isReader));
        setError(null);
      },
      (e: unknown) => live && setError(errorText(e)),
    );
    // Only for the names of the rooms.
    musicCards.outputs().then(
      (list) => live && setOutputs(list),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [round]);
  const roomOf = (r: Reader) => outputs.find((o) => outputKey(o) === outputKey(r.policy))?.name;
  return (
    <Glass as="section" className="app-readers">
      <div className="app-scenes__head">
        <h2 className="ta-title">Readers</h2>
        <Button size="sm" icon={<Plus size={16} />} onClick={() => setPairing("new")}>
          Pair a reader
        </Button>
      </div>
      <p className="ta-secondary">
        On Android, scan from Library and choose a player each time. Phones and tablets need no
        pairing. Pair a USB scanner or NFC reader here to play cards automatically on a chosen
        output.
      </p>
      {error && (
        <div className="app-card-actions">
          <p className="app-error" role="alert">
            {error}
          </p>
          <Button size="sm" onClick={reload}>
            Try again
          </Button>
        </div>
      )}
      {readers?.length === 0 && <p className="ta-secondary">No readers paired.</p>}
      {!!readers?.length && (
        <ul className="app-readers__list" aria-label="Paired readers">
          {readers.map((r) => (
            <li key={r.id}>
              <span className="app-stations__text">
                <span>{r.policy.name}</span>
                <span className="ta-secondary">
                  {[
                    roomOf(r) ? `Plays on ${roomOf(r)}` : "Its output isn't available now",
                    r.policy.pauseHistory && "Kept out of history",
                    `Paired ${new Date(r.createdAt).toLocaleDateString()}`,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </span>
              <Button
                size="sm"
                onClick={() => setPairing(r)}
                aria-label={`Change output for ${r.policy.name}`}
              >
                Change output
              </Button>
              <Button
                size="sm"
                variant="ghost"
                aria-label={`Disconnect ${r.policy.name}`}
                onClick={() => setRemoving(r)}
              >
                Disconnect…
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div>
        <Button variant="ghost" icon={<QrCode size={16} />} onClick={onCards}>
          Open music cards
        </Button>
      </div>
      {pairing && (
        <PairReader
          url={url}
          reader={pairing === "new" ? null : pairing}
          narrow={narrow}
          onPaired={reload}
          onClose={() => setPairing(null)}
        />
      )}
      <Dialog
        open={removing !== null}
        onClose={() => setRemoving(null)}
        title={removing ? `Disconnect ${removing.policy.name}?` : "Disconnect reader?"}
        actions={
          <>
            <Button onClick={() => setRemoving(null)}>Keep reader</Button>
            <Button
              variant="primary"
              disabled={busy}
              onClick={() => {
                if (!removing) return;
                setBusy(true);
                musicCards
                  .unpair(removing.id)
                  .then(
                    () =>
                      notices?.show({
                        id: "card",
                        message: `Disconnected ${removing.policy.name}`,
                      }),
                    (e: unknown) => setError(errorText(e)),
                  )
                  .finally(() => {
                    setBusy(false);
                    setRemoving(null);
                    reload();
                  });
              }}
            >
              Disconnect reader
            </Button>
          </>
        }
      >
        <p>Its key stops working at once. Pair it again to use it with a new key.</p>
      </Dialog>
    </Glass>
  );
}
