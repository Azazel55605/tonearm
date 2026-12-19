import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import type { Connect } from "vite";
import { releasePath } from "./src/links.ts";
import { latestRelease } from "./src/releases.ts";

// Use the same endpoint locally as in the deployed Worker.
function downloads({ middlewares }: { middlewares: Connect.Server }) {
  middlewares.use(releasePath, async (_req, res) => {
    const response = await latestRelease();
    res.writeHead(response.status, Object.fromEntries(response.headers));
    res.end(await response.text());
  });
}

// The page is pre-rendered after the build (scripts/prerender.ts) and hydrated in the browser.
export default defineConfig(({ isPreview }) => ({
  plugins: [
    react(),
    { name: "tonearm-downloads", configureServer: downloads, configurePreviewServer: downloads },
  ],
  base: "/",
  // Preview only: with several pre-rendered pages it serves privacy.html at /privacy instead of
  // falling back to index.html. The dev server keeps its SPA fallback so every route renders.
  appType: isPreview ? "mpa" : "spa",
  build: { outDir: "dist" },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
  },
}));
