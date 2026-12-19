# Website privacy page — design

Date: 2026-12-19. Builds on `2026-12-19-website-design.md`.

## Goal

Add a short privacy page at `/privacy`, reached from the footer, as a real sub-page served by a
router. Tonearm collects no data and sells nothing, so the text stays short and plain.

## Decisions

- **Router:** `react-router` 8.x (declarative mode). `BrowserRouter` in the browser,
  `StaticRouter` when pre-rendering. Both are exported from `react-router`.
- **Pages:** `/` (the existing long page), `/privacy`, and a small "Page not found" page for any
  other path.
- **Contact:** the privacy page points to GitHub issues and says they are public. It names no
  person and holds no personal contact details (public repository).
- **Language:** English, like the rest of the site.

## Structure

- `src/App.tsx`: the routes. A layout route renders the page and the shared footer.
- `src/Layout.tsx`: `<Outlet />` plus the footer; scrolls to the top (or to the hash target) after
  a push or replace navigation, and leaves back/forward to the browser. Updates `document.title` and
  the description meta from `src/pages.ts` on navigation.
- `src/pages.ts`: every page the build writes: path, output file, title, description.
- `src/pages/Home.tsx`: the existing long page (backdrop, demo player, sections). The demo player
  only runs on this page.
- `src/pages/Privacy.tsx`, `src/pages/NotFound.tsx`: plain text pages with a static backdrop and a
  link back home.
- Footer: adds a **Privacy** link (router link).

## Build and hosting

- `entry-server.tsx` exports `render(url)` (wraps the app in `StaticRouter`) and `pages`.
- `scripts/prerender.ts` renders each entry of `pages` into the client `index.html` template, sets
  its `<title>` and description, and writes `dist/index.html`, `dist/privacy.html` and
  `dist/404.html`.
- Cloudflare's default `html_handling` (`auto-trailing-slash`) serves `privacy.html` at `/privacy`
  with a 200. `wrangler.jsonc` sets `assets.not_found_handling: "404-page"` so unknown paths get
  `404.html`.

## Privacy text

Sections, each a short paragraph: **In short** (no data collected, no accounts with us, no
telemetry, analytics or ads, nothing sold) · **This website** (static, no cookies, no tracking,
nothing loaded from other sites, fonts served with the page; hosted by Cloudflare, which processes
technical data such as IP addresses and request details to deliver and protect it, with a link to
Cloudflare's privacy policy) · **The apps and the server** (run on your own devices; library, play
history, settings and accounts stay on your server; they connect only to your server, devices on
your network you play to, and streaming services and radio you choose to use, such as Tidal, YouTube
Music and TuneIn, and the servers their music and stations play from, whose own policies apply) · **GitHub** (GitHub's privacy statement applies there)
· **Questions** (open a GitHub issue; issues are public). A "Last updated" date sits under the
title.

The app claims were checked against the code: no telemetry or crash reporting; outbound
connections are the server, casting targets and the opt-in streaming providers; MusicBrainz IDs are
only read from tags.

## Tests

- Every page in `pages` pre-renders with exactly one `h1`.
- No page loads resources from other sites (`src`, `link[href]`); page links (`a[href]`) are
  same-site paths, hashes or `https://` URLs.
- The footer links to `/privacy`; an unknown path renders "Page not found".
- Browser check (controller): direct load of `/` and `/privacy`, moving between pages, back and
  forward, scroll position, 320–1440 px, no hydration errors.

## Out of scope

A legal review of the text (the owner may want one before launch), a German translation, an
imprint page.
