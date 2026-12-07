import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

// Builds the design-language gallery. The component library itself is
// consumed as source by the apps and needs no build step.
export default defineConfig({
  plugins: [react()],
  base: "./",
  build: { outDir: "dist" },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
