# Website

The website is `apps/site`: one page, pre-rendered to static HTML at build time and hydrated in the
browser. It uses `@tonearm/design`, so it changes with the apps.

## Develop

    pnpm --filter @tonearm/site dev       # live reload
    pnpm --filter @tonearm/site build     # writes apps/site/dist
    pnpm --filter @tonearm/site exec vite preview

## Deploy on Cloudflare Workers

The site is static assets with no Worker script (`apps/site/wrangler.jsonc`). `apps/site` has no
lockfile of its own and depends on `@tonearm/design` through `workspace:*`, so the build needs the
whole pnpm workspace. To publish it, the repository owner takes these steps in the Cloudflare
dashboard:

1. Create a Worker and connect this GitHub repository (Workers Builds).
2. Set the root directory to the repository root, the build command to
   `pnpm install --frozen-lockfile && pnpm --filter @tonearm/site build` and the deploy command to
   `npx wrangler deploy --config apps/site/wrangler.jsonc`.
3. Set build watch paths to `apps/site/*` and `ui/packages/design/*`, so changes elsewhere in the
   repository don't rebuild the site.

### Alternative: root directory `apps/site`

If the build environment can install the workspace from a subdirectory, set the root directory to
`apps/site`, the build command to `pnpm build` and the deploy command to `npx wrangler deploy`.
The same watch paths apply.
