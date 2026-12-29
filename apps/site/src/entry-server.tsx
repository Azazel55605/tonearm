import { StrictMode } from "react";
import { renderToString } from "react-dom/server";
import { StaticRouter } from "react-router";
import { App } from "./App";
import type { Release } from "./releases";
import { ReleaseSnapshot } from "./sections/GetIt";

export { pages } from "./pages";

/** The HTML of one page, as the browser will hydrate it. */
export function render(url: string, release: Release | null = null): string {
  return renderToString(
    <StrictMode>
      <StaticRouter location={url}>
        <ReleaseSnapshot value={release}>
          <App />
        </ReleaseSnapshot>
      </StaticRouter>
    </StrictMode>,
  );
}
