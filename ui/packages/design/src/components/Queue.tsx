import {
  memo,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { GripVertical, ListPlus, Trash2, X } from "lucide-react";
import type { Queue, QueueItem } from "../types/player";
import { formatDuration } from "../util";
import { Artwork } from "./Artwork";
import { Button, IconButton } from "./Button";
import { LevelMeter } from "./LevelMeter";

interface Drag {
  index: number;
  pointerId: number;
  startY: number;
  dy: number;
  /** Row midpoints captured when the drag started. */
  mids: number[];
  height: number;
  target: number;
}

export interface ReorderableItem extends QueueItem {
  /** Under the row: why it's here, or how it leads into the next one. */
  below?: ReactNode;
  /** Buttons at the end of the row. */
  trailing?: ReactNode;
}

export interface ReorderableListProps {
  items: ReorderableItem[];
  label: string;
  onMove: (from: number, to: number) => void;
  onRemove?: ((id: string) => void) | undefined;
  onPlay?: ((id: string) => void) | undefined;
  /** The remove button's label for a row; "Remove … from the queue" by default. */
  removeLabel?: ((title: string) => string) | undefined;
  /** False: rows can't be moved and have no handle, e.g. a playlist shown offline. */
  reorderable?: boolean;
}

const FIRST_ROWS = 30;
const MORE_ROWS = 60;

interface RowProps {
  item: ReorderableItem;
  index: number;
  offset: number;
  dragging: boolean;
  removable: boolean;
  reorderable: boolean;
  removeLabel: (title: string) => string;
  handlers: RowHandlers;
}

interface RowHandlers {
  key: (e: KeyboardEvent, index: number) => void;
  down: (e: PointerEvent<HTMLButtonElement>, index: number) => void;
  move: (e: PointerEvent) => void;
  up: (e: PointerEvent) => void;
  cancel: () => void;
  play: (id: string) => void;
  remove: (id: string) => void;
}

/** One row. Memoised: a drag re-renders only the rows that move. */
const QueueRow = memo(function QueueRow({
  item,
  index,
  offset,
  dragging,
  removable,
  reorderable,
  removeLabel,
  handlers,
}: RowProps) {
  return (
    <li
      className="ta-queue-row"
      data-dragging={dragging || undefined}
      data-unplayable={item.unplayable || undefined}
      data-tall={item.below ? "" : undefined}
      style={offset ? { transform: `translateY(${offset}px)` } : undefined}
    >
      {reorderable && (
        <button
          type="button"
          className="ta-queue-row__handle"
          data-no-swipe=""
          aria-label={`Move ${item.title}. Use the up and down arrow keys.`}
          onKeyDown={(e) => handlers.key(e, index)}
          onPointerDown={(e) => handlers.down(e, index)}
          onPointerMove={handlers.move}
          onPointerUp={handlers.up}
          onPointerCancel={handlers.cancel}
        >
          <GripVertical size={16} aria-hidden="true" />
        </button>
      )}
      <button
        type="button"
        className="ta-queue-row__main"
        disabled={item.unplayable}
        onClick={() => handlers.play(item.id)}
      >
        <Artwork
          src={item.artUrl}
          seed={`${item.artist} — ${item.album ?? item.title}`}
          alt=""
          size={40}
        />
        <span className="ta-queue-row__text">
          <span className="ta-queue-row__title">{item.title}</span>
          <span className="ta-secondary">
            {item.artist}
            {item.note && <span className="ta-queue-row__note"> · {item.note}</span>}
          </span>
        </span>
        <span className="ta-data ta-secondary">{formatDuration(item.durationSec)}</span>
      </button>
      {removable && (
        <IconButton
          label={removeLabel(item.title)}
          icon={<X size={16} />}
          size="sm"
          onClick={() => handlers.remove(item.id)}
        />
      )}
      {item.trailing}
      {item.below && <div className="ta-queue-row__below">{item.below}</div>}
    </li>
  );
});

/**
 * A list rows can be reordered in: drag the handle (mouse, touch or pen), or
 * focus the handle and use the arrow keys. Other rows slide aside to make room.
 */
const fromQueue = (title: string) => `Remove ${title} from the queue`;

export function ReorderableList({
  items,
  label,
  onMove,
  onRemove,
  onPlay,
  removeLabel = fromQueue,
  reorderable = true,
}: ReorderableListProps) {
  const listRef = useRef<HTMLOListElement>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [announcement, setAnnouncement] = useState("");
  // Long queues (a shuffled library) build the first rows straight away and
  // the rest as they are scrolled toward, so opening the queue stays quick.
  const [shown, setShown] = useState(FIRST_ROWS);
  const more = useRef<HTMLLIElement>(null);
  // Without IntersectionObserver there's no way to load more, so build them all.
  const limit = typeof IntersectionObserver === "undefined" ? Infinity : shown;
  const hasMore = items.length > limit;
  useEffect(() => {
    const el = more.current;
    if (!el || !hasMore) return;
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) setShown((n) => n + MORE_ROWS);
      },
      { rootMargin: "600px 0px" },
    );
    io.observe(el);
    return () => io.disconnect();
  }, [hasMore, limit]);
  // Handlers read the latest props and drag through a ref, so they keep their
  // identity and the memoised rows don't re-render on every pointer move.
  const latest = useRef({ items, onMove, onRemove, onPlay, drag });
  useLayoutEffect(() => {
    latest.current = { items, onMove, onRemove, onPlay, drag };
  });

  const handlers = useMemo<RowHandlers>(() => {
    const move = (from: number, to: number) => {
      const { items, onMove } = latest.current;
      if (to < 0 || to >= items.length || from === to) return;
      onMove(from, to);
      const item = items[from];
      if (item) setAnnouncement(`${item.title} moved to position ${to + 1} of ${items.length}`);
    };
    const update = (next: Drag | null) => {
      latest.current.drag = next;
      setDrag(next);
    };
    return {
      key: (e, index) => {
        if (e.key === "ArrowUp") move(index, index - 1);
        else if (e.key === "ArrowDown") move(index, index + 1);
        else return;
        e.preventDefault();
      },
      down: (e, index) => {
        const rows = listRef.current?.querySelectorAll<HTMLElement>(":scope > li");
        const row = rows?.[index];
        if (!rows || !row) return;
        e.currentTarget.setPointerCapture?.(e.pointerId);
        const mids = Array.from(rows, (r) => {
          const b = r.getBoundingClientRect();
          return b.top + b.height / 2;
        });
        update({
          index,
          pointerId: e.pointerId,
          startY: e.clientY,
          dy: 0,
          mids,
          height: row.getBoundingClientRect().height,
          target: index,
        });
      },
      move: (e) => {
        const drag = latest.current.drag;
        if (!drag || e.pointerId !== drag.pointerId) return;
        const dy = e.clientY - drag.startY;
        const centre = (drag.mids[drag.index] ?? 0) + dy;
        let target = drag.index;
        drag.mids.forEach((mid, i) => {
          if (i > drag.index && centre > mid) target = i;
          if (i < drag.index && centre < mid && target === drag.index) target = i;
        });
        update({ ...drag, dy, target });
      },
      up: (e) => {
        const drag = latest.current.drag;
        if (!drag || e.pointerId !== drag.pointerId) return;
        update(null);
        move(drag.index, drag.target);
      },
      cancel: () => update(null),
      play: (id) => latest.current.onPlay?.(id),
      remove: (id) => latest.current.onRemove?.(id),
    };
  }, []);

  const offsetFor = (i: number) => {
    if (!drag) return 0;
    if (i === drag.index) return drag.dy;
    if (drag.index < drag.target && i > drag.index && i <= drag.target) return -drag.height;
    if (drag.index > drag.target && i < drag.index && i >= drag.target) return drag.height;
    return 0;
  };

  return (
    <>
      <ol ref={listRef} className="ta-queue-list" role="list" aria-label={label}>
        {items.slice(0, limit).map((item, i) => (
          <QueueRow
            key={item.id}
            item={item}
            index={i}
            offset={offsetFor(i)}
            dragging={drag?.index === i}
            removable={!!onRemove}
            removeLabel={removeLabel}
            reorderable={reorderable}
            handlers={handlers}
          />
        ))}
        {hasMore && <li ref={more} className="ta-queue-list__more" aria-hidden="true" />}
      </ol>
      <span className="ta-visually-hidden" aria-live="polite">
        {announcement}
      </span>
    </>
  );
}

export interface QueueViewProps {
  queue: Queue;
  onMoveUpNext: (from: number, to: number) => void;
  onMoveContext: (from: number, to: number) => void;
  onRemove: (id: string) => void;
  onPlay?: (id: string) => void;
  onClear: () => void;
  onSaveAsPlaylist?: (() => void) | undefined;
  /** Before the other queue actions, e.g. undo and saved queues. */
  tools?: ReactNode;
  /** Shown when there is no current track. Keep tools mounted as a saved queue opens. */
  emptyState?: ReactNode;
  /** After the upcoming tracks, e.g. radio controls. */
  footer?: ReactNode;
}

/** The queue: history (collapsed), tracks the listener added, then the album or playlist it continues from. */
export function QueueView({
  queue,
  onMoveUpNext,
  onMoveContext,
  onRemove,
  onPlay,
  onClear,
  onSaveAsPlaylist,
  tools,
  emptyState,
  footer,
}: QueueViewProps) {
  // The queue someone built themselves has no source to name.
  const contextTitle = queue.context.label ? `Continuing from ${queue.context.label}` : "Up next";
  const [historyOpen, setHistoryOpen] = useState(false);
  const total = queue.upNext.length + queue.context.items.length;
  const remaining = [...queue.upNext, ...queue.context.items].reduce(
    (s, t) => s + t.durationSec,
    0,
  );
  return (
    <div className="ta-queue">
      <div className="ta-queue__summary" data-empty={!!emptyState || undefined}>
        {emptyState || (
          <span className="ta-data ta-secondary">
            {total} {total === 1 ? "track" : "tracks"} · {formatDuration(remaining)}
          </span>
        )}
        <div className="ta-queue__actions">
          {tools}
          {!emptyState && onSaveAsPlaylist && (
            <Button
              size="sm"
              variant="ghost"
              icon={<ListPlus size={16} />}
              onClick={onSaveAsPlaylist}
            >
              Save as playlist
            </Button>
          )}
          {!emptyState && (
            <Button
              size="sm"
              variant="ghost"
              icon={<Trash2 size={16} />}
              onClick={onClear}
              disabled={total === 0}
            >
              Clear
            </Button>
          )}
        </div>
      </div>

      {queue.history.length > 0 && (
        <details
          className="ta-queue__history"
          onToggle={(e) => setHistoryOpen(e.currentTarget.open)}
        >
          <summary className="ta-label">Played ({queue.history.length})</summary>
          {/* Collapsed by default: rows are only built once it's opened. */}
          {historyOpen && (
            <ol className="ta-queue-list" role="list" aria-label="Played">
              {queue.history.map((item) => (
                <li key={item.id} className="ta-queue-row" data-played="">
                  <button
                    type="button"
                    className="ta-queue-row__main"
                    onClick={() => onPlay?.(item.id)}
                  >
                    <Artwork
                      src={item.artUrl}
                      seed={`${item.artist} — ${item.album ?? item.title}`}
                      alt=""
                      size={40}
                    />
                    <span className="ta-queue-row__text">
                      <span className="ta-queue-row__title">{item.title}</span>
                      <span className="ta-secondary">{item.artist}</span>
                    </span>
                  </button>
                </li>
              ))}
            </ol>
          )}
        </details>
      )}

      {queue.current && (
        <section className="ta-queue__section" aria-label="Current track">
          <h3 className="ta-label">Current track</h3>
          <div className="ta-queue-row" data-current="">
            <div className="ta-queue-row__main">
              <Artwork
                src={queue.current.artUrl}
                seed={`${queue.current.artist} — ${queue.current.album ?? queue.current.title}`}
                alt=""
                size={40}
              />
              <span className="ta-queue-row__text">
                <span className="ta-queue-row__title">{queue.current.title}</span>
                <span className="ta-secondary">{queue.current.artist}</span>
              </span>
              <LevelMeter />
            </div>
          </div>
        </section>
      )}

      {queue.upNext.length > 0 && (
        <section className="ta-queue__section" aria-label="Playing next">
          <h3 className="ta-label">Playing next</h3>
          <ReorderableList
            items={queue.upNext}
            label="Playing next"
            onMove={onMoveUpNext}
            onRemove={onRemove}
            onPlay={onPlay}
          />
        </section>
      )}

      {queue.context.items.length > 0 && (
        <section className="ta-queue__section" aria-label={contextTitle}>
          <h3 className="ta-label">{contextTitle}</h3>
          <ReorderableList
            items={queue.context.items}
            label={contextTitle}
            onMove={onMoveContext}
            onRemove={onRemove}
            onPlay={onPlay}
          />
        </section>
      )}

      {!emptyState && total === 0 && (
        <p className="ta-secondary ta-queue__empty">
          Nothing queued. Choose Play next or Add to queue on any track or album.
        </p>
      )}
      {footer}
    </div>
  );
}

/** Moves an item within an array, returning a new array. */
export function moveItem<T>(list: readonly T[], from: number, to: number): T[] {
  const next = [...list];
  const [item] = next.splice(from, 1);
  if (item !== undefined) next.splice(to, 0, item);
  return next;
}
