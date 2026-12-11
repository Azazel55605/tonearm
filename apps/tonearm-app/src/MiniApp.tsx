import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  PlayerFlyout,
  generatedCover,
  useArtPalette,
  useDocumentArtPalette,
} from "@tonearm/design";
import { listenMiniState, sendMiniAction, windows, type MiniState } from "./miniBridge";

const PINNED = "tonearm.mini.pinned";

/** How the native side shows this window: above the tray, pinned to a screen corner, or as a plain window. */
export type Placement = "tray" | "layer" | "window";

export function readPlacement(search: string): { placement: Placement; blur: boolean } {
  const q = new URLSearchParams(search);
  const p = q.get("placement");
  return {
    placement: p === "tray" || p === "layer" ? p : "window",
    blur: q.get("backdrop") === "blur",
  };
}

const empty: MiniState = {
  track: null,
  playing: false,
  positionMs: 0,
  signalPath: { stages: [] },
  outputName: "…",
  next: null,
  shuffle: false,
  repeat: "off",
};

function savedPin(): boolean {
  try {
    return localStorage.getItem(PINNED) === "true";
  } catch {
    return false;
  }
}

/** The mini player window's page. State comes from the main window; actions go back to it. */
export function MiniApp({ placement }: { placement: Placement }) {
  const [s, setS] = useState<MiniState>(empty);
  const [pinned, setPinned] = useState(savedPin);
  useEffect(() => listenMiniState(setS), []);
  useEffect(() => {
    void windows.pinMini(pinned);
  }, [pinned]);
  const t = s.track;
  const palette = useArtPalette(
    t?.artUrl,
    undefined,
    t ? generatedCover(`${t.artist} — ${t.album}`) : undefined,
  );
  useDocumentArtPalette(palette);

  // The window is as tall as the panel.
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const report = () => void windows.sizeMini(el.getBoundingClientRect().height);
    report();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(report);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const pin = (on: boolean) => {
    setPinned(on);
    try {
      localStorage.setItem(PINNED, String(on));
    } catch {
      // Remembered for this session only.
    }
  };
  return (
    <div ref={box} className="mini">
      <PlayerFlyout
        track={t}
        playing={s.playing}
        position={s.positionMs / 1000}
        onSeek={(sec) => sendMiniAction({ type: "seek", sec })}
        onPlayPause={() => sendMiniAction({ type: "playPause" })}
        onPrevious={() => sendMiniAction({ type: "previous" })}
        onNext={() => sendMiniAction({ type: "next" })}
        shuffle={s.shuffle}
        onShuffle={() => sendMiniAction({ type: "shuffle" })}
        repeat={s.repeat}
        onRepeat={() => sendMiniAction({ type: "repeat" })}
        signalPath={s.signalPath}
        onOpenSignalPath={() => sendMiniAction({ type: "openSignalPath" })}
        outputName={s.outputName}
        onOpenOutput={() => sendMiniAction({ type: "openOutput" })}
        next={s.next}
        pinned={pinned}
        onPin={pin}
        onClose={() => void windows.hideMini()}
        onOpenApp={() => void windows.showMain()}
        dragRegion={placement === "window"}
      />
    </div>
  );
}
