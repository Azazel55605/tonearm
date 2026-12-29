/** EQ and crossfeed on the Output screen, and crossfade in Settings → Playback. */
import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from "react";
import {
  ApoError,
  Button,
  Checkbox,
  CrossfadeSetting,
  DEFAULT_NORMALIZATION,
  Dialog,
  EqEditor,
  Glass,
  NormalizationSetting,
  SoundCard,
  SelectField,
  exportApo,
  outputSound,
  parseApo,
  skippedNotice,
  type EqPreset,
  type AudioFormat,
  type Normalization,
  type OutputSound,
  type SoundStore,
} from "@tonearm/design";
import { errorText, history, outputs, sound } from "./bridge";
import { useDevice } from "./device";
import { soundModified, useSound } from "./sound";
import { speakerHint, speakerOptions, type SpeakerLayout } from "./speakers";

const SoundContext = createContext<ReturnType<typeof useSound> | null>(null);

export function SoundProvider({ children }: { children: ReactNode }) {
  const settings = useSound();
  return <SoundContext.Provider value={settings}>{children}</SoundContext.Provider>;
}

/** Output limits share the saved physical-device key with EQ and crossfeed. */
export function ChannelSetting({
  outputId,
  fallbackId,
  receiver = false,
}: {
  outputId: string;
  fallbackId?: string | undefined;
  receiver?: boolean;
}) {
  const settings = useContext(SoundContext);
  if (!settings?.view) return null;
  const read = (store: SoundStore) =>
    outputSound(store, store.outputs[outputId] ? outputId : (fallbackId ?? outputId));
  return (
    <SelectField
      label="Maximum channels for this output"
      value={read(settings.view.store).channels ?? "auto"}
      options={speakerOptions}
      hint={receiver ? "Applies when this app loads the next track on the receiver." : speakerHint}
      onChange={(e) => {
        const channels = e.target.value as SpeakerLayout;
        settings.update(
          (s) => ({ ...s, outputs: { ...s.outputs, [outputId]: { ...read(s), channels } } }),
          true,
        );
      }}
    />
  );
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
      {!casting && <ChannelSetting outputId={outputId} fallbackId={fallbackId} />}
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

/** Settings → Playback. `children` adds settings that live elsewhere, e.g. the end of the queue. */
export function CrossfadeSection({
  phone = false,
  children,
}: {
  /** Explains that measuring and analyzing device music uses battery. */
  phone?: boolean;
  children?: ReactNode;
}) {
  const settings = useContext(SoundContext);
  if (!settings?.view) return null;
  const { store } = settings.view;
  const change = (next: Normalization, save: boolean) =>
    // Older settings have no normalization yet; other sound settings stay as they are.
    settings.update(
      (s) => ({ ...s, normalization: { ...(s.normalization ?? DEFAULT_NORMALIZATION), ...next } }),
      save,
    );
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="playback-title">
      <h2 id="playback-title" className="ta-title">
        Playback
      </h2>
      <CrossfadeSetting
        value={store.crossfade}
        onChange={(crossfade) => settings.update((s) => ({ ...s, crossfade }), true)}
        hint="Covers this device and casting from this app. Shared receivers, synchronized players and other Tonearm Connect players have their own setting."
      >
        {phone && store.crossfade.smart && (
          <p className="ta-secondary app-fade-note">
            Analyzing device files and downloads uses extra battery the first time they play.
          </p>
        )}
      </CrossfadeSetting>
      <NormalizationSetting
        value={store.normalization ?? DEFAULT_NORMALIZATION}
        onChange={(next) => change(next, true)}
        onPreview={(next) => change(next, false)}
        hint="Casting from this app uses it from the next track. Shared receivers have their own setting in the server admin."
      >
        <Measuring phone={phone} />
      </NormalizationSetting>
      {children}
      <QuickSettingsTile />
    </Glass>
  );
}

/** How far measuring this device's music has got. Hidden where the app doesn't measure. */
function Measuring({ phone }: { phone: boolean }) {
  const { loudness } = useDevice();
  if (!loudness) return null;
  const left = loudness.pending;
  const tracks = `${left} ${left === 1 ? "track" : "tracks"}`;
  const progress = !loudness.enabled
    ? null
    : left === 0
      ? "Music on this device is measured."
      : loudness.running
        ? `Measuring music on this device: ${tracks} to go.`
        : `${tracks} on this device to measure. Measuring continues after a folder scan, or when the app opens again.`;
  return (
    <div className="app-measure">
      {phone && (
        <p className="ta-secondary">
          Measuring music on this device uses some CPU and battery while the app runs. Measured
          levels are kept when normalization is off.
        </p>
      )}
      {progress && (
        <p className="ta-secondary" role="status">
          {progress}
        </p>
      )}
    </div>
  );
}

/** Android 13+: adds Tonearm's tile to Quick Settings in one tap. Hidden elsewhere. */
function QuickSettingsTile() {
  const [tile, setTile] = useState<{ available: boolean; added: boolean } | null>(null);
  const check = useCallback(() => {
    outputs.tile().then(setTile, () => undefined);
  }, []);
  useEffect(check, [check]);
  if (!tile?.available || tile.added) return null;
  return (
    <div className="app-tile-setting">
      <p className="ta-secondary">Play and pause from Quick Settings.</p>
      <Button
        onClick={() => {
          // Android asks first; check again once the user has answered.
          void outputs.addTile().then(
            () => setTimeout(check, 2000),
            () => undefined,
          );
        }}
      >
        Add to Quick Settings
      </Button>
    </div>
  );
}

/** Settings → Privacy: stops recording plays on this device only; what's recorded stays. */
export function HistorySection() {
  const [paused, setPaused] = useState<boolean | null>(null);
  useEffect(() => {
    // Hidden when the app can't say, e.g. an older build without history.
    history.get().then(
      (h) => setPaused(h?.paused ?? false),
      () => undefined,
    );
  }, []);
  if (paused === null) return null;
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="history-title">
      <h2 id="history-title" className="ta-title">
        Listening history
      </h2>
      <Checkbox
        label="Pause history"
        hint="Stops recording plays on this device, and saving your place for your other devices. History, stats and mixes keep what they have."
        checked={paused}
        onChange={(e) => {
          const next = e.target.checked;
          setPaused(next);
          history.setPaused(next).catch(() => setPaused(!next));
        }}
      />
    </Glass>
  );
}
