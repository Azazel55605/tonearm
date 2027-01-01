import type { ReactNode } from "react";

export interface AppShellProps {
  sidebar: ReactNode;
  children: ReactNode;
  /** Desktop player bar, spanning the full width under sidebar and content. */
  player?: ReactNode;
  /** No padding around the content, for a pane that is itself the surface. */
  flush?: boolean;
  /** Keep main mounted when an adaptive layout switches to a bottom dock. */
  compact?: { className: string; mainClassName: string; dock: ReactNode };
}

/**
 * Desktop and server layout: floating glass sidebar, scrolling content and an
 * optional player bar. Mobile apps use their own stacked layout with TabBar.
 */
export function AppShell({ sidebar, children, player, flush = false, compact }: AppShellProps) {
  return (
    <div className={compact?.className ?? "ta-shell"} data-has-player={player ? "" : undefined}>
      <a className="ta-skip-link" href="#ta-main">
        Skip to content
      </a>
      {sidebar}
      <main
        id="ta-main"
        className={compact?.mainClassName ?? "ta-shell__main"}
        data-flush={flush ? "" : undefined}
        tabIndex={-1}
      >
        {children}
      </main>
      {compact?.dock}
      {player && <div className="ta-shell__player">{player}</div>}
    </div>
  );
}
