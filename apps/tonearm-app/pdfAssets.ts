import { readFileSync, readdirSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import type { Plugin } from "vite";

/**
 * The files PDF.js reads by name while drawing a booklet: fonts and character maps for PDFs that
 * don't embed their own, and decoders for scans in JPEG 2000 and JBIG2. The app never fetches
 * them from elsewhere, so they ship beside it under `pdf/`. The decoders are the plain script
 * versions, because the app's content policy doesn't allow WebAssembly.
 */
export function pdfAssets(): Plugin {
  const root = dirname(createRequire(import.meta.url).resolve("pdfjs-dist/package.json"));
  const wanted = (folder: string, name: string) =>
    folder !== "wasm" ||
    name.endsWith("_nowasm_fallback.js") ||
    /^LICENSE_(PDFJS_)?(JBIG2|OPENJPEG)$/.test(name);
  const files = new Map<string, string>(
    ["cmaps", "standard_fonts", "wasm"].flatMap((folder) =>
      readdirSync(join(root, folder))
        .filter((name) => wanted(folder, name))
        .map((name) => [`pdf/${folder}/${name}`, join(root, folder, name)] as const),
    ),
  );
  return {
    name: "tonearm-pdf-assets",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const file = files.get((req.url ?? "").split("?")[0]?.slice(1) ?? "");
        if (!file) return next();
        if (file.endsWith(".js")) res.setHeader("content-type", "text/javascript");
        res.end(readFileSync(file));
      });
    },
    generateBundle() {
      for (const [fileName, path] of files)
        this.emitFile({ type: "asset", fileName, source: readFileSync(path) });
    },
  };
}
