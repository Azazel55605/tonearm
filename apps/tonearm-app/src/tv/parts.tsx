import { useEffect, useState, type ReactNode, type RefObject } from "react";
import { MoreHorizontal } from "lucide-react";
import {
  Artwork,
  STAGE_KINDS,
  STAGE_LABEL,
  STATUS_LABEL,
  formatDuration,
  type StageStatus,
} from "@tonearm/design";
import { errorText, type Track } from "../bridge";
import { tvArt, tvTrackArt } from "./library";
import type { TvPlayer } from "./player";

/** Loads once per key change and ignores replies that arrive after the key moved on. */
export function useTvLoad<T>(load: () => Promise<T>, key: unknown) {
  const [state, setState] = useState<{ key: unknown; data?: T; error?: string }>({ key });
  useEffect(() => {
    let live = true;
    load().then(
      (data) => live && setState({ key, data }),
      (e: unknown) => live && setState({ key, error: errorText(e) }),
    );
    return () => {
      live = false;
    };
    // `load` is recreated each render; the key says when to load again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  const current = state.key === key;
  return {
    data: current ? state.data : undefined,
    error: current ? state.error : undefined,
    loading: !current || (state.data === undefined && state.error === undefined),
  };
}

/**
 * Rows of a long list that should be mounted: the visible ones and a short buffer.
 * Rows have a fixed height, so the list can be sized without measuring them.
 */
export function useTvWindow(
  scroller: RefObject<HTMLElement | null>,
  list: RefObject<HTMLElement | null>,
  rowHeight: number,
  rows: number,
  buffer = 2,
) {
  const [view, setView] = useState({ top: 0, height: 540 });
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    let frame = 0;
    const read = () => {
      frame = 0;
      // The scroller is the list's offset parent, so offsetTop is the header above it.
      const top = el.scrollTop - (list.current?.offsetTop ?? 0);
      setView((v) =>
        v.top === top && v.height === el.clientHeight ? v : { top, height: el.clientHeight },
      );
    };
    const schedule = () => {
      frame ||= requestAnimationFrame(read);
    };
    read();
    el.addEventListener("scroll", schedule, { passive: true });
    window.addEventListener("resize", schedule);
    return () => {
      cancelAnimationFrame(frame);
      el.removeEventListener("scroll", schedule);
      window.removeEventListener("resize", schedule);
    };
  }, [scroller, list]);
  const first = Math.max(0, Math.floor(view.top / rowHeight) - buffer);
  const last = Math.min(rows, Math.ceil((view.top + view.height) / rowHeight) + buffer);
  return { first, last, top: Math.max(0, Math.floor(view.top / rowHeight)) };
}

/** The five-segment trace from the TV snapshot, using the design system's trace styles. */
export function TvTrace({ signal }: { signal: TvPlayer["signal"] }) {
  return (
    <span
      className="ta-trace tv-trace"
      role="img"
      aria-label={`Signal path, ${STATUS_LABEL[signal.status]}. ${signal.text}.`}
    >
      {STAGE_KINDS.map((kind, i) => (
        <span
          key={kind}
          className="ta-trace__segment"
          title={STAGE_LABEL[kind]}
          data-status={(signal.stages[i] as StageStatus | null) ?? "absent"}
        />
      ))}
    </span>
  );
}

export function TvNotice({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <div className="tv-notice" role="status">
      <p>{children}</p>
      {action}
    </div>
  );
}

export function TvError({ message, retry }: { message: string; retry?: () => void }) {
  return (
    <TvNotice
      action={
        retry && (
          <button type="button" className="tv-pill" onClick={retry}>
            Try again
          </button>
        )
      }
    >
      {message}
    </TvNotice>
  );
}

export interface TvTileProps {
  id: string;
  title: string;
  subtitle?: string | undefined;
  artworkId?: number | null | undefined;
  cover?: string | undefined;
  seed?: string;
  round?: boolean;
  onSelect: () => void;
  /** Explicit neighbours, e.g. the first tile in a row going left to the rail. */
  left?: string | undefined;
  right?: string | undefined;
  /** Where the cursor starts when the page opens. */
  initial?: boolean;
}

/** A cover with two lines of text. Covers load lazily at tile size. */
export function TvTile({
  id,
  title,
  subtitle,
  artworkId,
  cover,
  seed,
  round,
  onSelect,
  left,
  right,
  initial,
}: TvTileProps) {
  return (
    <button
      type="button"
      id={id}
      className="tv-tile"
      data-tv-default={initial || undefined}
      data-round={round || undefined}
      data-tv-left={left}
      data-tv-right={right}
      onClick={onSelect}
    >
      <Artwork
        src={cover ?? tvArt(artworkId, "tile")}
        seed={seed ?? `${title} — ${subtitle ?? ""}`}
        alt=""
        loading="lazy"
        className="tv-tile__art"
      />
      <span className="tv-tile__title">{title}</span>
      {subtitle && <span className="tv-tile__subtitle">{subtitle}</span>}
    </button>
  );
}

/** A titled horizontal row of tiles. Left/Right move along the row, Up/Down between rows. */
export function TvRow({ title, children, id }: { title: string; children: ReactNode; id: string }) {
  return (
    <section className="tv-row" aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`} className="tv-row__title">
        {title}
      </h2>
      <div className="tv-row__items">{children}</div>
    </section>
  );
}

export const TRACK_ROW_HEIGHT = 56;

export interface TvTrackRowProps {
  id: string;
  track: Track;
  /** Shown in the first column: a track number or queue position. */
  number?: number | string | undefined;
  current?: boolean;
  /** Show the album cover instead of the number, for mixed lists. */
  cover?: boolean;
  onPlay: () => void;
  onMore?: (() => void) | undefined;
  /** Where the cursor starts when the page opens. */
  initial?: boolean;
}

export function TvTrackRow({
  id,
  track,
  number,
  current,
  cover,
  onPlay,
  onMore,
  initial,
}: TvTrackRowProps) {
  const live = track.provider?.live;
  return (
    <div className="tv-track" data-current={current || undefined}>
      <button
        type="button"
        id={id}
        className="tv-track__main"
        data-tv-default={initial || undefined}
        data-tv-right={onMore ? `${id}-more` : undefined}
        onClick={onPlay}
        aria-current={current ? "true" : undefined}
      >
        {cover ? (
          <Artwork
            src={tvTrackArt(track, "list")}
            seed={`${track.artist.name} — ${track.album.name}`}
            alt=""
            loading="lazy"
            className="tv-track__art"
          />
        ) : (
          <span className="tv-track__number">{number ?? ""}</span>
        )}
        <span className="tv-track__text">
          <span className="tv-track__title">{track.title}</span>
          <span className="tv-track__artist">
            {track.artist.name}
            {cover ? ` · ${track.album.name}` : ""}
          </span>
        </span>
        <span className="tv-track__time">
          {live ? "Live" : formatDuration(track.durationMs / 1000)}
        </span>
      </button>
      {onMore && (
        <button
          type="button"
          id={`${id}-more`}
          className="tv-icon-button"
          aria-label={`More for ${track.title}`}
          data-tv-left={id}
          onClick={onMore}
        >
          <MoreHorizontal aria-hidden="true" size={20} />
        </button>
      )}
    </div>
  );
}
