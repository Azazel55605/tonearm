import { useEffect, useState, type ReactNode, type Ref } from "react";
import { CircleArrowDown, Play } from "lucide-react";
import { cx, formatDuration } from "../util";
import { Artwork } from "./Artwork";
import { IconButton } from "./Button";
import { MenuButton, useMenuTrigger, type MenuPoint } from "./ItemMenu";
import { LevelMeter } from "./LevelMeter";
import { FavouriteButton, type FavouriteState } from "./Favourite";

/** Marks an item that's downloaded to this device. */
export function DownloadedMark() {
  return (
    <span className="ta-downloaded" title="Downloaded">
      <CircleArrowDown size={14} aria-hidden="true" />
      <span className="ta-visually-hidden">Downloaded</span>
    </span>
  );
}

export interface AlbumCardProps {
  title: string;
  artist: string;
  artUrl?: string | undefined;
  /** Short format hint shown under the artist, e.g. "24/96" or "DSD64". */
  badge?: string | undefined;
  onOpen?: () => void;
  /** Opens the item menu: right-click, long-press, or the "⋯" shown on hover. */
  onMenu?: ((at: MenuPoint) => void) | undefined;
  /** Plays it from a button on the cover, shown while the pointer is over the card. */
  onPlay?: (() => void) | undefined;
  /** Downloaded to this device. */
  downloaded?: boolean;
  /** Artwork other than one cover, e.g. a playlist's `ArtMosaic`. */
  art?: ReactNode;
  /** Its place among all cards when only some are mounted (`AlbumWindow`). */
  position?: { index: number; total: number } | undefined;
}

/**
 * A playlist cover: the first four album covers in a 2×2 grid, or one
 * generated cover when there are fewer than four.
 */
export function ArtMosaic({
  urls,
  seed,
  className,
}: {
  urls: (string | undefined)[];
  seed: string;
  className?: string | undefined;
}) {
  const four = urls.slice(0, 4);
  if (four.length < 4)
    return <Artwork src={four[0]} seed={seed} alt="" className={cx(className)} />;
  return (
    <span className={cx("ta-art-mosaic", className)} aria-hidden="true">
      {four.map((url, i) => (
        <Artwork key={i} src={url} seed={`${seed} ${i}`} alt="" />
      ))}
    </span>
  );
}

export function AlbumCard({
  title,
  artist,
  artUrl,
  badge,
  onOpen,
  onMenu,
  onPlay,
  downloaded = false,
  art,
  position,
}: AlbumCardProps) {
  const trigger = useMenuTrigger(onMenu);
  return (
    <div
      className="ta-album-card"
      role="listitem"
      aria-posinset={position && position.index + 1}
      aria-setsize={position?.total}
    >
      {onMenu && (
        <MenuButton
          className="ta-album-card__more"
          variant="glass"
          label={`More for ${title}`}
          onMenu={onMenu}
        />
      )}
      <button
        type="button"
        className="ta-album-card__hit"
        data-browse-link=""
        onClick={onOpen}
        {...trigger}
      >
        {art ?? (
          <Artwork
            src={artUrl}
            seed={`${artist} — ${title}`}
            alt=""
            className="ta-album-card__art"
          />
        )}
        <span className="ta-album-card__title">{title}</span>
      </button>
      {onPlay && (
        <span className="ta-album-card__play">
          <IconButton
            variant="glass"
            label={`Play ${title}`}
            icon={<Play size={18} fill="currentColor" />}
            onClick={onPlay}
          />
        </span>
      )}
      <span className="ta-album-card__meta">
        <span className="ta-secondary">{artist}</span>
        {(badge || downloaded) && (
          <span className="ta-album-card__badges">
            {downloaded && <DownloadedMark />}
            {badge && <span className="ta-album-card__badge ta-data ta-tertiary">{badge}</span>}
          </span>
        )}
      </span>
    </div>
  );
}

/** Grids whose first covers have arrived since the app started. */
const arrived = new Set<string>();
/** Until the last of the first covers is in place. */
const ARRIVAL_MS = 1000;

export function AlbumGrid({
  children,
  label,
  arrive,
  ref,
}: {
  ref?: Ref<HTMLDivElement>;
  children: ReactNode;
  label: string;
  /** Names the page; the first time it opens, its first covers fade up one after the other. */
  arrive?: string | undefined;
}) {
  const [arriving, setArriving] = useState(arrive !== undefined && !arrived.has(arrive));
  useEffect(() => {
    if (arrive !== undefined) arrived.add(arrive);
    const timer = setTimeout(() => setArriving(false), ARRIVAL_MS);
    return () => clearTimeout(timer);
  }, [arrive]);
  return (
    <div
      ref={ref}
      className="ta-album-grid"
      role="list"
      aria-label={label}
      data-arriving={arriving || undefined}
    >
      {children}
    </div>
  );
}

export interface TrackRowProps {
  /** Absolute position and full size when only some list rows are mounted. */
  position?: { index: number; total: number };
  artwork?: ReactNode;
  index?: number | undefined;
  title: string;
  artist?: string | undefined;
  /** Null when the length isn't known. */
  durationSec: number | null;
  format?: string | undefined;
  /** Marks the row as the one currently playing. */
  current?: boolean;
  onPlay?: (() => void) | undefined;
  /** A heart; on phones it shows only when on. */
  favourite?: FavouriteState | undefined;
  trailing?: ReactNode;
  /** Opens the item menu on right-click or long-press. */
  onMenu?: ((at: MenuPoint) => void) | undefined;
  /** Downloaded to this device. */
  downloaded?: boolean;
  /** A line under the row, e.g. the lyric a search matched. */
  below?: ReactNode;
}

export function TrackRow({
  position,
  artwork,
  index,
  title,
  artist,
  durationSec,
  format,
  current = false,
  onPlay,
  favourite,
  trailing,
  onMenu,
  downloaded = false,
  below,
}: TrackRowProps) {
  const trigger = useMenuTrigger(onMenu);
  // Without a number the cover stands in its place.
  const cover = !!artwork && index === undefined;
  return (
    <li
      className={cx("ta-track-row")}
      data-current={current || undefined}
      aria-posinset={position?.index}
      aria-setsize={position?.total}
    >
      <button
        type="button"
        className="ta-track-row__hit"
        data-cover={cover || undefined}
        onClick={onPlay}
        aria-current={current ? "true" : undefined}
        {...trigger}
      >
        {cover ? (
          <span className="ta-track-row__cover">
            {artwork}
            {current && <LevelMeter />}
          </span>
        ) : (
          <>
            {artwork}
            <span className="ta-track-row__index ta-data" aria-hidden="true">
              {current ? <LevelMeter /> : index}
            </span>
          </>
        )}
        <span className="ta-track-row__text">
          <span className="ta-track-row__title">{title}</span>
          {artist && <span className="ta-track-row__artist ta-secondary">{artist}</span>}
        </span>
        <span className="ta-track-row__meta">
          {downloaded && <DownloadedMark />}
          {format && <span className="ta-data ta-tertiary ta-track-row__format">{format}</span>}
          {durationSec !== null && (
            <span className="ta-data ta-secondary">{formatDuration(durationSec)}</span>
          )}
        </span>
      </button>
      {favourite && (
        <FavouriteButton size="sm" className="ta-track-row__favourite" {...favourite} />
      )}
      {trailing && <span className="ta-track-row__trailing">{trailing}</span>}
      {below && <div className="ta-track-row__below">{below}</div>}
    </li>
  );
}

export function TrackList({
  ref,
  children,
  label,
  className,
}: {
  ref?: Ref<HTMLOListElement>;
  children: ReactNode;
  label: string;
  className?: string | undefined;
}) {
  return (
    <ol ref={ref} className={cx("ta-track-list", className)} role="list" aria-label={label}>
      {children}
    </ol>
  );
}
