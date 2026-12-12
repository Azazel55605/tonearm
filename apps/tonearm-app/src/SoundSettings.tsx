/** EQ and crossfeed on the Output screen, and crossfade in Settings → Playback. */
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import {
  ApoError,
  CrossfadeSetting,
  Dialog,
  EqEditor,
  Glass,
  SoundCard,
  exportApo,
  outputSound,
  parseApo,
  skippedNotice,
  type EqPreset,
  type AudioFormat,
  type OutputSound,
  type SoundStore,
} from "@tonearm/design";
import { errorText, sound } from "./bridge";
import { soundModified, useSound } from "./sound";

const SoundContext = createContext<ReturnType<typeof useSound> | null>(null);

export function SoundProvider({ children }: { children: ReactNode }) {
  const settings = useSound();
  return <SoundContext.Provider value={settings}>{children}</SoundContext.Provider>;
}

/** EQ and crossfeed for the selected output, and the editor. */
export function SoundSection({
  outputId,
  fallbackId,
  outputName,
  casting,
  dsd,
  format,
  compact,
}: {
  outputId: string;
  fallbackId?: string | undefined;
  outputName: string;
  casting: boolean;
  dsd: boolean;
  format?: AudioFormat | undefined;
  compact: boolean;
}) {
  const settings = useContext(SoundContext);
  const savePreview = settings?.savePreview;
  useEffect(() => savePreview, [outputId, savePreview]);
  const [editing, setEditing] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  if (!settings?.view) return null;
  const { update } = settings;
  const { store, builtins } = settings.view;
  // Once Android identifies a particular unit, inherit its model defaults until it is edited.
  const readId = (s: SoundStore) => (s.outputs[outputId] ? outputId : (fallbackId ?? outputId));
  const value = outputSound(store, readId(store));
  const all = [...builtins, ...store.presets];
  const preset = all.find((p) => p.id === value.preset);
  const setOutput = (next: OutputSound, save = true) =>
    update((s) => ({ ...s, outputs: { ...s.outputs, [outputId]: next } }), save);
  const savePreset = (p: EqPreset, save: boolean) =>
    update(
      (s) => ({
        ...s,
        presets: s.presets.some((q) => q.id === p.id)
          ? s.presets.map((q) => (q.id === p.id ? p : q))
          : [...s.presets, p],
        outputs: { ...s.outputs, [outputId]: { ...outputSound(s, readId(s)), preset: p.id } },
      }),
      save,
    );
  const feedback = message && (
    <p role="status" className="ta-secondary app-measure">
      {message}
    </p>
  );
  return (
    <>
      {!editing && feedback}
      <SoundCard
        outputName={outputName}
        builtins={builtins}
        presets={store.presets}
        value={value}
        onChange={(v) => setOutput(v)}
        onEdit={() => setEditing(true)}
        modified={!casting && !dsd && soundModified(store, builtins, readId(store), format)}
        unavailable={casting ? "Not applied while casting" : dsd ? "Not applied to DSD" : null}
      />
      <Dialog
        open={editing && preset !== undefined}
        onClose={() => {
          setEditing(false);
          savePreview?.();
        }}
        title={preset?.name ?? "EQ"}
        variant={compact ? "sheet" : "dialog"}
        className="app-eq-dialog"
      >
        {editing && feedback}
        {editing && preset && (
          <EqEditor
            preset={preset}
            builtin={preset.id.startsWith("builtin:")}
            compact={compact}
            sampleRate={format?.sampleRate}
            bypass={value.bypass}
            onBypass={(bypass) => setOutput({ ...value, bypass })}
            onChange={(p) => savePreset(p, false)}
            onSaveAs={(p) => savePreset(p, true)}
            onImport={(file) =>
              void file
                .text()
                .then((text) => {
                  const { preset: imported, skipped } = parseApo(
                    text,
                    file.name.replace(/\.txt$/i, ""),
                  );
                  savePreset(imported, true);
                  setMessage(skippedNotice(skipped));
                })
                .catch((e: unknown) => setMessage(e instanceof ApoError ? e.message : errorText(e)))
            }
            onExport={() =>
              void sound
                .export(preset.name, exportApo(preset))
                .then((path) => setMessage(path ? `Saved to ${path}` : null))
                .catch((e: unknown) => setMessage(errorText(e)))
            }
          />
        )}
      </Dialog>
    </>
  );
}

/** Settings → Playback. */
export function CrossfadeSection() {
  const settings = useContext(SoundContext);
  if (!settings?.view) return null;
  const { store } = settings.view;
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="playback-title">
      <h2 id="playback-title" className="ta-title">
        Playback
      </h2>
      <CrossfadeSetting
        value={store.crossfade}
        onChange={(crossfade) => settings.update((s) => ({ ...s, crossfade }), true)}
      />
    </Glass>
  );
}
