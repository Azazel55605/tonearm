import { StrictMode } from "react";
import { hydrateRoot } from "react-dom/client";
import "@tonearm/design/styles.css";
import "./site.css";
import { Site } from "./Site";

const root = document.getElementById("root");
if (!root) throw new Error("Missing #root");
hydrateRoot(
  root,
  <StrictMode>
    <Site />
  </StrictMode>,
);
