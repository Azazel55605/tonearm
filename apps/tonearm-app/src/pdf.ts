/**
 * Draws PDF booklets. Loaded only when one is opened. Pages become pictures: scripts, forms,
 * links and attachments in the document are never run, shown or followed.
 */
import { AnnotationMode, GlobalWorkerOptions, getDocument } from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";

GlobalWorkerOptions.workerSrc = workerUrl;

export interface PdfBook {
  pages: number;
  /** A canvas with the page fitted into a box of CSS pixels, at the screen's sharpness. */
  draw: (
    page: number,
    box: { width: number; height: number },
    signal: AbortSignal,
  ) => Promise<HTMLCanvasElement>;
  close: () => void;
}

/** Beside the app; see pdfAssets.ts. */
const asset = (folder: string) => new URL(`pdf/${folder}/`, document.baseURI).href;

export async function openPdf(data: ArrayBuffer, maxPixels: number): Promise<PdfBook> {
  const task = getDocument({
    data: new Uint8Array(data),
    cMapUrl: asset("cmaps"),
    standardFontDataUrl: asset("standard_fonts"),
    wasmUrl: asset("wasm"),
    useWasm: false,
    // Reading them here works with the app's own address scheme in every web view.
    useWorkerFetch: false,
    enableXfa: false,
    maxImageSize: 48_000_000,
  });
  // Nobody is there to type a password. Without this the document would never finish opening.
  const locked = new Promise<never>((_, reject) => {
    task.onPassword = () => {
      reject(new Error("This PDF needs a password, so it can’t be shown here."));
    };
  });
  let book;
  try {
    book = await Promise.race([task.promise, locked]);
  } catch (e) {
    void task.destroy();
    throw e;
  }
  return {
    pages: book.numPages,
    draw: async (number, box, signal) => {
      const page = await book.getPage(number);
      signal.throwIfAborted();
      const full = page.getViewport({ scale: 1 });
      const fit =
        Math.min(box.width / full.width, box.height / full.height) * (window.devicePixelRatio || 1);
      const most = Math.sqrt(maxPixels / (full.width * full.height));
      // A minimum scale would defeat the pixel budget on very large scans.
      const scale = Math.min(fit, most, 8192 / Math.max(full.width, full.height));
      if (!Number.isFinite(scale) || scale <= 0) throw new Error("Invalid PDF page dimensions.");
      const viewport = page.getViewport({ scale });
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.floor(viewport.width));
      canvas.height = Math.max(1, Math.floor(viewport.height));
      const drawing = page.render({
        canvas,
        viewport,
        annotationMode: AnnotationMode.DISABLE,
      });
      const cancel = () => drawing.cancel();
      signal.addEventListener("abort", cancel);
      try {
        await drawing.promise;
      } finally {
        signal.removeEventListener("abort", cancel);
      }
      return canvas;
    },
    close: () => void task.destroy(),
  };
}
