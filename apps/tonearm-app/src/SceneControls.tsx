/** Running listening scenes: beside the outputs, in Now Playing, and the last run. */
import { useState } from "react";
import { ArrowLeft, Check, ChevronRight, Settings2, Sunset, Undo2 } from "lucide-react";
import { Button, Dialog, Glass, IconButton } from "@tonearm/design";
import { errorText } from "./bridge";
import { ago } from "./listening";
import { useNoticeStore } from "./notices";
import { DestinationPicker } from "./SceneDestination";
import {
  describeScene,
  isMapped,
  nameOfScene,
  outcome,
  reasonLabels,
  sceneStore,
  useEqPresets,
  useSceneNotices,
  useScenePreview,
  useScenes,
  withEndpoint,
} from "./sceneStore";
import type { Scene, SceneEndpoint, SceneLibrary } from "./scenes";

/** Scenes beside the outputs before the rest is folded away. */
const SHOWN = 6;

/** Shows what scenes did on their own. Mount once. */
export function SceneNotices() {
  const notices = useNoticeStore();
  useSceneNotices((message, problem) =>
    notices?.show({ id: "scene", message, ...(problem && { tone: "problem" as const }) }),
  );
  return null;
}

/** The scene that is on, and the way back. Stays while it's on, even once deleted. */
function ActiveScene({ view }: { view: SceneLibrary }) {
  const notices = useNoticeStore();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { active } = view;
  if (!active) return null;
  const name = nameOfScene(view, active.id);
  return (
    <div className="app-scene-active">
      <span className="app-scene-text">
        <strong>{name} is on</strong>
        {active.ceiling !== null && (
          <span className="ta-secondary">Volume goes up to {active.ceiling}%</span>
        )}
        {error && (
          <span className="app-error" role="alert">
            {error}
          </span>
        )}
      </span>
      <Button
        size="sm"
        icon={<Undo2 size={16} />}
        disabled={busy}
        aria-label={`Restore the settings from before ${name}`}
        onClick={() => {
          setBusy(true);
          setError(null);
          sceneStore
            .restore(view, active.id)
            .then(
              ({ warnings }) =>
                notices?.show({
                  id: "scene",
                  message: outcome("Previous settings restored.", warnings),
                }),
              (e: unknown) => setError(errorText(e)),
            )
            .finally(() => setBusy(false));
        }}
      >
        Restore
      </Button>
    </div>
  );
}

/** Checks a scene here and now, then runs it on request. */
function RunScene({
  view,
  scene,
  onDone,
}: {
  view: SceneLibrary;
  scene: Scene;
  onDone: () => void;
}) {
  const notices = useNoticeStore();
  const [round, setRound] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Without a setup it is checked with the saved destination, as the run will use it.
  const {
    preview,
    error: failed,
    checking,
  } = useScenePreview(scene, undefined, `${round}/${view.version}`);
  const changes = describeScene(scene, useEqPresets());
  const endpoint = view.bindings[scene.id]?.endpoint ?? null;
  const work = (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    action()
      .catch((e: unknown) => setError(errorText(e)))
      .finally(() => setBusy(false));
  };
  const map = (to: SceneEndpoint) =>
    work(async () => {
      await sceneStore.configure(view, scene.id, withEndpoint(view.bindings[scene.id], to));
    });
  const unmapped = preview?.issues.some((i) => i.component === "target");
  return (
    <div className="app-scene-run">
      <p className="ta-secondary">
        {changes.length ? changes.join(" · ") : "Changes only where music plays."}
      </p>
      {!preview && !failed && <p role="status">Checking…</p>}
      {preview?.destination && (
        <p>
          Plays on <strong>{preview.destination}</strong>
        </p>
      )}
      {!!preview?.issues.length && (
        <ul className="app-scene-issues" aria-label="Before you can run it">
          {preview.issues.map((i) => (
            <li key={i.component + i.message}>{i.message}</li>
          ))}
        </ul>
      )}
      {isMapped(scene.target) && (unmapped || !endpoint) && (
        <DestinationPicker kind={scene.target} value={endpoint} onChange={map} disabled={busy} />
      )}
      {!!preview?.warnings.length && (
        <ul className="app-scene-warnings ta-secondary" aria-label="Good to know">
          {preview.warnings.map((w) => (
            <li key={w}>{w}</li>
          ))}
        </ul>
      )}
      {(error ?? failed) && (
        <p className="app-error" role="alert">
          {error ?? failed}
        </p>
      )}
      <div className="app-scene-row">
        <Button
          variant="primary"
          disabled={busy || checking || !preview?.ready}
          onClick={() =>
            work(async () => {
              const { warnings } = await sceneStore.run(view, scene.id);
              notices?.show({ id: "scene", message: outcome(`${scene.name} is on.`, warnings) });
              onDone();
            })
          }
        >
          {busy ? "Working…" : "Run scene"}
        </Button>
        {(failed || (preview && !preview.ready)) && (
          <Button variant="ghost" disabled={busy || checking} onClick={() => setRound(round + 1)}>
            Check again
          </Button>
        )}
      </div>
    </div>
  );
}

/** One scene to run, or the list to choose it from. */
function SceneDialog({
  open,
  scene: id,
  narrow,
  onScene,
  onClose,
  onEdit,
  back = false,
}: {
  open: boolean;
  scene: string | null;
  narrow: boolean;
  onScene: (id: string | null) => void;
  onClose: () => void;
  onEdit: () => void;
  /** Opened from the list, so there is one to go back to. */
  back?: boolean;
}) {
  const { view } = useScenes();
  const presets = useEqPresets();
  const scene = view?.scenes.find((s) => s.id === id);
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={scene?.name ?? "Listening scenes"}
      variant={narrow ? "sheet" : "dialog"}
    >
      {open && view && scene && (
        <>
          {back && (
            <div>
              <Button
                size="sm"
                variant="ghost"
                icon={<ArrowLeft size={16} />}
                onClick={() => onScene(null)}
              >
                All scenes
              </Button>
            </div>
          )}
          <RunScene key={scene.id} view={view} scene={scene} onDone={onClose} />
        </>
      )}
      {open && view && !scene && (
        <div className="app-scene-run">
          <ActiveScene view={view} />
          <ul className="app-scene-list" role="list">
            {view.scenes.map((s) => (
              <li key={s.id}>
                <button type="button" className="app-device" onClick={() => onScene(s.id)}>
                  <span className="app-device__text">
                    <span>{s.name}</span>
                    <span className="ta-tertiary">{describeScene(s, presets).join(" · ")}</span>
                  </span>
                  {view.active?.id === s.id ? (
                    <span className="ta-secondary">On</span>
                  ) : (
                    <ChevronRight size={16} aria-hidden="true" />
                  )}
                </button>
              </li>
            ))}
          </ul>
          <div>
            <Button variant="ghost" icon={<Settings2 size={16} />} onClick={onEdit}>
              Edit scenes
            </Button>
          </div>
        </div>
      )}
    </Dialog>
  );
}

/** Scenes above the outputs. */
export function ScenesPanel({ narrow, onEdit }: { narrow: boolean; onEdit: () => void }) {
  const { view } = useScenes();
  const [scene, setScene] = useState<string | null>(null);
  const [all, setAll] = useState(false);
  if (!view) return null;
  const shown = all ? view.scenes : view.scenes.slice(0, SHOWN);
  return (
    <section className="app-scenes" aria-labelledby="scenes-title">
      <div className="app-scenes__head">
        <h2 id="scenes-title" className="ta-title">
          Scenes
        </h2>
        <Button size="sm" variant="ghost" onClick={onEdit}>
          {view.scenes.length ? "Edit scenes" : "Create a scene"}
        </Button>
      </div>
      <ActiveScene view={view} />
      {view.scenes.length === 0 && (
        <p className="ta-secondary">
          Set the volume, sound, lights and sleep timer together, then go back to how things were.
        </p>
      )}
      {view.scenes.length > 0 && (
        <ul className="app-scenes__pills" role="list">
          {shown.map((s) => {
            const on = view.active?.id === s.id;
            return (
              <li key={s.id}>
                <Button
                  icon={on ? <Check size={16} /> : <Sunset size={16} />}
                  aria-label={on ? `${s.name}, on` : s.name}
                  onClick={() => setScene(s.id)}
                >
                  {s.name}
                </Button>
              </li>
            );
          })}
          {view.scenes.length > SHOWN && (
            <li>
              <Button variant="ghost" aria-expanded={all} onClick={() => setAll(!all)}>
                {all ? "Show fewer" : `Show all ${view.scenes.length}`}
              </Button>
            </li>
          )}
        </ul>
      )}
      <SceneDialog
        open={scene !== null}
        scene={scene}
        narrow={narrow}
        onScene={setScene}
        onClose={() => setScene(null)}
        onEdit={onEdit}
      />
    </section>
  );
}

/** Now Playing: opens the scenes. Left out until there is one. */
export function ScenesButton({ narrow, onEdit }: { narrow: boolean; onEdit: () => void }) {
  const { view } = useScenes();
  const [open, setOpen] = useState(false);
  const [scene, setScene] = useState<string | null>(null);
  if (!view || (!view.scenes.length && !view.active)) return null;
  return (
    <>
      <IconButton
        variant={narrow ? "ghost" : "glass"}
        label={
          view.active
            ? `Listening scenes, ${nameOfScene(view, view.active.id)} is on`
            : "Listening scenes"
        }
        icon={<Sunset size={20} />}
        aria-haspopup="dialog"
        onClick={() => {
          setScene(null);
          setOpen(true);
        }}
      />
      <SceneDialog
        open={open}
        scene={scene}
        narrow={narrow}
        back
        onScene={setScene}
        onClose={() => setOpen(false)}
        onEdit={() => {
          setOpen(false);
          onEdit();
        }}
      />
    </>
  );
}

/** Diagnostics: what ran last, or why it was skipped. */
export function LastScene() {
  const { view, error } = useScenes();
  if (!view && !error) return null;
  const run = view?.lastRun;
  return (
    <Glass level="regular" className="diag-card">
      <h2 className="ta-title">Listening scenes</h2>
      {error && <p className="ta-secondary">{error}</p>}
      {view && !run && <p className="ta-secondary">No scene has run on this device.</p>}
      {view && run && (
        <dl className="diag-list">
          <dt>Last scene</dt>
          <dd>{nameOfScene(view, run.id)}</dd>
          <dt>When</dt>
          <dd>
            {new Date(run.atMs).toLocaleString()} ({ago(run.atMs).toLowerCase()})
          </dd>
          <dt>Started by</dt>
          <dd>{reasonLabels[run.reason]}</dd>
          <dt>Result</dt>
          <dd>{run.error ?? "Applied"}</dd>
          {run.warnings.length > 0 && (
            <>
              <dt>Notes</dt>
              <dd>{run.warnings.join(" ")}</dd>
            </>
          )}
        </dl>
      )}
    </Glass>
  );
}
