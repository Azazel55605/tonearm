# Website privacy page Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add routing to the pre-rendered website and a short privacy page at `/privacy`.

**Architecture:** `react-router` 8 in declarative mode: `BrowserRouter` + `hydrateRoot` in the
browser, `StaticRouter` + `renderToString` per page at build time. `src/pages.ts` lists every page
the build writes; `scripts/prerender.ts` writes one HTML file per page.

**Tech Stack:** React 19, react-router 8.5, Vite 8, Vitest, pnpm workspace, Cloudflare static
assets.

## Global Constraints

- Spec: `docs/superpowers/specs/2026-12-19-website-privacy-design.md`.
- Work in `apps/site` only (plus `docs/site.md`). Do not edit `ui/packages/design`.
- All colours, sizes and motion come from tokens (`var(--ta-…)`); no raw hex. Site classes use the
  `site-` prefix and live outside cascade layers.
- `apps/site/src/site.css` ends with a `@media (max-width: 479px)` block marked "Keep this block
  last". New CSS goes above it.
- Base CSS grids carry `grid-template-columns: minmax(0, 1fr)` so nothing scrolls sideways at 320px.
- Copy: plain, sentence case. Public repository: no personal names, emails or addresses anywhere.
- No page loads resources from other sites; links to other sites must be `https://`.
- Checks before every commit: `pnpm exec prettier --check apps/site docs/site.md && pnpm exec eslint apps/site && pnpm --filter @tonearm/site typecheck && pnpm --filter @tonearm/site test && pnpm --filter @tonearm/site build`.
- Conventional commits; every commit message ends with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

---

### Task 1: Router, pages and multi-page pre-render

**Files:**
- Modify: `apps/site/package.json` (add `react-router`)
- Create: `apps/site/src/pages.ts`, `apps/site/src/App.tsx`, `apps/site/src/Layout.tsx`,
  `apps/site/src/pages/Home.tsx`, `apps/site/src/pages/NotFound.tsx`
- Delete: `apps/site/src/Site.tsx` (its content moves to `pages/Home.tsx`)
- Modify: `apps/site/src/entry-client.tsx`, `apps/site/src/entry-server.tsx`,
  `apps/site/scripts/prerender.ts`, `apps/site/src/sections/Footer.tsx`,
  `apps/site/wrangler.jsonc`, `apps/site/vite.config.ts`, `apps/site/src/site.css`
- Test: `apps/site/src/test/page.test.tsx`, `apps/site/src/test/sections.test.tsx`

**Interfaces:**
- Produces: `pages: PageMeta[]` and `metaFor(pathname)` in `src/pages.ts`;
  `render(url: string): string` and `pages` exported from `src/entry-server.tsx`;
  `type DemoPlayer` exported from `src/pages/Home.tsx`; CSS classes `site-page`, `site-back`,
  `site-prose`. Task 2 adds the `/privacy` route and page.

- [ ] **Step 1: Add the dependency**

Run from the repo root: `pnpm --filter @tonearm/site add react-router@^8.5.5`. Check
`apps/site/package.json` lists `"react-router": "^8.5.5"` under `dependencies` and the lockfile
changed.

- [ ] **Step 2: Write the failing tests**

Replace `apps/site/src/test/page.test.tsx` with:

```tsx
import { describe, expect, it } from "vitest";
import { pages, render } from "../entry-server";

const parse = (url: string) =>
  new DOMParser().parseFromString(`<body>${render(url)}</body>`, "text/html");
const home = parse("/");

describe("every pre-rendered page", () => {
  for (const meta of pages) {
    const page = parse(meta.path);

    it(`${meta.path} has one h1 and the footer`, () => {
      expect(page.querySelectorAll("h1")).toHaveLength(1);
      expect(page.querySelector('.site-footer a[href="/privacy"]')).toBeTruthy();
    });

    it(`${meta.path} names every button`, () => {
      for (const button of page.querySelectorAll("button")) {
        const name = button.getAttribute("aria-label") ?? button.textContent?.trim();
        expect(name, button.outerHTML.slice(0, 120)).toBeTruthy();
      }
    });

    it(`${meta.path} loads nothing from other sites`, () => {
      // A single "/" is a same-site path; "//host" is another site, so it must not pass.
      const sameSite = /^(data:|#|\/(?!\/)|\.\/)/;
      expect("//cdn.example/x.js").not.toMatch(sameSite);
      expect("https://cdn.example/x.js").not.toMatch(sameSite);
      for (const el of page.querySelectorAll("[src], link[href]")) {
        const url = el.getAttribute("src") ?? el.getAttribute("href") ?? "";
        expect(url, el.outerHTML.slice(0, 120)).toMatch(sameSite);
      }
      for (const a of page.querySelectorAll("a[href]")) {
        const url = a.getAttribute("href") ?? "";
        expect(url, a.outerHTML.slice(0, 120)).toMatch(/^(#|\/(?!\/)|https:\/\/)/);
      }
    });
  }
});

describe("the home page", () => {
  it("has the sections in order", () => {
    expect([...home.querySelectorAll(".site-section__intro h2")].map((h) => h.textContent)).toEqual(
      [
        "Bit-perfect, and it shows",
        "Your library, everywhere",
        "Play to anything",
        "How it fits together",
        "Get Tonearm",
      ],
    );
  });

  it("links the main action to the getting started section", () => {
    const actions = home.querySelectorAll('a[data-variant="primary"]');
    expect(actions).toHaveLength(1);
    expect(actions[0]?.getAttribute("href")).toBe("#get-it");
    expect(home.querySelector("section#get-it")).toBeTruthy();
  });
});

describe("routing", () => {
  it("renders a not-found page for unknown paths", () => {
    const page = parse("/nope");
    expect(page.querySelector("h1")?.textContent).toBe("Page not found");
    expect(page.querySelector('main a[href="/"]')).toBeTruthy();
  });

  it("lists a file and head text for every page", () => {
    for (const meta of pages) {
      expect(meta.file).toMatch(/\.html$/);
      expect(meta.title).toContain("Tonearm");
      expect(meta.description.length).toBeGreaterThan(20);
    }
  });
});
```

In `apps/site/src/test/sections.test.tsx`:
- change `import type { DemoPlayer } from "../Site";` to `import type { DemoPlayer } from "../pages/Home";`
- add `import { MemoryRouter } from "react-router";`
- in the Footer test, render `<MemoryRouter><Footer /></MemoryRouter>` and add
  `expect(screen.getByRole("link", { name: "Privacy" }).getAttribute("href")).toBe("/privacy");`

Run: `pnpm --filter @tonearm/site test`. Expected: FAIL (`pages` is not exported from
`entry-server`, `../pages/Home` does not exist).

- [ ] **Step 3: Write `src/pages.ts`**

```ts
/** A page the build writes to its own HTML file. */
export interface PageMeta {
  path: string;
  file: string;
  title: string;
  description: string;
}

const notFound: PageMeta = {
  path: "/404",
  file: "404.html",
  title: "Page not found — Tonearm",
  description: "This page doesn't exist. Tonearm is a bit-perfect music player for your own library.",
};

export const pages: PageMeta[] = [
  {
    path: "/",
    file: "index.html",
    title: "Tonearm — a bit-perfect music player for your own library",
    description:
      "Tonearm plays your music exactly as it was recorded, on desktop, phone and network speakers, from your own server.",
  },
  notFound,
];

/** Head text for a path; unknown paths get the not-found page's. */
export const metaFor = (pathname: string): PageMeta =>
  pages.find((p) => p.path === pathname) ?? notFound;
```

- [ ] **Step 4: Move the long page to `src/pages/Home.tsx`**

`git mv apps/site/src/Site.tsx apps/site/src/pages/Home.tsx`, then make it:

```tsx
import { AmbientBackdrop } from "@tonearm/design";
import { useDemoPlayer } from "@tonearm/design/demo";
import { Opening } from "../sections/Opening";
import { BitPerfect } from "../sections/BitPerfect";
import { Apps } from "../sections/Apps";
import { Receivers } from "../sections/Receivers";
import { HowItFits } from "../sections/HowItFits";
import { GetIt } from "../sections/GetIt";

export type DemoPlayer = ReturnType<typeof useDemoPlayer>;

/** The long page. One simulated player drives every live component on it. */
export function Home() {
  const player = useDemoPlayer();
  return (
    <>
      <AmbientBackdrop src={player.track.artUrl} />
      <main className="site">
        <Opening player={player} />
        <BitPerfect />
        <Apps player={player} />
        <Receivers />
        <HowItFits />
        <GetIt />
      </main>
    </>
  );
}
```

Fix every other import of `../Site` / `./Site` (`grep -rn "Site\"" apps/site/src`) to point at
`pages/Home`.

- [ ] **Step 5: Write `src/pages/NotFound.tsx`**

```tsx
import { AmbientBackdrop } from "@tonearm/design";
import { Link } from "react-router";

export function NotFound() {
  return (
    <>
      <AmbientBackdrop />
      <main className="site site-page">
        <article className="site-prose">
          <h1 className="ta-display">Page not found</h1>
          <p className="ta-secondary">
            This page doesn't exist. <Link to="/">Go to the Tonearm home page</Link>.
          </p>
        </article>
      </main>
    </>
  );
}
```

- [ ] **Step 6: Write `src/Layout.tsx` and `src/App.tsx`**

`src/Layout.tsx`:

```tsx
import { useEffect } from "react";
import { Outlet, useLocation, useNavigationType } from "react-router";
import { Footer } from "./sections/Footer";
import { metaFor } from "./pages";

/** Shared frame for every page: the page itself, then the footer. */
export function Layout() {
  const { pathname, hash } = useLocation();
  const navigation = useNavigationType();

  // Links and redirects start at the top (or at their #target); back and forward keep the
  // browser's own scroll restoration.
  useEffect(() => {
    if (navigation === "POP") return;
    const target = hash ? document.getElementById(decodeURIComponent(hash.slice(1))) : null;
    if (target) target.scrollIntoView();
    else window.scrollTo(0, 0);
  }, [pathname, hash, navigation]);

  useEffect(() => {
    const meta = metaFor(pathname);
    document.title = meta.title;
    document.querySelector('meta[name="description"]')?.setAttribute("content", meta.description);
  }, [pathname]);

  return (
    <>
      <Outlet />
      <Footer />
    </>
  );
}
```

`src/App.tsx`:

```tsx
import { Route, Routes } from "react-router";
import { Layout } from "./Layout";
import { Home } from "./pages/Home";
import { NotFound } from "./pages/NotFound";

export function App() {
  return (
    <Routes>
      <Route element={<Layout />}>
        <Route index element={<Home />} />
        <Route path="*" element={<NotFound />} />
      </Route>
    </Routes>
  );
}
```

- [ ] **Step 7: Update the entries**

`src/entry-client.tsx`:

```tsx
import { StrictMode } from "react";
import { hydrateRoot } from "react-dom/client";
import { BrowserRouter } from "react-router";
import "@tonearm/design/styles.css";
import "./site.css";
import { App } from "./App";

const root = document.getElementById("root");
if (!root) throw new Error("Missing #root");
hydrateRoot(
  root,
  <StrictMode>
    <BrowserRouter>
      <App />
    </BrowserRouter>
  </StrictMode>,
);
```

`src/entry-server.tsx`:

```tsx
import { StrictMode } from "react";
import { renderToString } from "react-dom/server";
import { StaticRouter } from "react-router";
import { App } from "./App";

export { pages } from "./pages";

/** The HTML of one page, as the browser will hydrate it. */
export function render(url: string): string {
  return renderToString(
    <StrictMode>
      <StaticRouter location={url}>
        <App />
      </StaticRouter>
    </StrictMode>,
  );
}
```

- [ ] **Step 8: Footer link**

In `src/sections/Footer.tsx` add `import { Link } from "react-router";` and put
`<Link to="/privacy">Privacy</Link>` as the first item of the `nav`.

- [ ] **Step 9: Pre-render every page**

Replace `apps/site/scripts/prerender.ts` with:

```ts
// Writes each server-rendered page into a copy of the client build's index.html, so every page
// works without JavaScript. Cloudflare serves privacy.html at /privacy and 404.html for unknown paths.
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

interface PageMeta {
  path: string;
  file: string;
  title: string;
  description: string;
}

const root = join(import.meta.dirname, "..");
const dist = join(root, "dist");
const server = join(root, "dist-ssr", "entry-server.js");
const { render, pages } = (await import(pathToFileURL(server).href)) as {
  render: (url: string) => string;
  pages: PageMeta[];
};

const escape = (text: string) =>
  text.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");

const template = readFileSync(join(dist, "index.html"), "utf8");
const title = /<title>[^<]*<\/title>/;
const description = /(<meta\s+name="description"\s+content=")[^"]*(")/;
for (const [marker, found] of [
  ["<!--app-->", template.includes("<!--app-->")],
  ["<title>", title.test(template)],
  ['meta name="description"', description.test(template)],
] as const) {
  if (!found) throw new Error(`dist/index.html has no ${marker}`);
}

for (const page of pages) {
  const html = template
    .replace(title, () => `<title>${escape(page.title)}</title>`)
    .replace(description, (_, start: string, end: string) => start + escape(page.description) + end)
    .replace("<!--app-->", () => render(page.path));
  writeFileSync(join(dist, page.file), html);
  console.log(`Pre-rendered dist/${page.file}`);
}
rmSync(join(root, "dist-ssr"), { recursive: true, force: true });
```

- [ ] **Step 10: Hosting and preview config**

`apps/site/wrangler.jsonc`: add `"not_found_handling": "404-page"` inside `assets` (keep the
comment, update it to say unknown paths get `404.html`).

`apps/site/vite.config.ts`: add `appType: "mpa"` with the comment
`// Several pre-rendered pages: preview serves privacy.html at /privacy instead of falling back to index.html.`

- [ ] **Step 11: CSS for text pages**

Add above the "Keep this block last" block in `src/site.css`:

```css
/* Text pages (privacy, not found). */
.site-page {
  padding-block-start: var(--ta-space-8);
}
.site-back {
  display: inline-flex;
  align-items: center;
  gap: var(--ta-space-2);
  color: var(--ta-color-text-secondary);
}
.site-prose {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: var(--ta-space-4);
  max-inline-size: 40rem;
}
.site-prose h2 {
  margin-block-start: var(--ta-space-6);
}
.site-prose ul {
  display: grid;
  gap: var(--ta-space-2);
  margin: 0;
  padding-inline-start: var(--ta-space-5);
}
```

- [ ] **Step 12: Run the checks**

Run the Global Constraints check chain. Expected: all pass; the build prints
`Pre-rendered dist/index.html` and `Pre-rendered dist/404.html`; `ls apps/site/dist` shows both
files and no `dist-ssr`.

- [ ] **Step 13: Commit**

```bash
git add apps/site pnpm-lock.yaml
git commit -m "feat(site): route between pages and pre-render each one" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2: The privacy page

**Files:**
- Create: `apps/site/src/pages/Privacy.tsx`
- Modify: `apps/site/src/pages.ts`, `apps/site/src/App.tsx`, `docs/site.md`
- Test: `apps/site/src/test/page.test.tsx`

**Interfaces:**
- Consumes: `pages`, `PageMeta`, `Layout`, CSS classes `site-page`, `site-back`, `site-prose`,
  `repo` from `src/links.ts`.

- [ ] **Step 1: Write the failing test**

Add to `apps/site/src/test/page.test.tsx`:

```tsx
describe("the privacy page", () => {
  const page = parse("/privacy");

  it("is pre-rendered to its own file", () => {
    expect(pages.find((p) => p.path === "/privacy")?.file).toBe("privacy.html");
  });

  it("says what is and isn't collected, and where to ask", () => {
    expect(page.querySelector("h1")?.textContent).toBe("Privacy");
    expect([...page.querySelectorAll("h2")].map((h) => h.textContent)).toEqual([
      "In short",
      "This website",
      "The apps and the server",
      "GitHub",
      "Questions",
    ]);
    expect(page.body.textContent).toContain("Cloudflare");
    expect(page.querySelector('a[href="https://github.com/Azazel55605/tonearm/issues"]')).toBeTruthy();
    expect(page.querySelector('main a[href="/"]')).toBeTruthy();
  });
});
```

Run: `pnpm --filter @tonearm/site test`. Expected: FAIL (no `/privacy` page; `/privacy` renders
"Page not found").

- [ ] **Step 2: Write `src/pages/Privacy.tsx`**

```tsx
import { AmbientBackdrop } from "@tonearm/design";
import { ArrowLeft } from "lucide-react";
import { Link } from "react-router";
import { repo } from "../links";

const updated = "19 December 2026";

export function Privacy() {
  return (
    <>
      <AmbientBackdrop />
      <main className="site site-page">
        <Link className="site-back" to="/">
          <ArrowLeft aria-hidden="true" size={16} />
          Tonearm
        </Link>
        <article className="site-prose">
          <h1 className="ta-display">Privacy</h1>
          <p className="ta-tertiary">Last updated {updated}</p>

          <h2 className="ta-headline">In short</h2>
          <p>
            Tonearm doesn't collect your data. There are no accounts with us, no telemetry, no
            analytics and no ads, and nothing is sold.
          </p>

          <h2 className="ta-headline">This website</h2>
          <p>
            This is a static page. It sets no cookies, tracks no one and loads nothing from other
            sites; even its fonts are served with the page.
          </p>
          <p>
            The site is hosted by Cloudflare. To deliver and protect it, Cloudflare processes
            technical data such as your IP address and details of each request. See{" "}
            <a href="https://www.cloudflare.com/privacypolicy/">Cloudflare's privacy policy</a>.
          </p>

          <h2 className="ta-headline">The apps and the server</h2>
          <p>
            Tonearm runs on your own devices. Your library, play history, settings and accounts stay
            on your server, not with us. The apps and the server connect only to:
          </p>
          <ul>
            <li>your Tonearm server,</li>
            <li>speakers and players on your network that you play to,</li>
            <li>
              streaming services you choose to sign in to, such as Tidal, YouTube Music and TuneIn.
              Their own privacy policies apply to what you do there.
            </li>
          </ul>

          <h2 className="ta-headline">GitHub</h2>
          <p>
            The source code and documentation are on GitHub. When you follow a link there,{" "}
            <a href="https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement">
              GitHub's privacy statement
            </a>{" "}
            applies.
          </p>

          <h2 className="ta-headline">Questions</h2>
          <p>
            Ask by <a href={`${repo}/issues`}>opening an issue on GitHub</a>. Issues are public, so
            please don't include personal details.
          </p>
        </article>
      </main>
    </>
  );
}
```

- [ ] **Step 3: Register the page**

In `src/pages.ts`, add between the home entry and `notFound`:

```ts
  {
    path: "/privacy",
    file: "privacy.html",
    title: "Privacy — Tonearm",
    description:
      "Tonearm collects no data. What this website and the apps do and don't do with your information.",
  },
```

In `src/App.tsx`, import `Privacy` from `./pages/Privacy` and add
`<Route path="privacy" element={<Privacy />} />` before the `*` route.

- [ ] **Step 4: Run the tests**

Run: `pnpm --filter @tonearm/site test`. Expected: PASS.

- [ ] **Step 5: Document the pages**

In `docs/site.md`, add a short "Pages" paragraph: the site has a router; each page is listed in
`apps/site/src/pages.ts` and pre-rendered to its own file (`index.html`, `privacy.html`,
`404.html`); Cloudflare serves `/privacy` from `privacy.html` and unknown paths from `404.html`
(`not_found_handling` in `wrangler.jsonc`); to add a page, add a route in `src/App.tsx` and an
entry in `src/pages.ts`. Keep it general.

- [ ] **Step 6: Run the checks and commit**

Run the Global Constraints check chain (the build must also print `Pre-rendered dist/privacy.html`).

```bash
git add apps/site docs/site.md
git commit -m "feat(site): add the privacy page" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```
