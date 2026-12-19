import { StrictMode } from "react";
import { hydrateRoot } from "react-dom/client";
import { BrowserRouter } from "react-router";
import "@tonearm/design/styles.css";
import "./site.css";
import { App } from "./App";

const root = document.getElementById("root");
if (!root) throw new Error("Missing #root");
hydrateRoot(
  root,
  <StrictMode>
    <BrowserRouter>
      <App />
    </BrowserRouter>
  </StrictMode>,
);
