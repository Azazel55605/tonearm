import { resolve } from "node:path";
import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import { pdfAssets } from "./pdfAssets.ts";

// Set by `tauri android dev` / `tauri ios dev` so devices on the network can reach the dev server.
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react(), pdfAssets()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    ...(host ? { hmr: { protocol: "ws", host, port: 1421 } } : {}),
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    outDir: "dist",
    target: "es2022",
    // TV boots directly into its own document in the main window.
    rolldownOptions: {
      // Keep PDF.js independently cacheable when the booklet controls change.
      // Both the reader adapter and the legacy runtime stay off the startup path.
      output: {
        codeSplitting: {
          groups: [
            { name: "pdfjs-runtime", test: /[\\/]pdfjs-dist[\\/]legacy[\\/]build[\\/]pdf\.mjs$/ },
          ],
        },
      },
      input: {
        main: resolve(import.meta.dirname, "index.html"),
        tv: resolve(import.meta.dirname, "tv.html"),
        mini: resolve(import.meta.dirname, "mini.html"),
        visualizer: resolve(import.meta.dirname, "visualizer.html"),
      },
    },
  },
  test: { environment: "jsdom", include: ["src/**/*.test.{ts,tsx}"] },
});
