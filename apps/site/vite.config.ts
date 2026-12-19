import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

// The page is pre-rendered after the build (scripts/prerender.ts) and hydrated in the browser.
export default defineConfig({
  plugins: [react()],
  base: "/",
  // Several pre-rendered pages: preview serves privacy.html at /privacy instead of falling back to index.html.
  appType: "mpa",
  build: { outDir: "dist" },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
