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

The build checks the latest public GitHub release and includes its uploaded
installers in the static home page. The build log reports the tag and file
count. The browser starts with the same list and checks `/api/releases/latest`
on this site for updates. A failed request, older cached tag or release
without installers leaves the built links in place.

Both the build and the Worker try GitHub's releases API first. If that
request fails, they check the public latest release redirect and read its
asset list on github.com. Only the expected repository, stable version tags
and known asset names are accepted. No GitHub token is required.

The Worker caches the release for ten minutes. Before the first release or
while installers are missing it checks again after one minute. Vite serves
the same endpoint during development and preview. If neither check finds a release, the
page still links to GitHub Releases and source builds. An uploaded `PKGBUILD`
sets the optional `arch` flag on the release response. The site links to that
asset separately from the installers. For v0.1.5 it links to the
[verified recipe](development.md#arch-linux) on `main`. The Git PKGBUILD
always follows `main`.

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
