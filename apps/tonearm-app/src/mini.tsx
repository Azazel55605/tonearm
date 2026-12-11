import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { initializeMaterials, installAppInteractions } from "@tonearm/design";
import "@tonearm/design/styles.css";
import "./mini.css";
import { MiniApp, readPlacement } from "./MiniApp";

const { placement, blur } = readPlacement(window.location.search);
// Without blur from the desktop the panel is drawn opaque (see mini.css).
document.documentElement.dataset.backdrop = blur ? "blur" : "none";
document.documentElement.dataset.placement = placement;
installAppInteractions();
initializeMaterials();

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");

createRoot(root).render(
  <StrictMode>
    <MiniApp placement={placement} />
  </StrictMode>,
);
