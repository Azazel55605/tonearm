import { useEffect, useState } from "react";
import { ChevronRight, FolderPlus, HardDrive, Server, Shuffle, Waves } from "lucide-react";
import { Button, DeviceDrawing, deviceKind, Dialog, Glass } from "@tonearm/design";
import { UpdateChoice } from "./About";
import { errorText, outputs, type OutputDevice } from "./bridge";
import { deviceTrackCount, useDevice, useDeviceStore } from "./device";
import { useUpdates } from "./versions";

const KEY = "tonearm.setup";
type Progress = "welcome" | "guide" | "done";

export function saveSetup(progress: Progress) {
  try {
    localStorage.setItem(KEY, progress);
  } catch {
    // Without storage the guide may come back once.
  }
}

/** How far setup got. Apps already in use before the guide existed don't get it. */
export function readSetup(): Progress {
  try {
    const saved = localStorage.getItem(KEY);
    if (saved === "welcome" || saved === "guide" || saved === "done") return saved;
    const used = Object.keys(localStorage).some((key) => key.startsWith("tonearm."));
    const start = used ? "done" : "welcome";
    localStorage.setItem(KEY, start);
    return start;
  } catch {
    return "done";
  }
}

/** The first screen of a new app. */
export function Welcome({
  onServer,
  onDevice,
  onSkip,
}: {
  onServer: () => void;
  onDevice: () => void;
  onSkip: () => void;
}) {
  return (
    <main className="app-connect">
      <Glass
        level="thick"
        as="section"
        className="app-connect__card"
        aria-labelledby="welcome-title"
      >
        <span className="app-wordmark">Tonearm</span>
        <h1 id="welcome-title" className="ta-title">
          Where is your music?
        </h1>
        <p className="ta-secondary">Pick one to start. You can use both later.</p>
        <div className="app-welcome__choices">
          <button type="button" className="app-device" onClick={onServer}>
            <Server size={20} aria-hidden="true" />
            <span className="app-device__text">
              <span>On a Tonearm server</span>
              <span className="ta-secondary">Stream and download from your own server</span>
            </span>
            <ChevronRight size={16} aria-hidden="true" />
          </button>
          <button type="button" className="app-device" onClick={onDevice}>
            <HardDrive size={20} aria-hidden="true" />
            <span className="app-device__text">
              <span>On this device</span>
              <span className="ta-secondary">Play files from folders you choose</span>
            </span>
            <ChevronRight size={16} aria-hidden="true" />
          </button>
        </div>
        <Button variant="ghost" onClick={onSkip}>
          Skip setup
        </Button>
      </Glass>
    </main>
  );
}

function FolderStep() {
  const s = useDevice();
  const store = useDeviceStore();
  const tracks = deviceTrackCount(s);
  const scanning = s.folders.some((f) => f.scanning);
  if (s.unavailable) return <p>This version of the app can’t index folders yet.</p>;
  return (
    <>
      <p>Choose the folders where your music is stored. Files are read, never changed.</p>
      {s.folders.length > 0 && (
        <>
          <ul className="app-setup__folders" aria-label="Music folders">
            {s.folders.map((f) => (
              <li key={f.id}>{f.name}</li>
            ))}
          </ul>
          <p role="status">
            {scanning
              ? "Reading your music. You can go on while this runs."
              : `${tracks.toLocaleString()} ${tracks === 1 ? "track" : "tracks"} found.`}
          </p>
        </>
      )}
      {s.error && (
        <p className="app-error" role="alert">
          {s.error}
        </p>
      )}
      <Button
        icon={<FolderPlus size={16} />}
        onClick={() => void store?.act({ kind: "addFolder" })}
      >
        {s.folders.length ? "Add another folder" : "Add folder"}
      </Button>
    </>
  );
}

function OutputStep({ onChosen }: { onChosen: () => void }) {
  const [list, setList] = useState<{ devices: OutputDevice[]; selected: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    void outputs.list().then(
      (l) => live && setList(l),
      (e: unknown) => live && setError(errorText(e)),
    );
    return () => {
      live = false;
    };
  }, []);
  const choose = async (id: string) => {
    setBusy(true);
    setError(null);
    try {
      await outputs.select(id);
      onChosen();
      setList(await outputs.list());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <p>Pick your headphones, speakers or DAC. Change it any time from the player.</p>
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
      <ul className="app-devices app-setup__outputs" aria-label="Output devices">
        {list?.devices.map((d) => {
          const selected = d.id === list.selected;
          return (
            <li key={d.id}>
              <button
                type="button"
                className="app-device"
                aria-pressed={selected}
                disabled={busy}
                onClick={() => void choose(d.id)}
              >
                <DeviceDrawing kind={deviceKind(`${d.name} ${d.id}`)} active={selected} />
                <span className="app-device__text">
                  <span>{d.name}</span>
                </span>
                {selected && <span className="app-device__selected">In use</span>}
              </button>
            </li>
          );
        })}
      </ul>
    </>
  );
}

type Step = "folder" | "output" | "play";
const TITLES: Record<Step, string> = {
  folder: "Add your music",
  output: "Choose where it plays",
  play: "Play something",
};

/** Music, output, then something to play. Every step can be skipped. */
export function SetupGuide({
  device,
  narrow,
  onOutput,
  onShuffle,
  onAmbient,
  onClose,
}: {
  /** The library is this device's music, so it starts with a folder. */
  device: boolean;
  narrow: boolean;
  /** Another output was chosen. */
  onOutput: () => void;
  onShuffle: () => void;
  onAmbient: () => void;
  onClose: () => void;
}) {
  const steps: Step[] = device ? ["folder", "output", "play"] : ["output", "play"];
  const [at, setAt] = useState(0);
  const step = steps[at] ?? "play";
  const updates = useUpdates();
  const tracks = deviceTrackCount(useDevice());
  const last = at === steps.length - 1;
  const canShuffle = !device || tracks > 0;
  const finish = (then?: () => void) => {
    onClose();
    then?.();
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={TITLES[step]}
      variant={narrow ? "sheet" : "dialog"}
      className="app-setup"
      actions={
        <>
          {at > 0 ? (
            <Button onClick={() => setAt(at - 1)}>Back</Button>
          ) : (
            <Button variant="ghost" onClick={onClose}>
              Skip setup
            </Button>
          )}
          {last ? (
            <Button variant={canShuffle ? "glass" : "primary"} onClick={() => finish()}>
              Open library
            </Button>
          ) : (
            <Button variant="primary" onClick={() => setAt(at + 1)}>
              Continue
            </Button>
          )}
        </>
      }
    >
      <div className="app-setup__step" key={step}>
        <p className="ta-tertiary">
          Step {at + 1} of {steps.length}
        </p>
        {step === "folder" && <FolderStep />}
        {step === "output" && <OutputStep onChosen={onOutput} />}
        {step === "play" && (
          <>
            <div className="app-setup__play">
              {canShuffle && (
                <Button
                  variant="primary"
                  icon={<Shuffle size={16} />}
                  onClick={() => finish(onShuffle)}
                >
                  Shuffle my library
                </Button>
              )}
              <Button icon={<Waves size={16} />} onClick={() => finish(onAmbient)}>
                Play ambient sound
              </Button>
            </div>
            <UpdateChoice state={updates} />
          </>
        )}
      </div>
    </Dialog>
  );
}
