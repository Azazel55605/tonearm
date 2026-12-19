# Website

The website is `apps/site`: a few pages, pre-rendered to static HTML at build time and hydrated in the
browser. It uses `@tonearm/design`, so it changes with the apps.

## Develop

    pnpm --filter @tonearm/site dev       # live reload
    pnpm --filter @tonearm/site build     # writes apps/site/dist
    pnpm --filter @tonearm/site exec vite preview

## Pages

The site has a router. Each page is listed in `apps/site/src/pages.ts` and pre-rendered to its own
file (`index.html`, `privacy.html`, `404.html`). Cloudflare serves `/privacy` from `privacy.html`
and unknown paths from `404.html` (`not_found_handling` in `wrangler.jsonc`). To add a page, add a
route in `src/App.tsx` and an entry in `src/pages.ts`.

## Downloads

The home page requests `/api/releases/latest` from the same origin. The Worker
checks the public GitHub release for this repository and caches the version
and installer names for ten minutes. Before the first release or when the
release has no installers yet, it checks again after one minute. No GitHub token is required.
Downloads link directly to the release assets. The release PKGBUILD follows
the release tag and the Git PKGBUILD follows main.

Vite serves the same endpoint during development and preview. If GitHub is
unavailable, the page still links to GitHub Releases and source builds.

## Deploy on Cloudflare Workers

Deploy both the pre-rendered assets and the release Worker with
`apps/site/wrangler.jsonc`. `apps/site` has no
lockfile of its own and depends on `@tonearm/design` through `workspace:*`, so the build needs the
whole pnpm workspace. To publish it, the repository owner takes these steps in the Cloudflare
dashboard:

1. Create a Worker and connect this GitHub repository (Workers Builds).
2. Set the root directory to the repository root, the build command to
   `pnpm install --frozen-lockfile && pnpm --filter @tonearm/site build` and the deploy command to
   `npx wrangler deploy --config apps/site/wrangler.jsonc`.
3. Set build watch paths to `apps/site/*` and `ui/packages/design/*`, so changes elsewhere in the
   repository don't rebuild the site.

The privacy page says the site sets no cookies and loads nothing from other sites. Keep Cloudflare
features that inject scripts or set cookies (for example Web Analytics auto-injection, Bot Fight
Mode and challenge pages) turned off for this site, or update the privacy page if you turn one on.

### Alternative: root directory `apps/site`

If the build environment can install the workspace from a subdirectory, set the root directory to
`apps/site`, the build command to `pnpm build` and the deploy command to `npx wrangler deploy`.
The same watch paths apply.
