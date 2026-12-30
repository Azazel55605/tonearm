import { useEffect, useRef, useState } from "react";
import { Button } from "@tonearm/design";
import {
  ambient,
  errorText,
  type AmbientCatalogue,
  type AmbientMix,
  type AmbientOverlay,
} from "./bridge";
import { sameMix } from "./ambientMix";
import { Amount } from "./AmbientControls";
import { SceneGroup } from "./AmbientScene";
import { scenes } from "./scenes";

/** Music keeps the applied recipe until Update, even while the draft changes. */
export function MusicOverlay({
  catalogue,
  mix,
  casting,
  waiting,
  onLoad,
}: {
  catalogue: AmbientCatalogue;
  mix: AmbientMix | null;
  casting: boolean;
  waiting: boolean;
  onLoad: (active: AmbientMix) => void;
}) {
  const [overlay, setOverlay] = useState<AmbientOverlay | null>(null);
  const [error, setError] = useState<string | null>(null);
  const confirmed = useRef<AmbientOverlay | null>(null);
  const next = useRef<AmbientOverlay | null>(null);
  const sending = useRef(false);
  useEffect(() => {
    let active = true;
    const read = () =>
      void ambient.overlay().then(
        (current) => {
          // A change being sent here answers with the newer state.
          if (!active || sending.current) return;
          confirmed.current = current;
          setOverlay(current);
        },
        (e: unknown) => {
          if (active) setError(errorText(e));
        },
      );
    read();
    // Running or restoring a listening scene can change the background.
    const off = scenes.onChange(read).catch(() => undefined);
    return () => {
      active = false;
      void off.then((stop) => stop?.());
    };
  }, []);

  // Serialize writes and coalesce drag events so an old level can't arrive
  // after Stop or after a new scene has replaced the current one.
  const set = async (target: AmbientOverlay) => {
    setError(null);
    setOverlay(target);
    next.current = target;
    if (sending.current) return;
    sending.current = true;
    while (next.current) {
      const request = next.current;
      next.current = null;
      try {
        confirmed.current = await ambient.setOverlay(request.mix, request.level);
      } catch (e) {
        if (!next.current) setError(errorText(e));
      }
    }
    sending.current = false;
    setOverlay(confirmed.current);
  };
  const active = overlay?.mix;
  const applied = active && mix && sameMix(active, mix, catalogue.defaults, catalogue.sounds);
  const level = overlay?.level ?? 0;
  return (
    <SceneGroup
      label="Play over music"
      detail={active ? `${casting || waiting ? "Waiting" : "On"} · ${level}%` : "Off"}
    >
      <p className="ta-tertiary app-ambient__note">
        {casting
          ? "This mix waits while casting. Return to this device to use it with music."
          : "Add a background to music on this device for this session. It pauses for DSD and ambient tracks."}
      </p>
      {overlay && (
        <>
          <Amount
            label="Background level"
            value={level}
            unit="%"
            onChange={(value) => {
              if (active) void set({ mix: active, level: value });
              else setOverlay({ mix: null, level: value });
            }}
          />
          <div className="app-ambient__actions">
            <Button
              size="sm"
              onClick={() => void set({ mix, level })}
              disabled={!mix || !!applied || casting}
            >
              {applied ? "Mix applied" : active ? "Update background" : "Apply mix"}
            </Button>
            {active && (
              <>
                {!applied && (
                  <Button size="sm" variant="ghost" onClick={() => onLoad(active)}>
                    Open active mix
                  </Button>
                )}
                <Button size="sm" variant="ghost" onClick={() => void set({ mix: null, level })}>
                  Remove background
                </Button>
              </>
            )}
          </div>
        </>
      )}
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
    </SceneGroup>
  );
}
