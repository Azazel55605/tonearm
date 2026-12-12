import type { ReactNode } from "react";

export interface RankedItem {
  key: string;
  title: string;
  subtitle?: string | undefined;
  /** E.g. "12 plays". */
  count: string;
  art?: ReactNode;
  onOpen?: (() => void) | undefined;
}

/** A numbered top list, e.g. top artists in Stats. */
export function RankedList({ label, items }: { label: string; items: RankedItem[] }) {
  return (
    <ol className="ta-ranked" aria-label={label}>
      {items.map((item, i) => {
        const body = (
          <>
            <span className="ta-ranked__rank ta-data" aria-hidden="true">
              {i + 1}
            </span>
            {item.art}
            <span className="ta-ranked__text">
              <span className="ta-ranked__title">{item.title}</span>
              {item.subtitle && <span className="ta-secondary">{item.subtitle}</span>}
            </span>
            <span className="ta-ranked__count ta-data ta-secondary">{item.count}</span>
          </>
        );
        return (
          <li key={item.key} className="ta-ranked__item">
            {item.onOpen ? (
              <button type="button" className="ta-ranked__hit" onClick={item.onOpen}>
                {body}
              </button>
            ) : (
              <span className="ta-ranked__hit">{body}</span>
            )}
          </li>
        );
      })}
    </ol>
  );
}
