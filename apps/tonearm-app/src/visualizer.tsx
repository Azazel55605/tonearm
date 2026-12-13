import { StrictMode, useEffect, useLayoutEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { Expand, Minimize, Pause, Play } from "lucide-react";
import {
  IconButton,
  Visualizer,
  imposeTheme,
  initializeMaterials,
  installAppInteractions,
  useArtPalette,
  useDocumentArtPalette,
} from "@tonearm/design";
import "@tonearm/design/styles.css";
import "./immersive.css";
import { engineVisualizer } from "./bridge";
import { idleMiniState, listenMiniState, sendMiniAction } from "./miniBridge";
import { useFullscreen } from "./ListeningRoom";

function DetachedVisualizer() {
  const [s, setState] = useState(idleMiniState);
  const [fullscreen, setFullscreen] = useState(false);
  useEffect(() => listenMiniState(setState), []);
  // The main window's theme, which can follow the cover.
  useLayoutEffect(() => imposeTheme(s.theme ?? null, { always: true }), [s.theme]);
  useDocumentArtPalette(useArtPalette(s.track?.artUrl));
  useFullscreen(fullscreen);
  useEffect(() => {
    const exit = (e: KeyboardEvent) => {
      if (e.key === "Escape") setFullscreen(false);
    };
    window.addEventListener("keydown", exit);
    return () => window.removeEventListener("keydown", exit);
  }, []);
  return (
    <main className="app-detached">
      <header>
        <div>
          <h1 className="ta-title">{s.track?.title ?? "Nothing playing"}</h1>
          {s.track && <p className="ta-secondary">{s.track.artist}</p>}
        </div>
        <IconButton
          label={s.playing ? "Pause" : "Play"}
          icon={s.playing ? <Pause size={18} /> : <Play size={18} />}
          disabled={!s.track}
          onClick={() => sendMiniAction({ type: "playPause" })}
        />
        <IconButton
          label={fullscreen ? "Exit fullscreen" : "Fullscreen"}
          icon={fullscreen ? <Minimize size={18} /> : <Expand size={18} />}
          onClick={() => setFullscreen(!fullscreen)}
        />
      </header>
      <Visualizer
        source={s.casting ? null : (engineVisualizer ?? null)}
        active={!!s.track}
        pickers="inline"
      />
    </main>
  );
}

installAppInteractions();
initializeMaterials();
const root = document.getElementById("root");
if (root)
  createRoot(root).render(
    <StrictMode>
      <DetachedVisualizer />
    </StrictMode>,
  );
