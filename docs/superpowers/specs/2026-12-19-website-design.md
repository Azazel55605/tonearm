# Tonearm website — design

## Goal

A public, single-page website that explains Tonearm to listeners: what it does, why bit-perfect
playback matters, the apps and the server, how the parts fit together, and how to get it. It uses
the Tonearm design system, so it looks like the apps, and it deploys to Cloudflare Workers static
assets from this monorepo.

## Decisions

- **Audience:** listeners first. Technical depth stays short and links to GitHub.
- **Structure:** one long page. Sections can become pages later.
- **Visuals:** live design-system components rendered with demo data, not screenshots.
- **Repository:** this monorepo. The site imports `@tonearm/design` as a workspace package, so it
  never drifts from the apps and the design system doesn't need publishing first.
- **Build:** Vite + React, pre-rendered to static HTML at build time with `renderToString`, then
  hydrated in the browser so live components respond. No new framework.
- **Hosting:** Cloudflare Workers with static assets and no Worker script. The owner connects the
  repository in Cloudflare; this work doesn't touch any Cloudflare account.

## Package

- `apps/site`, package name `@tonearm/site`, private, depends on `@tonearm/design` through the
  workspace.
- Files:
  - `index.html` — the Vite entry with title, description and Open Graph tags.
  - `src/Site.tsx` — the page, made of one component per section.
  - `src/sections/*.tsx` — one file per section.
  - `src/demo.ts` — demo tracks, albums and a Signal Path built from the design package's
    existing demo data and generated covers.
  - `src/entry-client.tsx` — hydrates the pre-rendered page.
  - `src/entry-server.tsx` — exports `render()` returning the page's HTML.
  - `scripts/prerender.ts` — after `vite build` and the SSR build, writes the rendered HTML into
    `dist/index.html`.
  - `src/site.css` — layout for the page only, outside the cascade layers.
  - `wrangler.jsonc` — name, compatibility date, `assets.directory: "./dist"`.
- Scripts: `dev`, `build` (client build, SSR build, prerender), `typecheck`, `test`. The root
  `pnpm lint`, `typecheck`, `test` and `build` pick it up, so the existing CI covers it.

## Page

Top to bottom:

1. **Opening.** "Tonearm" and a one-line promise: a bit-perfect music player for your own library.
   A live Now playing card with demo data over the ambient art backdrop. Links: "Get Tonearm"
   (the one primary action, scrolls to Get it) and "View on GitHub".
2. **Bit-perfect, shown.** A live Signal Path with a bit-perfect path and one that converts, so
   the difference is visible. Copy: what reaches the DAC is exactly what is in the file, and
   Tonearm says so plainly when it isn't.
3. **Your library, everywhere.** The desktop app and the phone app, composed from real
   components: the album grid, the player bar, the mini player. Short notes on local files,
   streaming from your server, offline downloads and lyrics.
4. **Play to anything.** UPnP/DLNA renderers, Chromecast and Tonearm Connect players, shown with
   the receiver list and its availability colours.
5. **How it fits together.** A simple diagram — server, apps, engine, receivers — and one plain
   paragraph each on:
   - the server: a self-hosted Docker service that scans, organises and streams the library;
   - the engine: decodes and plays without altering the audio, and reports the Signal Path;
   - the apps: Linux, Windows and Android today, one design language;
   - casting: sending playback to receivers on the network;
   - the design system: the shared look across apps and this site.
   Ends with a link to the repository and `docs/PLAN.md` for the technical detail.
6. **Get it.**
   - Server: a short Docker Compose snippet for the image on `ghcr.io`, linking to the full
     example in the repository.
   - Apps: "Build from source" with a link to the repository. When GitHub Releases has app
     builds (published by `release-app.yml`), this becomes a downloads link.
7. **Footer.** MIT licence, GitHub, documentation.

## Rules

- Colours, sizes and motion only from tokens (`var(--ta-…)`); no raw hex.
- Status colours only on the Signal Path; receiver availability uses the `receiver` colours; the
  accent marks focus, selection and the one primary action.
- Text on glass uses pairs already in the token contrast check; any new pair is added to
  `contrast` in `tokens.json`.
- Copy in sentence case, plain words, verbs that say what happens.
- Every icon-only button has a label; status always has a text label.
- Light and dark themes follow the visitor's system setting. Reduced motion turns off ambient
  motion and transitions.
- Demo data only: no personal names, libraries, listening data or server addresses.
- No runtime network requests: fonts, covers and scripts ship in `dist/`. No analytics.

## Testing

- Vitest on the server render:
  - every section heading is in the HTML;
  - icon-only buttons have accessible names;
  - no `http(s)` URLs in `src` or `href` attributes other than links to the repository.
- `pnpm tokens:check` keeps covering contrast.
- Manual checks in Playwright at phone (390 px), tablet (820 px) and desktop (1440 px) widths, in
  light and dark, with reduced motion. The owner can test the page at any point with
  `pnpm --filter @tonearm/site dev`.

## Deployment (owner's step)

`docs/site.md` explains connecting the repository to a Worker in Cloudflare:

- Root directory `apps/site`. If the build can't resolve the pnpm workspace from there, use the
  repository root with build command `pnpm --filter @tonearm/site build` and deploy command
  `pnpm --filter @tonearm/site exec wrangler deploy`.
- Build watch paths: `apps/site/**`, `ui/packages/design/**`, `pnpm-lock.yaml`.
- Which setup works is confirmed on the first real deploy.

## Out of scope

- Separate docs pages, a blog, search, translations.
- Screenshots and device frames.
- Analytics, forms or anything else that needs a Worker script.
