import type { ReactNode } from "react";

/** A large button to a personal page: Favourites, History, Stats. */
export function ShortcutTile({
  icon,
  title,
  meta,
  badge,
  onOpen,
}: {
  icon: ReactNode;
  title: string;
  /** One short line, e.g. "128 tracks" or "2 h ago". */
  meta?: string | undefined;
  /** A count that wants attention, in words for screen readers, e.g. "12 new". */
  badge?: string | undefined;
  onOpen: () => void;
}) {
  return (
    <button type="button" className="ta-shortcut" onClick={onOpen}>
      <span className="ta-shortcut__icon" aria-hidden="true">
        {icon}
      </span>
      <span className="ta-shortcut__title">{title}</span>
      {meta && <span className="ta-shortcut__meta ta-secondary">{meta}</span>}
      {badge && <span className="ta-shortcut__badge ta-data">{badge}</span>}
    </button>
  );
}

export function ShortcutRow({ children, label }: { children: ReactNode; label: string }) {
  return (
    <nav className="ta-shortcuts" aria-label={label}>
      {children}
    </nav>
  );
}

/** A row of cards that scrolls sideways, e.g. mixes. Children are `AlbumCard`s. */
export function ScrollRow({ children, label }: { children: ReactNode; label: string }) {
  return (
    <div className="ta-scroll-row" role="list" aria-label={label}>
      {children}
    </div>
  );
}
