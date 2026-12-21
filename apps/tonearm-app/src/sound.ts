import { useCallback, useEffect, useRef, useState } from "react";
import {
  isFlat,
  outputSound,
  type EqPreset,
  type AudioFormat,
  type SignalPath,
  type SoundStore,
} from "@tonearm/design";
import { useNoticeStore } from "./notices";
import { errorText, inTauri, sound, type SoundView } from "./bridge";

/** True while DSD or DoP plays; the sound chain never touches it. */
export function isDsd(path: SignalPath): boolean {
  return path.stages.some(
    (s) => s.kind === "source" && (s.output?.encoding === "dsd" || s.output?.encoding === "dop"),
  );
}

/** The active source after automatic fallback and protection. Works with
 * local, Connect and receiver paths without parsing a display summary. */
export function normalizationSource(path: SignalPath): "replayGain" | "measured" | null {
  const reported = path.stages
    .find((s) => s.kind === "processing")
    ?.properties.find((p) => p.key === "Normalization source")?.reported;
  if (reported === "Measured") return "measured";
  return reported === "ReplayGain" ? "replayGain" : null;
}

/** The chain runs in the negotiated output format, after sample-rate conversion. */
export function processingFormat(path: SignalPath): AudioFormat | undefined {
  return (
    path.stages.find((s) => s.kind === "processing")?.output ??
    path.stages.find((s) => s.kind === "source")?.output ??
    undefined
  );
}

/** True when this output's EQ or crossfeed changes the sound. */
export function soundModified(
  store: SoundStore,
  builtins: EqPreset[],
  outputId: string,
  format?: AudioFormat,
): boolean {
  const o = outputSound(store, outputId);
  const preset = [...builtins, ...store.presets].find((p) => p.id === o.preset);
  return (
    (o.crossfeed !== "off" && (format?.channels ?? 2) === 2) ||
    (!o.bypass && preset !== undefined && !isFlat(preset, format?.sampleRate))
  );
}

/** One native view shared by the Output screen, output sheet and Settings. */
export function useSound() {
  const notices = useNoticeStore();
  const [view, setView] = useState<SoundView | null>(null);
  const initial = useRef<Promise<SoundView> | null>(null);
  const latest = useRef<SoundStore | null>(null);
  const unsaved = useRef(false);
  const writes = useRef(Promise.resolve());
  useEffect(() => {
    if (!inTauri() || !sound.onChange) return;
    const stop = sound.onChange(() => {
      void sound.get().then(
        (v) => {
          if (!unsaved.current) {
            latest.current = v.store;
            setView(v);
          }
        },
        () => undefined,
      );
    });
    return () => {
      void stop.then((off) => off());
    };
  }, []);
  const problem = useCallback(
    (message: string) => {
      notices?.show({ id: "sound-settings", tone: "problem", message });
    },
    [notices],
  );
  useEffect(() => {
    if (!inTauri()) return;
    let active = true;
    initial.current ??= sound.get();
    void initial.current.then(
      (v) => {
        if (!active) return;
        latest.current = v.store;
        setView(v);
        if (v.notice) problem(v.notice);
      },
      (e: unknown) => {
        if (active) problem(errorText(e));
      },
    );
    return () => {
      active = false;
    };
  }, [problem]);

  const write = useCallback(
    (store: SoundStore, save: boolean) => {
      // Preserve save order and discard previews superseded while the native command was in flight.
      writes.current = writes.current
        .then(async () => {
          if (save || latest.current === store) await sound.set(store, save);
        })
        .catch((e: unknown) => {
          if (latest.current === store) unsaved.current = true;
          problem(errorText(e));
        });
    },
    [problem],
  );
  const update = useCallback(
    (change: (s: SoundStore) => SoundStore, save: boolean) => {
      if (!latest.current) return;
      const store = change(latest.current);
      latest.current = store;
      unsaved.current = !save;
      setView((v) => v && { ...v, store });
      write(store, save);
    },
    [write],
  );
  const savePreview = useCallback(() => {
    if (unsaved.current && latest.current) {
      unsaved.current = false;
      write(latest.current, true);
    }
  }, [write]);
  return { view, update, savePreview };
}
