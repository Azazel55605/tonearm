import { useEffect, useEffectEvent, useRef, type ReactNode } from "react";
import { ArrowLeft, ListPlus, ListStart } from "lucide-react";
import {
  Artwork,
  Button,
  IconButton,
  MenuButton,
  TrackRow,
  type MenuPoint,
  AlbumGridSkeleton,
  TrackListSkeleton,
} from "@tonearm/design";
import type { Track } from "../client";
import { useApp, useCompact, useCurrent } from "./app";
import { TrackWindow } from "./TrackWindow";
import { formatBadge } from "./text";

export function Head({
  label,
  title,
  children,
  tools,
}: {
  label?: string | undefined;
  title: string;
  children?: ReactNode;
  tools?: ReactNode;
}) {
  return (
    <header className="player-head">
      <div className="player-head__text">
        {label && <span className="ta-label">{label}</span>}
        <h1 className="ta-headline">{title}</h1>
        {children}
      </div>
      {tools && <div className="player-head__tools">{tools}</div>}
    </header>
  );
}

export function BackButton() {
  const { nav } = useApp();
  return (
    <Button
      variant="ghost"
      icon={<ArrowLeft size={16} />}
      className="player-back"
      // A page opened from a link has nothing before it.
      onClick={() => (nav.getSnapshot().visit ? nav.back() : nav.go({ page: "albums" }))}
    >
      Back
    </Button>
  );
}

export function Problem({ message, onRetry }: { message: string; onRetry?: () => void }) {
  return (
    <div className="player-problem" role="alert">
      <p>{message}</p>
      {onRetry && (
        <Button size="sm" onClick={onRetry}>
          Try again
        </Button>
      )}
    </div>
  );
}

export function Loading({ children, shape }: { children: string; shape?: "covers" | "rows" }) {
  if (shape === "covers") return <AlbumGridSkeleton label={children} />;
  if (shape === "rows") return <TrackListSkeleton label={children} />;
  return (
    <p role="status" className="ta-secondary">
      {children}
    </p>
  );
}

/** Reads the next page as the end of a list comes near. */
export function More({
  done,
  error,
  onMore,
}: {
  done: boolean;
  error: string | undefined;
  onMore: () => void;
}) {
  const end = useRef<HTMLDivElement>(null);
  const more = useEffectEvent(onMore);
  useEffect(() => {
    const el = end.current;
    if (!el || done || error || typeof IntersectionObserver === "undefined") return;
    let near = false;
    const io = new IntersectionObserver(
      (entries) => {
        near = entries.at(-1)?.isIntersecting ?? false;
        if (near) more();
      },
      { rootMargin: "800px 0px" },
    );
    io.observe(el);
    // A short page can leave the end in view, which isn't a new crossing.
    const timer = setInterval(() => near && more(), 500);
    return () => {
      io.disconnect();
      clearInterval(timer);
    };
  }, [done, error]);
  if (done) return null;
  return (
    <div ref={end} className="player-more">
      {error && <Problem message={error} />}
      <Button variant="ghost" onClick={onMore}>
        {error ? "Try again" : "Load more"}
      </Button>
    </div>
  );
}

export interface TrackRowsProps {
  label: string;
  tracks: readonly Track[];
  /** What Play uses, when that's more than these rows. */
  queue?: { tracks: readonly Track[]; from: number };
  covers?: boolean;
  numbered?: boolean;
  total?: number;
}

export function TrackRows({ label, tracks, queue, covers, numbered, total }: TrackRowsProps) {
  const app = useApp();
  const compact = useCompact();
  const current = useCurrent();
  return (
    <TrackWindow label={label} tracks={tracks}>
      {(t, i) => {
        const play = () => app.play(queue?.tracks ?? tracks, (queue?.from ?? 0) + i);
        const menu = (at: MenuPoint) => app.openMenu({ kind: "track", track: t, play }, at);
        return (
          <TrackRow
            key={t.id}
            position={{ index: i + 1, total: total ?? tracks.length }}
            index={numbered ? (t.trackNumber ?? undefined) : i + 1}
            artwork={
              covers && (
                <Artwork
                  className="player-tracks__cover"
                  src={app.player.api.art(t.artworkId, 192)}
                  seed={`${t.albumArtist.name} — ${t.album.name}`}
                  alt=""
                />
              )
            }
            title={t.title}
            artist={t.artist.name}
            durationSec={t.durationMs / 1000}
            format={formatBadge(t.format)}
            current={t.id === current}
            onPlay={play}
            onMenu={menu}
            trailing={
              <span className="player-row-actions">
                {!compact && (
                  <span className="ta-row-quick">
                    <IconButton
                      size="sm"
                      label={`Play ${t.title} next`}
                      icon={<ListStart size={16} />}
                      onClick={() => app.enqueue([t], true, t.title)}
                    />
                    <IconButton
                      size="sm"
                      label={`Add ${t.title} to the queue`}
                      icon={<ListPlus size={16} />}
                      onClick={() => app.enqueue([t], false, t.title)}
                    />
                  </span>
                )}
                <MenuButton label={`More for ${t.title}`} onMenu={menu} />
              </span>
            }
          />
        );
      }}
    </TrackWindow>
  );
}
