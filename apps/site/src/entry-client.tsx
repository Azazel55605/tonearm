import { StrictMode } from "react";
import { hydrateRoot } from "react-dom/client";
import { BrowserRouter } from "react-router";
import "@tonearm/design/styles.css";
import "./site.css";
import { App } from "./App";
import { ReleaseSnapshot } from "./sections/GetIt";

const root = document.getElementById("root");
if (!root) throw new Error("Missing #root");
hydrateRoot(
  root,
  <StrictMode>
    <BrowserRouter>
      <ReleaseSnapshot value={JSON.parse(root.dataset.release ?? "null")}>
        <App />
      </ReleaseSnapshot>
    </BrowserRouter>
  </StrictMode>,
);
