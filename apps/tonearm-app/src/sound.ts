import { useCallback, useEffect, useState } from "react";
import {
  isFlat,
  outputSound,
  type EqPreset,
  type SignalPath,
  type SoundStore,
} from "@tonearm/design";
import { inTauri, sound, type SoundView } from "./bridge";

/** True while DSD or DoP plays; the sound chain never touches it. */
export function isDsd(path: SignalPath): boolean {
  return path.stages.some(
    (s) => s.kind === "source" && (s.output?.encoding === "dsd" || s.output?.encoding === "dop"),
  );
}

/** True when this output's EQ or crossfeed changes the sound. */
export function soundModified(store: SoundStore, builtins: EqPreset[], outputId: string): boolean {
  const o = outputSound(store, outputId);
  const preset = [...builtins, ...store.presets].find((p) => p.id === o.preset);
  return o.crossfeed !== "off" || (!o.bypass && preset !== undefined && !isFlat(preset));
}

/** Sound settings from the app, with an update that applies (and optionally saves) them. */
export function useSound() {
  const [view, setView] = useState<SoundView | null>(null);
  useEffect(() => {
    if (!inTauri()) return;
    let active = true;
    void sound.get().then((v) => {
      if (active) setView(v);
    });
    return () => {
      active = false;
    };
  }, []);
  const update = useCallback((store: SoundStore, save: boolean) => {
    setView((v) => (v ? { ...v, store } : v));
    void sound.set(store, save);
  }, []);
  return {
    store: view?.store ?? null,
    builtins: view?.builtins ?? [],
    notice: view?.notice ?? null,
    update,
  };
}
