import type { ReactNode } from "react";

export interface EmptyStateProps {
  title: string;
  /** What the person can do next, in one or two sentences. */
  body: string;
  action?: ReactNode;
  icon?: ReactNode;
}

export function EmptyState({ title, body, action, icon }: EmptyStateProps) {
  return (
    <div className="ta-empty">
      {icon && (
        <span className="ta-empty__icon" aria-hidden="true">
          {icon}
        </span>
      )}
      <h2 className="ta-title">{title}</h2>
      <p className="ta-secondary">{body}</p>
      {action}
    </div>
  );
}
