import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { initializeMaterials } from "@tonearm/design";
import "@tonearm/design/styles.css";
import "./app.css";
import { App } from "./App";

initializeMaterials();

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
