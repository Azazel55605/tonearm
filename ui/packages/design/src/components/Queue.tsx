import { useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { GripVertical, ListPlus, Trash2, X } from "lucide-react";
import type { Queue, QueueItem } from "../types/player";
import { formatDuration } from "../util";
import { Artwork } from "./Artwork";
import { Button, IconButton } from "./Button";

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

export interface ReorderableListProps {
  items: QueueItem[];
  label: string;
  onMove: (from: number, to: number) => void;
  onRemove?: ((id: string) => void) | undefined;
  onPlay?: ((id: string) => void) | undefined;
}

/**
 * A list rows can be reordered in: drag the handle (mouse, touch or pen), or
 * focus the handle and use the arrow keys. Other rows slide aside to make room.
 */
export function ReorderableList({ items, label, onMove, onRemove, onPlay }: ReorderableListProps) {
  const listRef = useRef<HTMLOListElement>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [announcement, setAnnouncement] = useState("");

  const move = (from: number, to: number) => {
    if (to < 0 || to >= items.length || from === to) return;
    onMove(from, to);
    const item = items[from];
    if (item) setAnnouncement(`${item.title} moved to position ${to + 1} of ${items.length}`);
  };

  const onHandleKey = (e: KeyboardEvent, index: number) => {
    if (e.key === "ArrowUp") move(index, index - 1);
    else if (e.key === "ArrowDown") move(index, index + 1);
    else return;
    e.preventDefault();
  };

  const onPointerDown = (e: PointerEvent<HTMLButtonElement>, index: number) => {
    const rows = listRef.current?.querySelectorAll<HTMLElement>(":scope > li");
    const row = rows?.[index];
    if (!rows || !row) return;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    const mids = Array.from(rows, (r) => {
      const b = r.getBoundingClientRect();
      return b.top + b.height / 2;
    });
    setDrag({
      index,
      pointerId: e.pointerId,
      startY: e.clientY,
      dy: 0,
      mids,
      height: row.getBoundingClientRect().height,
      target: index,
    });
  };

  const onPointerMove = (e: PointerEvent) => {
    if (!drag || e.pointerId !== drag.pointerId) return;
    const dy = e.clientY - drag.startY;
    const centre = (drag.mids[drag.index] ?? 0) + dy;
    let target = drag.index;
    drag.mids.forEach((mid, i) => {
      if (i > drag.index && centre > mid) target = i;
      if (i < drag.index && centre < mid && target === drag.index) target = i;
    });
    setDrag({ ...drag, dy, target });
  };

  const onPointerUp = (e: PointerEvent) => {
    if (!drag || e.pointerId !== drag.pointerId) return;
    setDrag(null);
    move(drag.index, drag.target);
  };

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
        {items.map((item, i) => (
          <li
            key={item.id}
            className="ta-queue-row"
            data-dragging={drag?.index === i || undefined}
            style={{ transform: `translateY(${offsetFor(i)}px)` }}
          >
            <button
              type="button"
              className="ta-queue-row__handle"
              data-no-swipe=""
              aria-label={`Move ${item.title}. Use the up and down arrow keys.`}
              onKeyDown={(e) => onHandleKey(e, i)}
              onPointerDown={(e) => onPointerDown(e, i)}
              onPointerMove={onPointerMove}
              onPointerUp={onPointerUp}
              onPointerCancel={() => setDrag(null)}
            >
              <GripVertical size={16} aria-hidden="true" />
            </button>
            <button type="button" className="ta-queue-row__main" onClick={() => onPlay?.(item.id)}>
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
              <span className="ta-data ta-secondary">{formatDuration(item.durationSec)}</span>
            </button>
            {onRemove && (
              <IconButton
                label={`Remove ${item.title} from the queue`}
                icon={<X size={16} />}
                size="sm"
                onClick={() => onRemove(item.id)}
              />
            )}
          </li>
        ))}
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
  onSaveAsPlaylist?: () => void;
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
}: QueueViewProps) {
  const total = queue.upNext.length + queue.context.items.length;
  const remaining = [...queue.upNext, ...queue.context.items].reduce(
    (s, t) => s + t.durationSec,
    0,
  );
  return (
    <div className="ta-queue">
      <div className="ta-queue__summary">
        <span className="ta-data ta-secondary">
          {total} tracks · {formatDuration(remaining)}
        </span>
        <span className="ta-queue__actions">
          {onSaveAsPlaylist && (
            <Button
              size="sm"
              variant="ghost"
              icon={<ListPlus size={16} />}
              onClick={onSaveAsPlaylist}
            >
              Save as playlist
            </Button>
          )}
          <Button
            size="sm"
            variant="ghost"
            icon={<Trash2 size={16} />}
            onClick={onClear}
            disabled={total === 0}
          >
            Clear
          </Button>
        </span>
      </div>

      {queue.history.length > 0 && (
        <details className="ta-queue__history">
          <summary className="ta-label">Played ({queue.history.length})</summary>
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
        </details>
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
        <section
          className="ta-queue__section"
          aria-label={`Continuing from ${queue.context.label}`}
        >
          <h3 className="ta-label">Continuing from {queue.context.label}</h3>
          <ReorderableList
            items={queue.context.items}
            label={`Continuing from ${queue.context.label}`}
            onMove={onMoveContext}
            onRemove={onRemove}
            onPlay={onPlay}
          />
        </section>
      )}

      {total === 0 && (
        <p className="ta-secondary ta-queue__empty">
          Nothing queued. Choose Play next or Add to queue on any track or album.
        </p>
      )}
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
