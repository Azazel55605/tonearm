import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { initializeMaterials, installAppInteractions } from "@tonearm/design";
import "@tonearm/design/styles.css";
import "./app.css";
import { App } from "./App";
import { captureInvitation, isListenPath } from "./guest/guestApi";
import { GuestPage } from "./guest/GuestPage";

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");

// A shared listening room's guest page. It's decided, and the invitation read from the link
// and removed from the address bar, before anything else runs: the admin app and its session
// check never start here.
if (location.pathname === "/kiosk" || location.pathname === "/kiosk/") {
  initializeMaterials();
  document.title = "Browser player · Tonearm";
  const page = createRoot(root);
  void import("./kiosk/Kiosk").then(({ Kiosk }) =>
    page.render(
      <StrictMode>
        <Kiosk />
      </StrictMode>,
    ),
  );
} else if (isListenPath(location.pathname)) {
  const invitation = captureInvitation();
  initializeMaterials();
  document.title = "Join the room · Tonearm";
  createRoot(root).render(
    <StrictMode>
      <GuestPage invitation={invitation} />
    </StrictMode>,
  );
} else {
  const removeInteractions = installAppInteractions();
  if (import.meta.hot) import.meta.hot.dispose(removeInteractions);
  initializeMaterials();

  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
