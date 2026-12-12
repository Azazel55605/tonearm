/** EQ and crossfeed on the Output screen, and crossfade in Settings → Playback. */
import { useState } from "react";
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
  type OutputSound,
} from "@tonearm/design";
import { errorText, sound } from "./bridge";
import { soundModified, useSound } from "./sound";

/** EQ and crossfeed for the selected output, and the editor. */
export function SoundSection({
  outputId,
  outputName,
  casting,
  dsd,
  compact,
}: {
  outputId: string;
  outputName: string;
  casting: boolean;
  dsd: boolean;
  compact: boolean;
}) {
  const { store, builtins, notice, update } = useSound();
  const [editing, setEditing] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  if (!store) return null;
  const value = outputSound(store, outputId);
  const all = [...builtins, ...store.presets];
  const preset = all.find((p) => p.id === value.preset);
  const setOutput = (next: OutputSound, save = true) =>
    update({ ...store, outputs: { ...store.outputs, [outputId]: next } }, save);
  const savePreset = (p: EqPreset, save: boolean) =>
    update(
      {
        ...store,
        presets: store.presets.some((q) => q.id === p.id)
          ? store.presets.map((q) => (q.id === p.id ? p : q))
          : [...store.presets, p],
        outputs: { ...store.outputs, [outputId]: { ...value, preset: p.id } },
      },
      save,
    );
  return (
    <>
      {(notice ?? message) && <p className="ta-secondary app-measure">{message ?? notice}</p>}
      <SoundCard
        outputName={outputName}
        builtins={builtins}
        presets={store.presets}
        value={value}
        onChange={(v) => setOutput(v)}
        onEdit={() => setEditing(true)}
        modified={soundModified(store, builtins, outputId)}
        unavailable={casting ? "Not applied while casting" : dsd ? "Not applied to DSD" : null}
      />
      <Dialog
        open={editing && preset !== undefined}
        onClose={() => {
          setEditing(false);
          update(store, true);
        }}
        title={preset?.name ?? "EQ"}
        variant={compact ? "sheet" : "dialog"}
        className="app-eq-dialog"
      >
        {preset && (
          <EqEditor
            preset={preset}
            builtin={preset.id.startsWith("builtin:")}
            compact={compact}
            bypass={value.bypass}
            onBypass={(bypass) => setOutput({ ...value, bypass })}
            onChange={(p) => savePreset(p, false)}
            onSaveAs={(p) => savePreset(p, true)}
            onImport={(file) =>
              void file.text().then((text) => {
                try {
                  const { preset: imported, skipped } = parseApo(
                    text,
                    file.name.replace(/\.txt$/i, ""),
                  );
                  savePreset(imported, true);
                  setMessage(skippedNotice(skipped));
                } catch (e) {
                  setMessage(e instanceof ApoError ? e.message : errorText(e));
                }
              })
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
  const { store, update } = useSound();
  if (!store) return null;
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="playback-title">
      <h2 id="playback-title" className="ta-title">
        Playback
      </h2>
      <CrossfadeSetting
        value={store.crossfade}
        onChange={(crossfade) => update({ ...store, crossfade }, true)}
      />
    </Glass>
  );
}
