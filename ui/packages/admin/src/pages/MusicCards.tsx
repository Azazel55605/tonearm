import { useCallback, useEffect, useState, type ReactNode } from "react";
import { Pencil, Printer, RefreshCw, Trash2, QrCode } from "lucide-react";
import {
  Artwork,
  Button,
  Checkbox,
  Dialog,
  EmptyState,
  Glass,
  IconButton,
  SelectField,
  TextField,
} from "@tonearm/design";
import { api, artworkUrl, errorMessage, formatDate } from "../api";
import type { Card, Choice, Kind, Page } from "../musicCards";
import { ReprintCard } from "./ReprintCard";

const kinds = { album: "Album", playlist: "Playlist", station: "Station", scene: "Scene" };
type Action = { type: "edit" | "print" | "revoke"; card: Card };
type Load<T> = (q: string, offset: number) => Promise<Page<T>>;

/** Both card and assignment searches stay bounded even on very large libraries. */
function Results<T>({
  label,
  load,
  empty,
  render,
  version = 0,
}: {
  label: string;
  load: Load<T>;
  empty: ReactNode;
  render: (items: T[]) => ReactNode;
  version?: number;
}) {
  const [query, setQuery] = useState("");
  const [pages, setPages] = useState<number[]>([0]);
  const [page, setPage] = useState<Page<T> | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [retry, setRetry] = useState(0);
  const offset = pages.at(-1) ?? 0;
  useEffect(() => {
    let live = true;
    const timer = setTimeout(
      () => {
        setPage(null);
        setError(null);
        load(query, offset).then(
          (result) => {
            if (!live) return;
            if (offset && !result.items.length) setPages((p) => p.slice(0, -1));
            else setPage(result);
          },
          (e: unknown) => live && setError(errorMessage(e)),
        );
      },
      query ? 180 : 0,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [load, query, offset, version, retry]);
  return (
    <>
      <div className="admin-cards-search">
        <TextField
          type="search"
          label={label}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setPages([0]);
            setPage(null);
          }}
        />
        <IconButton
          label="Refresh results"
          icon={<RefreshCw size={18} />}
          onClick={() => setRetry((n) => n + 1)}
        />
      </div>
      {error ? (
        <p className="admin-error" role="alert">
          {error}
        </p>
      ) : !page ? (
        <p role="status">Loading…</p>
      ) : page.items.length ? (
        render(page.items)
      ) : query ? (
        <p role="status">No matches. Try another search.</p>
      ) : (
        empty
      )}
      {page && (offset > 0 || page.next !== null) && (
        <div className="admin-row">
          <Button size="sm" disabled={!offset} onClick={() => setPages(pages.slice(0, -1))}>
            Previous
          </Button>
          <span className="ta-secondary">
            {offset + 1}–{offset + page.items.length}
          </span>
          <Button
            size="sm"
            disabled={page.next === null}
            onClick={() => {
              if (page.next !== null) setPages([...pages, page.next]);
            }}
          >
            Next
          </Button>
        </div>
      )}
    </>
  );
}

function ChooseItem({ card, select }: { card: Card; select: (item: Choice) => void }) {
  const [kind, setKind] = useState<Kind>(card.selection.type);
  const load = useCallback(
    (q: string, offset: number) => api.musicCards.choices(card.id, kind, q, offset),
    [card.id, kind],
  );
  return (
    <>
      <SelectField
        label="What to play"
        options={Object.entries(kinds).map(([value, label]) => ({ value, label }))}
        value={kind}
        onChange={(e) => setKind(e.target.value as Kind)}
      />
      <Results
        key={kind}
        label={kind === "album" ? "Search albums or artists" : "Search by name"}
        load={load}
        empty={<p className="ta-secondary">There are no items of this type for {card.username}.</p>}
        render={(items) => (
          <ul className="admin-changes admin-cards-choices">
            {items.map((item) => (
              <li key={item.selection.id}>
                <div className="admin-row">
                  <span>
                    <strong>{item.title}</strong>
                    {item.subtitle && (
                      <>
                        <br />
                        {item.subtitle}
                      </>
                    )}
                  </span>
                  <Button
                    size="sm"
                    aria-label={`Choose ${item.title}`}
                    onClick={() => select(item)}
                  >
                    Choose
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        )}
      />
    </>
  );
}

function ManageCard({
  card,
  revoke,
  close,
  saved,
}: {
  card: Card;
  revoke: boolean;
  close: () => void;
  saved: () => void;
}) {
  const [label, setLabel] = useState(card.label);
  const [shared, setShared] = useState(card.shared);
  const [choosing, setChoosing] = useState(false);
  const [replacement, setReplacement] = useState<Choice | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [review, setReview] = useState(false);
  const changed = !!replacement || label.trim() !== card.label || shared !== card.shared;
  const save = async () => {
    if (!revoke && !review && (replacement || (shared && !card.shared))) {
      setReview(true);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (revoke) await api.musicCards.revoke(card);
      else
        await api.musicCards.edit(card, {
          label: label.trim(),
          shared,
          ...(replacement && { selection: replacement.selection }),
        });
      saved();
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };
  const item = replacement ?? card.info;
  return (
    <Dialog
      open
      className="ta-dialog--wide"
      title={
        revoke
          ? "Revoke music card?"
          : choosing
            ? "Choose what plays"
            : review
              ? "Confirm card changes"
              : "Edit music card"
      }
      onClose={() => {
        if (!busy) close();
      }}
      actions={
        choosing ? (
          <Button onClick={() => setChoosing(false)}>Back</Button>
        ) : (
          <>
            <Button disabled={busy} onClick={review ? () => setReview(false) : close}>
              {review ? "Back" : "Cancel"}
            </Button>
            <Button
              variant="primary"
              disabled={busy || (!revoke && (!changed || !label.trim()))}
              onClick={() => void save()}
            >
              {revoke ? "Revoke card" : review ? "Confirm changes" : "Save changes"}
            </Button>
          </>
        )
      }
    >
      <div className="admin-stack admin-card-details">
        <span className="ta-secondary">
          Owned by <strong>{card.username}</strong>
        </span>
        {revoke ? (
          <p>
            All printed copies and NFC tags for <strong>{card.label}</strong> will stop working.
            This cannot be undone.
          </p>
        ) : choosing ? (
          <ChooseItem
            card={card}
            select={(value) => {
              setReplacement(value);
              setChoosing(false);
            }}
          />
        ) : review ? (
          <>
            <p>
              Every copy of <strong>{label.trim()}</strong> will open{" "}
              {item?.title ?? "an unavailable item"}.
            </p>
            <p>
              {shared
                ? "Anyone signed in to this server with the code can play this card."
                : "Only its owner and their paired readers can play this card."}
            </p>
          </>
        ) : (
          <>
            <TextField
              label="Card name"
              value={label}
              disabled={busy}
              maxLength={100}
              onChange={(e) => setLabel(e.target.value)}
            />
            <div className="admin-card-assignment">
              <span className="ta-label">
                {kinds[(replacement?.selection ?? card.selection).type]}
              </span>
              <strong>{item?.title ?? "Unavailable"}</strong>
              <span className="ta-secondary">{item?.subtitle}</span>
              <div className="admin-tile__actions">
                <Button size="sm" disabled={busy} onClick={() => setChoosing(true)}>
                  Change what plays
                </Button>
                {replacement && (
                  <Button
                    size="sm"
                    disabled={busy}
                    variant="ghost"
                    onClick={() => setReplacement(null)}
                  >
                    Undo reassignment
                  </Button>
                )}
              </div>
            </div>
            <Checkbox
              checked={shared}
              disabled={busy}
              label="Let other signed-in users play this card"
              onChange={(e) => setShared(e.target.checked)}
            />
            <p className="ta-secondary">
              Printed codes and NFC tags keep working. Home Assistant access to a changed card needs
              approval again.
            </p>
          </>
        )}
        {error && (
          <p className="admin-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}

export function MusicCards() {
  const [active, setActive] = useState<Action | null>(null);
  const [version, setVersion] = useState(0);
  const close = () => setActive(null);
  return (
    <Glass as="section" className="admin-panel admin-card-details" aria-label="All music cards">
      <Results
        label="Search by owner, card name, type or code"
        load={api.musicCards.list}
        version={version}
        empty={
          <EmptyState
            icon={<QrCode size={22} />}
            title="No music cards yet"
            body="Create a card in Tonearm under You → Music cards."
          />
        }
        render={(items) => (
          <ul className="admin-changes" aria-label="Music cards">
            {items.map((card) => (
              <li key={card.id}>
                <div className="admin-row admin-music-card">
                  <Artwork
                    size={64}
                    src={artworkUrl(card.info?.artworkId, 128)}
                    alt=""
                    seed={card.label}
                  />
                  <div className="admin-tile__text">
                    <span className="ta-label">
                      {card.username} · {card.shared ? "Shared" : "Private"}
                    </span>
                    <strong>{card.label}</strong>
                    <span className="ta-secondary">
                      {kinds[card.selection.type]} ·{" "}
                      {card.info
                        ? [card.info.title, card.info.subtitle].filter(Boolean).join(" · ")
                        : "Unavailable"}
                    </span>
                    <span className="ta-tertiary">Updated {formatDate(card.updatedAt / 1000)}</span>
                  </div>
                  <div className="admin-tile__actions">
                    <Button
                      size="sm"
                      aria-label={`Edit ${card.label}`}
                      icon={<Pencil size={15} />}
                      onClick={() => setActive({ type: "edit", card })}
                    >
                      Edit
                    </Button>
                    <Button
                      size="sm"
                      aria-label={`Reprint ${card.label}`}
                      disabled={!card.info}
                      icon={<Printer size={15} />}
                      onClick={() => setActive({ type: "print", card })}
                    >
                      Reprint
                    </Button>
                    <IconButton
                      label={`Revoke ${card.label}`}
                      icon={<Trash2 size={17} />}
                      onClick={() => setActive({ type: "revoke", card })}
                    />
                  </div>
                </div>
              </li>
            ))}
          </ul>
        )}
      />
      {active &&
        (active.type === "print" ? (
          <ReprintCard card={active.card} close={close} />
        ) : (
          <ManageCard
            card={active.card}
            revoke={active.type === "revoke"}
            close={close}
            saved={() => {
              close();
              setVersion((v) => v + 1);
            }}
          />
        ))}
    </Glass>
  );
}
