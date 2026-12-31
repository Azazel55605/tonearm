import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

const server = process.env.TONEARM_SERVER ?? "http://localhost:8350";

export default defineConfig({
  plugins: [
    react(),
    {
      name: "tonearm-player-routes",
      configureServer(server) {
        server.middlewares.use((req, _res, next) => {
          if (/^\/player(?:[/?]|$)/.test(req.url ?? "")) req.url = "/player.html";
          next();
        });
      },
    },
  ],
  build: {
    outDir: "dist",
    rollupOptions: { input: { admin: "index.html", player: "player.html" } },
  },
  // In development, forward API calls to a locally running tonearm-server.
  server: {
    proxy: {
      "/api": { target: server, ws: true },
      "/healthz": server,
      "/kiosk-media": server,
    },
  },
  test: { environment: "jsdom", include: ["src/**/*.test.{ts,tsx}"] },
});
