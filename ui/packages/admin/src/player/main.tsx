import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { initializeMaterials } from "@tonearm/design";
import "@tonearm/design/styles.css";
import "./player.css";
import { createSessionStore } from "./session";
import { Entry } from "./ui/Entry";
import { Nav } from "./ui/nav";

// The signed-in player has its own entry point. Never start admin or claim a
// kiosk pairing here. The session and the queue it holds live as long as the tab.
const session = createSessionStore();
const nav = new Nav();
const host = document.getElementById("root");
if (!host) throw new Error("Missing player root.");
initializeMaterials();
const root = createRoot(host);
root.render(
  <StrictMode>
    <Entry session={session} nav={nav} />
  </StrictMode>,
);
void session.restore();
if (import.meta.hot)
  import.meta.hot.dispose(() => {
    session.dispose();
    nav.dispose();
    root.unmount();
  });
