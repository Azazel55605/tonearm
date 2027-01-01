/** You → Music cards: the list, and the dialogs any screen can open for a card. */
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useLayoutEffect,
  useState,
  type ReactNode,
} from "react";
import { Ellipsis, Pencil, Play, Plus, Printer, QrCode, ScanLine, Trash2 } from "lucide-react";
import {
  Artwork,
  Button,
  Dialog,
  EmptyState,
  IconButton,
  ItemMenu,
  TextField,
  type MenuPoint,
} from "@tonearm/design";
import { artUrl, errorText, history } from "./bridge";
import { CardEditor, type EditorStart } from "./CardEditor";
import { CardHostProvider, kindNames, useCardHost, type CardHost } from "./cardHost";
import { cardLink, useCardLink, useCardTools } from "./cardLink";
import { CardSheet } from "./CardSheet";
import type { Target } from "./castBridge";
import {
  musicCardId,
  musicCards,
  type CardOutput,
  type CardPreview,
  type CardResult,
  type MusicCard,
} from "./musicCards";
import { useNoticeStore } from "./notices";
import { Head } from "./screens";

/** Phones and tablets are signed-in controllers. They don't need a reader key. */
export function CardScanButton() {
  const tools = useCardTools(true);
  return tools?.scanner ? (
    <IconButton
      label="Scan a music card"
      icon={<ScanLine size={20} />}
      onClick={() => void cardLink.scan()}
    />
  ) : null;
}

/** Previews loaded at once. A long list fills in from the top. */
const AT_ONCE = 4;

type Details = { preview: CardPreview; error: null } | { preview: null; error: string };
const versionOf = (c: MusicCard) => `${c.id}/${c.revision}`;

/** What each card plays now, or why it can't. */
export function useCardDetails(cards: MusicCard[] | null, version: number) {
  const [details, setDetails] = useState<Record<string, Details>>({});
  useEffect(() => {
    if (!cards) return;
    let live = true;
    const waiting = [...cards];
    const next = async (): Promise<void> => {
      const card = waiting.shift();
      if (!card || !live) return;
      const found = await musicCards.preview(card.id).then(
        (preview): Details => ({ preview, error: null }),
        (e: unknown): Details => ({ preview: null, error: errorText(e) }),
      );
      if (!live) return;
      setDetails((d) => ({ ...d, [versionOf(card)]: found }));
      return next();
    };
    for (let i = 0; i < AT_ONCE; i++) void next();
    return () => {
      live = false;
    };
  }, [cards, version]);
  return useCallback((card: MusicCard) => details[versionOf(card)], [details]);
}

/** Your cards, read again whenever one is made, changed or revoked. */
export function useCards(version: number) {
  const [state, setState] = useState<{ cards: MusicCard[] | null; error: string | null }>({
    cards: null,
    error: null,
  });
  const [round, setRound] = useState(0);
  useEffect(() => {
    let live = true;
    musicCards.list().then(
      (cards) => live && setState({ cards, error: null }),
      (e: unknown) => live && setState((s) => ({ ...s, error: errorText(e) })),
    );
    return () => {
      live = false;
    };
  }, [version, round]);
  return { ...state, reload: () => setRound((r) => r + 1) };
}

/** The cover with a record slipping out, as on the printed card. */
export function CardArt({ card, details }: { card: MusicCard; details: Details | undefined }) {
  const info = details?.preview?.info;
  return (
    <span className="app-card-art" aria-hidden="true">
      <span className="app-card-art__record" />
      <Artwork
        src={artUrl(info?.artworkId, 192)}
        seed={info ? `${info.subtitle} — ${info.title}` : card.id}
        alt=""
        loading="lazy"
      />
    </span>
  );
}

export function describeCard(card: MusicCard, details: Details | undefined) {
  const kind = card.selection && kindNames[card.selection.type];
  if (!details) return kind ?? "";
  if (!details.preview) return `${kind ?? "Card"} · Not available`;
  const { title, subtitle } = details.preview.info;
  return [kind, title === card.label ? subtitle : title].filter(Boolean).join(" · ");
}

/** A link or code typed or pasted in. */
function PasteCard({ open }: { open: (id: string) => void }) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  return (
    <form
      className="app-card-paste"
      onSubmit={(e) => {
        e.preventDefault();
        const id = musicCardId(text);
        if (!id) return setError("Paste a link that starts with tonearm://card/");
        setText("");
        open(id);
      }}
    >
      <TextField
        label="Open a card by its link"
        placeholder="tonearm://card/…"
        autoComplete="off"
        spellCheck={false}
        value={text}
        error={error}
        onChange={(e) => {
          setText(e.target.value);
          setError(null);
        }}
      />
      <Button type="submit" disabled={!text.trim()}>
        Open
      </Button>
    </form>
  );
}

export function CardsScreen({
  android,
  narrow,
  onPrint,
}: {
  android: boolean;
  narrow: boolean;
  onPrint: (ids: string[]) => void;
}) {
  const host = useCardHost();
  const version = host?.version ?? 0;
  const { cards, error, reload } = useCards(version);
  const detailsOf = useCardDetails(cards, version);
  const tools = useCardTools(android);
  const [menu, setMenu] = useState<{ id: string; at: MenuPoint } | null>(null);
  const chosen = cards?.find((c) => c.id === menu?.id);
  // Only a completed preview can tell the editor that the music is missing.
  const chosenPreview = chosen && detailsOf(chosen)?.preview;
  const loadingPreview = chosenPreview === undefined;
  const printable = (cards ?? []).some((c) => detailsOf(c)?.preview);
  if (!host) return null;
  return (
    <div className="app-cards">
      <Head title="Music cards">
        <p className="ta-secondary">
          Print a card or write it to an NFC sticker, then scan it to start the music.
        </p>
      </Head>
      <div className="app-cards__tools">
        <div className="app-card-actions">
          <Button icon={<Plus size={16} />} disabled={host.offline} onClick={() => host.make()}>
            New card
          </Button>
          {printable && (
            <Button icon={<Printer size={16} />} onClick={() => onPrint([])}>
              Print cards
            </Button>
          )}
          {tools?.scanner && (
            <Button icon={<ScanLine size={16} />} onClick={() => void cardLink.scan()}>
              Scan a card
            </Button>
          )}
        </div>
        <PasteCard open={host.open} />
      </div>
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
      {!cards && !error && <p role="status">Loading your cards…</p>}
      {cards?.length === 0 && (
        <EmptyState
          icon={<QrCode size={22} />}
          title="No music cards yet"
          body="Make one here, or choose Make music card in the menu of an album, a playlist, a station or a scene."
        />
      )}
      {!!cards?.length && (
        <ul className="app-cards__grid" aria-label="Your music cards">
          {cards.map((card) => {
            const details = detailsOf(card);
            return (
              <li key={card.id} className="app-cards__item">
                <button
                  type="button"
                  className="app-cards__open"
                  data-missing={details?.error ? "" : undefined}
                  onClick={() => host.open(card.id)}
                >
                  <CardArt card={card} details={details} />
                  <span className="app-cards__text">
                    <span className="app-cards__label">{card.label}</span>
                    <span className="ta-secondary">{describeCard(card, details)}</span>
                    {card.shared && <span className="ta-tertiary">Shared on this server</span>}
                  </span>
                </button>
                <IconButton
                  label={`More for ${card.label}`}
                  icon={<Ellipsis size={18} />}
                  aria-haspopup="menu"
                  onClick={(e) => {
                    const box = e.currentTarget.getBoundingClientRect();
                    setMenu({ id: card.id, at: { x: box.left, y: box.bottom, touch: false } });
                  }}
                />
              </li>
            );
          })}
        </ul>
      )}
      <ItemMenu
        open={!!chosen}
        onClose={() => setMenu(null)}
        title={chosen?.label ?? ""}
        at={menu?.at ?? null}
        sheet={narrow}
        groups={
          chosen
            ? [
                [
                  {
                    label: "Play…",
                    icon: <Play size={16} />,
                    onSelect: () => host.open(chosen.id),
                  },
                  {
                    label: "Print or export",
                    icon: <Printer size={16} />,
                    ...(chosenPreview
                      ? {}
                      : { disabled: true, hint: loadingPreview ? "Loading…" : "Not available" }),
                    onSelect: () => onPrint([chosen.id]),
                  },
                ],
                [
                  {
                    label: "Change card…",
                    icon: <Pencil size={16} />,
                    ...(loadingPreview ? { disabled: true, hint: "Loading…" } : {}),
                    onSelect: () => host.edit(chosen, chosenPreview ?? null),
                  },
                  {
                    label: "Revoke…",
                    icon: <Trash2 size={16} />,
                    onSelect: () => host.revoke(chosen),
                  },
                ],
              ]
            : []
        }
      />
    </div>
  );
}

function RevokeDialog({
  card,
  onDone,
  onClose,
}: {
  card: MusicCard;
  onDone: () => void;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <Dialog
      open
      onClose={onClose}
      title={`Revoke ${card.label}?`}
      actions={
        <>
          <Button onClick={onClose}>Keep card</Button>
          <Button
            variant="primary"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              musicCards.revoke(card.id).then(onDone, (e: unknown) => {
                setError(errorText(e));
                setBusy(false);
              });
            }}
          >
            Revoke card
          </Button>
        </>
      }
    >
      <p>
        Every printed copy and sticker of this card stops working. A new card gets a new code, so
        they can&apos;t be brought back.
      </p>
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
    </Dialog>
  );
}

/** Opens cards for everything inside it, and for codes scanned on the phone. */
export function MusicCardsHost({
  signedIn,
  target,
  playing,
  offline,
  android,
  narrow,
  onPlay,
  onPrint,
  onConnect,
  onOpenChange,
  children,
}: {
  signedIn: boolean;
  target?: Target | null;
  playing?: boolean;
  offline: boolean;
  android: boolean;
  narrow: boolean;
  onPlay: (
    result: CardResult,
    card: CardPreview,
    output: CardOutput | null,
    current?: () => boolean,
  ) => Promise<void>;
  onPrint: (ids: string[]) => void;
  /** Without a server: opens the Connect screen. */
  onConnect: () => void;
  /** Whether a dialog is open, for the back button. */
  onOpenChange: (open: boolean) => void;
  children: ReactNode;
}) {
  const notices = useNoticeStore();
  const { pending, problem } = useCardLink();
  const [opened, setOpened] = useState<string | null>(null);
  const [editing, setEditing] = useState<EditorStart | null>(null);
  const [revoking, setRevoking] = useState<MusicCard | null>(null);
  const [version, setVersion] = useState(0);
  const [own, setOwn] = useState<MusicCard | undefined>(undefined);
  useEffect(() => {
    if (!problem) return;
    notices?.show({ id: "card", tone: "problem", message: problem.message });
    cardLink.seen();
  }, [problem, notices]);

  const open = useCallback((id: string) => setOpened(musicCardId(id)), []);
  const host = useMemo<CardHost | null>(
    () =>
      signedIn
        ? {
            version,
            offline,
            open,
            make: (selection, title) =>
              setEditing({ card: null, selection: selection ?? null, title: title ?? null }),
            edit: (card, preview) =>
              setEditing({
                card,
                selection: card.selection ?? null,
                title: preview?.info.title ?? null,
              }),
            revoke: setRevoking,
          }
        : null,
    [signedIn, offline, version, open],
  );
  // Pin a physical scan to the session at receipt. Never retry a failed switch on
  // a different device, or start a deferred scan on sign-in or reconnect.
  const play = useRef(onPlay);
  useLayoutEffect(() => {
    play.current = onPlay;
  });
  const active = signedIn && !offline && !!(playing || target);
  const route = target?.kind === "direct" ? target.device.id : target?.id;
  const kind = target?.kind;
  useLayoutEffect(() => {
    if (!active) return;
    return cardLink.intercept(async (id, current) => {
      setOpened(null);
      const [card, privacy] = await Promise.all([musicCards.preview(id), history.get()]);
      if (!current()) return;
      const output =
        kind === "connect"
          ? { type: "connect" as const, player: String(route) }
          : kind === "shared"
            ? { type: "cast" as const, device: Number(route) }
            : null;
      const result = await musicCards.play(card, output, privacy?.paused ?? false);
      if (current()) await play.current(result, card, null, current);
    });
  }, [active, route, kind]);
  // A scan replaces the card on screen.
  const shown = pending ?? opened;
  const anyOpen = !!shown || !!editing || !!revoking;
  useEffect(() => onOpenChange(anyOpen), [anyOpen, onOpenChange]);
  const close = () => {
    cardLink.take();
    setOpened(null);
  };
  const print = (ids: string[]) => {
    close();
    onPrint(ids);
  };
  // A card whose music is gone has no preview, but its owner still needs to repair it.
  useEffect(() => {
    if (!shown || !signedIn) return;
    let live = true;
    musicCards.list().then(
      (list) => {
        if (live) setOwn(list.find((c) => c.id === shown));
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [shown, signedIn, version]);

  return (
    <CardHostProvider value={host}>
      {children}
      {signedIn && shown && (
        <CardSheet
          key={shown}
          id={shown}
          target={target ?? null}
          card={own?.id === shown ? own : undefined}
          android={android}
          narrow={narrow}
          onPlay={onPlay}
          onPrint={print}
          onClose={close}
        />
      )}
      {!signedIn && pending && (
        <Dialog
          open
          onClose={cardLink.take}
          title="Connect to play this card"
          actions={
            <>
              <Button onClick={cardLink.take}>Not now</Button>
              <Button variant="primary" icon={<QrCode size={16} />} onClick={onConnect}>
                Connect to a server
              </Button>
            </>
          }
        >
          <p>
            Music cards play from your Tonearm server. The card opens once you&apos;re signed in.
          </p>
        </Dialog>
      )}
      {editing && (
        <CardEditor
          key={editing.card?.id ?? "new"}
          start={editing}
          narrow={narrow}
          onClose={() => setEditing(null)}
          onSaved={(card, isNew) => {
            setEditing(null);
            setVersion((v) => v + 1);
            notices?.show({
              id: "card",
              message: isNew ? `Made a card for ${card.info.title}` : `Changed ${card.label}`,
            });
            if (isNew) setOpened(card.id);
          }}
        />
      )}
      {revoking && (
        <RevokeDialog
          key={revoking.id}
          card={revoking}
          onClose={() => setRevoking(null)}
          onDone={() => {
            notices?.show({ id: "card", message: `Revoked ${revoking.label}` });
            setRevoking(null);
            close();
            setVersion((v) => v + 1);
          }}
        />
      )}
    </CardHostProvider>
  );
}
