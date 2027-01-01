import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { cx } from "../util";

export interface TabDefinition<T extends string> {
  id: T;
  label: string;
  content: ReactNode;
}

export interface TabsProps<T extends string> {
  tabs: TabDefinition<T>[];
  value: T;
  onChange: (id: T) => void;
  /** Accessible name of the tab list. */
  label: string;
  className?: string;
}

/** Accessible tabs: arrow keys, Home and End move between tabs (automatic activation). */
export function TabList<T extends string>({
  tabs,
  value,
  onChange,
  label,
  base,
  panelId,
}: {
  tabs: ReadonlyArray<Pick<TabDefinition<T>, "id" | "label">>;
  value: T;
  onChange: (id: T) => void;
  label: string;
  base: string;
  panelId?: string;
}) {
  const refs = useRef(new Map<T, HTMLButtonElement>());
  const onKeyDown = (e: KeyboardEvent) => {
    const i = tabs.findIndex((t) => t.id === value);
    const last = tabs.length - 1;
    const next =
      e.key === "ArrowRight"
        ? i === last
          ? 0
          : i + 1
        : e.key === "ArrowLeft"
          ? i === 0
            ? last
            : i - 1
          : e.key === "Home"
            ? 0
            : e.key === "End"
              ? last
              : -1;
    const tab = tabs[next];
    if (!tab) return;
    e.preventDefault();
    onChange(tab.id);
    refs.current.get(tab.id)?.focus();
  };

  // A pill slides under the selected tab instead of jumping between tabs.
  const listRef = useRef<HTMLDivElement>(null);
  const [pill, setPill] = useState<{ x: number; w: number } | null>(null);
  useLayoutEffect(() => {
    const measure = () => {
      const el = refs.current.get(value);
      if (el) setPill({ x: el.offsetLeft, w: el.offsetWidth });
    };
    measure();
    const list = listRef.current;
    if (!list || typeof ResizeObserver === "undefined") return;
    // Written straight to the element: scrolling the tabs needn't render anything.
    const edges = () => {
      list.toggleAttribute("data-before", list.scrollLeft > 1);
      list.toggleAttribute("data-after", list.scrollLeft + list.clientWidth < list.scrollWidth - 1);
    };
    const show = () => {
      const el = refs.current.get(value);
      // Only the list scrolls; `scrollIntoView` would move the page too.
      if (el && list.scrollWidth > list.clientWidth)
        list.scrollLeft = el.offsetLeft - (list.clientWidth - el.offsetWidth) / 2;
      edges();
    };
    show();
    const ro = new ResizeObserver(() => {
      measure();
      show();
    });
    ro.observe(list);
    list.addEventListener("scroll", edges, { passive: true });
    return () => {
      ro.disconnect();
      list.removeEventListener("scroll", edges);
    };
  }, [value, tabs.length]);

  return (
    <div
      ref={listRef}
      role="tablist"
      aria-label={label}
      className="ta-tabs__list"
      data-indicator={pill ? "" : undefined}
      onKeyDown={onKeyDown}
    >
      {pill && (
        <span
          className="ta-tabs__indicator"
          aria-hidden="true"
          style={{
            transform: `translateX(calc(${pill.x}px + var(--ta-tab-drag, 0%)))`,
            inlineSize: `${pill.w}px`,
          }}
        />
      )}
      {tabs.map((t) => (
        <button
          key={t.id}
          ref={(el) => {
            if (el) refs.current.set(t.id, el);
            else refs.current.delete(t.id);
          }}
          type="button"
          role="tab"
          id={`${base}-tab-${t.id}`}
          aria-selected={t.id === value}
          aria-controls={panelId ?? `${base}-panel-${t.id}`}
          tabIndex={t.id === value ? 0 : -1}
          className="ta-tabs__tab"
          onClick={() => onChange(t.id)}
        >
          {t.label}
        </button>
      ))}
    </div>
  );
}

export function Tabs<T extends string>({ tabs, value, onChange, label, className }: TabsProps<T>) {
  const base = useId();
  const current = tabs.find((t) => t.id === value);
  return (
    <div className={cx("ta-tabs", className)}>
      <TabList {...{ tabs, value, onChange, label, base }} panelId={`${base}-panel`} />
      <div
        role="tabpanel"
        id={`${base}-panel`}
        aria-labelledby={`${base}-tab-${value}`}
        className="ta-tabs__panel"
        tabIndex={0}
      >
        <div key={value} className="ta-tabs__content">
          {current?.content}
        </div>
      </div>
    </div>
  );
}
