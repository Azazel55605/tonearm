import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { initializeMaterials, installAppInteractions } from "@tonearm/design";
import "@tonearm/design/styles.css";
import "./app.css";
import "./immersive.css";
import { App } from "./App";

const removeInteractions = installAppInteractions();
if (import.meta.hot) import.meta.hot.dispose(removeInteractions);
initializeMaterials();

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
