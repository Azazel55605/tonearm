import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@tonearm/design/styles.css";
import "./app.css";
import { App } from "./App";

// Restore the "reduce transparency" choice made on the Diagnostics screen.
if (localStorage.getItem("tonearm.transparency") === "reduced") {
  document.documentElement.dataset.transparency = "reduced";
}

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
