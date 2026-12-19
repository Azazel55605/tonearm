import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

// The page is pre-rendered after the build (scripts/prerender.ts) and hydrated in the browser.
export default defineConfig(({ isPreview }) => ({
  plugins: [react()],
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
