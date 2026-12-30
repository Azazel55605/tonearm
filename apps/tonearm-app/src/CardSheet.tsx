/** One music card: what it plays, where to play it, and what its owner can do with it. */
import { useEffect, useRef, useState } from "react";
import { Copy, Nfc, Pencil, Play, Printer, Trash2 } from "lucide-react";
import { Artwork, Button, Checkbox, Dialog } from "@tonearm/design";
import { artUrl, errorText } from "./bridge";
import type { Target } from "./castBridge";
import { ChoiceList, outputChoice, outputKey, type Choice } from "./CardChoices";
import { copyCardText, kindNames, useCardHost } from "./cardHost";
import { cardLink, useCardLink, useCardTools } from "./cardLink";
import { usePrintPreview } from "./cardPrint";
import { CardSheetFrame } from "./CardSheetFrame";
import {
  musicCards,
  type CardOutput,
  type CardPreview,
  type CardResult,
  type MusicCard,
} from "./musicCards";
import { useNoticeStore } from "./notices";

const HERE = "here";

/** The printed card itself. Only its owner can render it. */
function CardFace({ id }: { id: string }) {
  const { shown } = usePrintPreview(
    { cards: [id], format: "wallet", style: "paper", paper: "single", artwork: true },
    0,
  );
  return (
    <div className="app-card-face" aria-hidden="true">
      {shown && <CardSheetFrame sheet={shown} single />}
    </div>
  );
}

/** Writing the card to an NFC sticker: hold it near the phone, confirm before replacing one. */
function WriteSticker({ card }: { card: MusicCard }) {
  const { nfc } = useCardLink();
  const tools = useCardTools(true);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => () => cardLink.cancel(), []);
  // The result appears under the button, at the end of a long sheet.
  useEffect(() => {
    if (nfc.kind !== "idle") box.current?.scrollIntoView?.({ block: "nearest" });
  }, [nfc.kind]);
  if (!tools?.nfc) return null;
  if (!tools.enabled)
    return (
      <p className="ta-secondary">Turn on NFC in the phone&apos;s settings to write stickers.</p>
    );
  const used = nfc.kind === "error" && nfc.message.includes("already has a Tonearm card");
  return (
    <div className="app-card-nfc" ref={box}>
      {nfc.kind === "waiting" ? (
        <div className="app-card-actions">
          <p role="status">Hold a blank NFC sticker against the back of the phone.</p>
          <Button size="sm" onClick={cardLink.cancel}>
            Stop
          </Button>
        </div>
      ) : used ? (
        <>
          <p role="alert">
            This sticker already opens a Tonearm card. Replacing it can&apos;t be undone.
          </p>
          <div className="app-card-actions">
            <Button size="sm" onClick={() => void cardLink.write(card.id, true)}>
              Replace it
            </Button>
            <Button size="sm" variant="ghost" onClick={cardLink.cancel}>
              Keep it
            </Button>
          </div>
        </>
      ) : (
        <>
          <div>
            <Button icon={<Nfc size={16} />} onClick={() => void cardLink.write(card.id)}>
              {nfc.kind === "written" ? "Write another sticker" : "Write NFC sticker"}
            </Button>
          </div>
          {nfc.kind === "written" && (
            <p role="status">Sticker written. Tap it with your phone to open this card.</p>
          )}
          {nfc.kind === "error" && (
            <p className="app-error" role="alert">
              {nfc.message}
            </p>
          )}
        </>
      )}
    </div>
  );
}

export function CardSheet({
  id,
  target,
  card: known,
  android,
  narrow,
  onPlay,
  onPrint,
  onClose,
}: {
  id: string;
  target: Target | null;
  /** From the owner's list: keeps its actions when the preview can't load. */
  card?: MusicCard | undefined;
  android: boolean;
  narrow: boolean;
  /** Plays the result here or follows the room, and says what happened. */
  onPlay: (result: CardResult, card: CardPreview, output: CardOutput | null) => Promise<void>;
  onPrint: (ids: string[]) => void;
  onClose: () => void;
}) {
  const host = useCardHost();
  const notices = useNoticeStore();
  const [preview, setPreview] = useState<CardPreview | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [outputs, setOutputs] = useState<CardOutput[] | null>(null);
  const [outputsError, setOutputsError] = useState<string | null>(null);
  // Snapshot the controller's destination at open. Later route changes must
  // never redirect a scan while the user is confirming it.
  const [chosen, setChosen] = useState(() => {
    if (target?.kind === "connect")
      return outputKey({ output: { type: "connect", player: target.id } });
    if (target?.kind === "shared")
      return outputKey({ output: { type: "cast", device: target.id } });
    return HERE;
  });
  const [privately, setPrivately] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const version = host?.version;
  useEffect(() => {
    let live = true;
    musicCards.preview(id).then(
      (next) => {
        if (!live) return;
        setPreview(next);
        setProblem(null);
      },
      (e: unknown) => {
        if (!live) return;
        setPreview(null);
        setProblem(errorText(e));
      },
    );
    musicCards.outputs().then(
      (list) => {
        if (!live) return;
        setOutputs(list);
        setOutputsError(null);
      },
      (e: unknown) => live && setOutputsError(errorText(e)),
    );
    return () => {
      live = false;
    };
  }, [id, round, version]);

  const card = preview ?? known;
  const scene = preview?.info.kind === "scene";
  const sceneId = preview?.selection?.type === "scene" ? preview.selection.id : null;
  const elsewhere = (outputs ?? []).filter((o) => !o.here);
  const cannotRun = (o: CardOutput) =>
    sceneId !== null && !o.scenes.some((s) => s.id === sceneId) ? "Can't run this scene" : null;
  const choices: Choice[] = [
    {
      value: HERE,
      label: "This device",
      ...(scene && !preview?.mine
        ? { disabled: true, hint: "Only its owner can run this scene here" }
        : {}),
    },
    ...elsewhere.map((o) => outputChoice(o, cannotRun(o))),
  ];
  // A room that has gone is never swapped for another one.
  const choice = choices.find((c) => c.value === chosen && !c.disabled);
  const output = elsewhere.find((o) => outputKey(o) === chosen) ?? null;

  const play = async () => {
    if (!preview || !choice) return;
    setBusy(true);
    setError(null);
    try {
      const result = await musicCards.play(preview, output?.output ?? null, privately);
      await onPlay(result, preview, output);
      onClose();
    } catch (e) {
      // Whatever changed is shown first; starting it takes another press.
      setError(errorText(e));
      setRound((r) => r + 1);
      setBusy(false);
    }
  };
  const copy = (uri: string) =>
    void copyCardText(uri).then(
      () => notices?.show({ id: "card", message: "Copied the card's link" }),
      () => notices?.show({ id: "card", tone: "problem", message: "Couldn't copy the link" }),
    );

  return (
    <Dialog
      open
      onClose={onClose}
      title={card?.label ?? "Music card"}
      variant={narrow ? "sheet" : "dialog"}
      className="app-card-sheet"
      actions={
        preview && (
          <Button
            variant="primary"
            icon={<Play size={16} />}
            disabled={busy || !choice}
            onClick={() => void play()}
          >
            {busy ? "Starting…" : scene ? "Run scene" : "Play"}
          </Button>
        )
      }
    >
      <div className="app-card-body">
        {preview &&
          (preview.mine ? (
            <CardFace key={preview.revision} id={id} />
          ) : (
            <Artwork
              src={artUrl(preview.info.artworkId, 384)}
              seed={`${preview.info.subtitle} — ${preview.info.title}`}
              alt=""
              size={160}
            />
          ))}
        {preview && (
          <div className="app-card-what">
            <span className="ta-label">{kindNames[preview.info.kind]}</span>
            <strong>{preview.info.title}</strong>
            <span className="ta-secondary">{preview.info.subtitle}</span>
            <span className="ta-tertiary">
              {!preview.mine
                ? "Shared by another user on this server"
                : preview.shared
                  ? "Other signed-in users on this server can play it"
                  : "Only you and your paired readers can play it"}
            </span>
          </div>
        )}
        {!preview && !problem && <p role="status">Opening the card…</p>}
        {problem && (
          <div role="alert">
            <p className="app-error">{problem}</p>
            <p className="ta-secondary">
              {known
                ? "What it played may be gone. Change the card to something else and its printed copies work again."
                : "It may be private, revoked or from another server."}
            </p>
          </div>
        )}
        {preview && (
          <>
            <ChoiceList
              label={scene ? "Run on" : "Play on"}
              options={choices}
              value={chosen}
              onChange={setChosen}
              disabled={busy}
            />
            {!outputs && !outputsError && <p role="status">Looking for rooms…</p>}
            {outputsError && (
              <p className="app-error">Couldn&apos;t load the rooms: {outputsError}</p>
            )}
            {!choice && outputs && <p role="status">Choose where it should play.</p>}
            {output && !scene && (
              <Checkbox
                label="Keep this out of my listening history"
                checked={privately}
                disabled={busy}
                onChange={(e) => setPrivately(e.target.checked)}
              />
            )}
          </>
        )}
        {error && (
          <p className="app-error" role="alert">
            {error}
          </p>
        )}
        {card?.mine && (
          <div className="app-card-owner">
            <div className="app-card-actions">
              {preview && (
                <Button icon={<Printer size={16} />} onClick={() => onPrint([card.id])}>
                  Print or export
                </Button>
              )}
              <Button icon={<Copy size={16} />} variant="ghost" onClick={() => copy(card.uri)}>
                Copy link
              </Button>
              <Button
                icon={<Pencil size={16} />}
                variant="ghost"
                onClick={() => host?.edit(card, preview)}
              >
                Change card…
              </Button>
              <Button
                icon={<Trash2 size={16} />}
                variant="ghost"
                onClick={() => host?.revoke(card)}
              >
                Revoke…
              </Button>
            </div>
            {android && preview && <WriteSticker card={card} />}
          </div>
        )}
      </div>
    </Dialog>
  );
}
