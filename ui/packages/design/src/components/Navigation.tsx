import { Children, isValidElement, type CSSProperties, type ReactNode } from "react";
import { cx } from "../util";
import { Glass } from "./Glass";

export function Sidebar({
  children,
  label,
  header,
  footer,
}: {
  children: ReactNode;
  label: string;
  header?: ReactNode;
  /** Pinned to the bottom, e.g. the signed-in account. */
  footer?: ReactNode;
}) {
  return (
    <Glass as="aside" level="thick" className="ta-sidebar">
      {header && <div className="ta-sidebar__header">{header}</div>}
      <nav aria-label={label}>
        <ul role="list" className="ta-nav-list">
          {children}
        </ul>
      </nav>
      {footer && <div className="ta-sidebar__footer">{footer}</div>}
    </Glass>
  );
}

export function NavSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <li className="ta-nav-section">
      <span className="ta-label">{title}</span>
      <ul role="list" className="ta-nav-list">
        {children}
      </ul>
    </li>
  );
}

export interface NavItemProps {
  icon: ReactNode;
  label: string;
  active?: boolean;
  onSelect?: () => void;
  /** Trailing count or status, e.g. number of items. */
  meta?: ReactNode;
}

export function NavItem({ icon, label, active = false, onSelect, meta }: NavItemProps) {
  return (
    <li>
      <button
        type="button"
        className="ta-nav-item"
        // Narrow windows show only the icon; the name stays as a tooltip.
        title={label}
        aria-current={active ? "page" : undefined}
        onClick={onSelect}
      >
        <span className="ta-nav-item__icon" aria-hidden="true">
          {icon}
        </span>
        <span className="ta-nav-item__label">{label}</span>
        {meta && <span className="ta-nav-item__meta ta-data">{meta}</span>}
      </button>
    </li>
  );
}

/** Mobile bottom navigation. Four or five destinations at most. */
export function TabBar({ children, label }: { children: ReactNode; label: string }) {
  const items = Children.toArray(children).filter(isValidElement<NavItemProps>);
  const selected = items.findIndex((item) => item.props.active);
  return (
    <Glass as="nav" level="thick" className="ta-tab-bar" aria-label={label}>
      <ul
        role="list"
        data-selected={selected >= 0 || undefined}
        style={
          {
            "--tab-width": `${100 / Math.max(1, items.length)}%`,
            "--tab-offset": `${selected * 100}%`,
          } as CSSProperties
        }
      >
        {children}
      </ul>
    </Glass>
  );
}

export function TabItem({ icon, label, active = false, onSelect }: Omit<NavItemProps, "meta">) {
  return (
    <li>
      <button
        type="button"
        className={cx("ta-tab-item")}
        aria-current={active ? "page" : undefined}
        onClick={onSelect}
      >
        <span aria-hidden="true">{icon}</span>
        <span>{label}</span>
      </button>
    </li>
  );
}
