import { useLayoutEffect, useRef, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";
import { cx } from "../util";

export interface Crumb {
  label: string;
  /** Leave out for the current place (the last crumb). */
  onSelect?: (() => void) | undefined;
  icon?: ReactNode;
}

/**
 * Where you are in a hierarchy, such as folders. One scrollable row of pill
 * segments; on long paths it scrolls so the current place stays in view.
 */
export function Breadcrumbs({
  items,
  label,
  className,
}: {
  items: Crumb[];
  label: string;
  className?: string;
}) {
  const list = useRef<HTMLOListElement>(null);
  const key = items.map((i) => i.label).join("/");
  useLayoutEffect(() => {
    const el = list.current;
    if (el) el.scrollLeft = el.scrollWidth;
  }, [key]);
  return (
    <nav data-no-swipe="" aria-label={label} className={cx("ta-crumbs", className)}>
      <ol ref={list}>
        {items.map((item, i) => (
          <li key={`${i}:${item.label}`}>
            {i > 0 && <ChevronRight size={14} aria-hidden="true" className="ta-crumbs__sep" />}
            {item.onSelect ? (
              <button type="button" className="ta-crumbs__item" onClick={item.onSelect}>
                {item.icon}
                <span>{item.label}</span>
              </button>
            ) : (
              <span className="ta-crumbs__item" aria-current="page">
                {item.icon}
                <span>{item.label}</span>
              </span>
            )}
          </li>
        ))}
      </ol>
    </nav>
  );
}
