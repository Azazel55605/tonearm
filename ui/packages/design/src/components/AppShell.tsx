import type { ReactNode } from "react";

export interface AppShellProps {
  sidebar: ReactNode;
  children: ReactNode;
  /** Desktop player bar, spanning the full width under sidebar and content. */
  player?: ReactNode;
  /** No padding around the content, for a pane that is itself the surface. */
  flush?: boolean;
}

/**
 * Desktop and server layout: floating glass sidebar, scrolling content and an
 * optional player bar. Mobile apps use their own stacked layout with TabBar.
 */
export function AppShell({ sidebar, children, player, flush = false }: AppShellProps) {
  return (
    <div className="ta-shell" data-has-player={player ? "" : undefined}>
      <a className="ta-skip-link" href="#ta-main">
        Skip to content
      </a>
      {sidebar}
      <main
        id="ta-main"
        className="ta-shell__main"
        data-flush={flush ? "" : undefined}
        tabIndex={-1}
      >
        {children}
      </main>
      {player && <div className="ta-shell__player">{player}</div>}
    </div>
  );
}
