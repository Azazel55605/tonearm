import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { initializeMaterials, installAppInteractions, updateMaterials } from "@tonearm/design";
import "@tonearm/design/styles.css";
import "./remote.css";
import { installTvRemote } from "../tvRemote";

// The native shell selected this document before WebView startup. No wait
// for app_info, a document-start script, or the first remote key.
window.__tonearmTV = true;
const removeInteractions = installAppInteractions();
const removeRemote = installTvRemote();
if (import.meta.hot) {
  import.meta.hot.dispose(removeRemote);
  import.meta.hot.dispose(removeInteractions);
}
initializeMaterials({ simpleDefaults: true });
// The cover glow is the TV's centrepiece, so it starts on (Subtle) once; after that the
// choice in Settings stands.
try {
  if (!localStorage.getItem("tonearm.tv.glow")) {
    localStorage.setItem("tonearm.tv.glow", "1");
    updateMaterials({ glow: "subtle" });
  }
} catch {
  // Without storage the setting simply stays as it is.
}

async function start() {
  // In a desktop browser during development, stand in for the native side.
  // The bridge reads whether Tauri is present when it loads, so install first.
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    const { installTvDemo } = await import("./demo");
    installTvDemo();
  }
  const { TvApp } = await import("./TvApp");
  const root = document.getElementById("root");
  if (!root) throw new Error("missing #root element");
  createRoot(root).render(
    <StrictMode>
      <TvApp />
    </StrictMode>,
  );
}

void start();
