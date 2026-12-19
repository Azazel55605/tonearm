import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

// The page is pre-rendered after the build (scripts/prerender.ts) and hydrated in the browser.
export default defineConfig({
  plugins: [react()],
  base: "/",
  build: { outDir: "dist" },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
