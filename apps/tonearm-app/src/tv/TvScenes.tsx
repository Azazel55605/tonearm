import { useState } from "react";
import { Dialog } from "@tonearm/design";
import { errorText } from "../bridge";
import { useDestinations } from "../SceneDestination";
import {
  describeScene,
  isMapped,
  nameOfScene,
  outcome,
  sceneStore,
  useEqPresets,
  useScenePreview,
  useScenes,
  withEndpoint,
} from "../sceneStore";
import type { Scene, SceneEndpoint, SceneLibrary } from "../scenes";
import { useTv } from "./context";
import { tvId } from "./nav";

type Say = (message: string) => void;

function restore(view: SceneLibrary, id: string, say: Say) {
  return sceneStore.restore(view, id).then(
    ({ warnings }) => say(outcome("Previous settings restored.", warnings)),
    (e: unknown) => say(errorText(e)),
  );
}

/** Where the scene plays from this TV. */
function Destinations({
  kind,
  busy,
  onPick,
}: {
  kind: SceneEndpoint["kind"];
  busy: boolean;
  onPick: (endpoint: SceneEndpoint) => void;
}) {
  const { list, error, reload } = useDestinations(kind);
  if (!list && !error) return <p className="tv-hint">Looking for destinations…</p>;
  return (
    <>
      {error && <p className="tv-error">{error}</p>}
      {list?.length === 0 && <p className="tv-hint">Nothing to choose from right now.</p>}
      {list?.map((d) => (
        <button
          key={JSON.stringify(d.endpoint)}
          type="button"
          className="tv-menu__item"
          disabled={busy}
          onClick={() => onPick(d.endpoint)}
        >
          Play on {d.label}
        </button>
      ))}
      {!list?.length && (
        <button type="button" className="tv-menu__item" onClick={reload}>
          Look again
        </button>
      )}
    </>
  );
}

function RunMenu({
  view,
  scene,
  onDone,
}: {
  view: SceneLibrary;
  scene: Scene;
  onDone: () => void;
}) {
  const { say } = useTv();
  const [round, setRound] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const {
    preview,
    error: failed,
    checking,
  } = useScenePreview(scene, undefined, `${round}/${view.version}`);
  const changes = describeScene(scene, useEqPresets());
  const work = (action: Promise<unknown>, done?: () => void) => {
    setBusy(true);
    setError(null);
    action.then(done, (e: unknown) => setError(errorText(e))).finally(() => setBusy(false));
  };
  const endpoint = view.bindings[scene.id]?.endpoint;
  const unmapped = !endpoint || preview?.issues.some((i) => i.component === "target");
  return (
    <>
      <p className="tv-hint">
        {changes.length ? changes.join(" · ") : "Changes only where music plays."}
      </p>
      {preview?.destination && <p>Plays on {preview.destination}</p>}
      {preview?.issues.map((i) => (
        <p key={i.component + i.message}>{i.message}</p>
      ))}
      {preview?.warnings.map((w) => (
        <p key={w} className="tv-hint">
          {w}
        </p>
      ))}
      {(error ?? failed) && (
        <p className="tv-error" role="alert">
          {error ?? failed}
        </p>
      )}
      <button
        type="button"
        className="tv-menu__item"
        data-tv-default
        // Never disabled: the remote skips disabled buttons and would lose its place.
        onClick={() => {
          if (busy || checking) return;
          if (!preview?.ready) return setRound(round + 1);
          work(
            sceneStore
              .run(view, scene.id)
              .then(({ warnings }) => say(outcome(`${scene.name} is on.`, warnings))),
            onDone,
          );
        }}
      >
        {busy ? "Working…" : checking ? "Checking…" : preview?.ready ? "Run scene" : "Check again"}
      </button>
      {isMapped(scene.target) && unmapped && (
        <Destinations
          kind={scene.target}
          busy={busy}
          onPick={(to) =>
            work(sceneStore.configure(view, scene.id, withEndpoint(view.bindings[scene.id], to)))
          }
        />
      )}
    </>
  );
}

/** Running one scene, or choosing it first. */
function SceneMenu({
  open,
  scene: id,
  onScene,
  onClose,
}: {
  open: boolean;
  scene: string | null;
  onScene: (id: string) => void;
  onClose: () => void;
}) {
  const { say } = useTv();
  const { view } = useScenes();
  const scene = view?.scenes.find((s) => s.id === id);
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={scene?.name ?? "Listening scenes"}
      className="tv-menu"
    >
      {open && view && (
        <div className="tv-menu__actions" key={scene?.id ?? "list"}>
          {scene ? (
            <RunMenu view={view} scene={scene} onDone={onClose} />
          ) : (
            <>
              {view.active && (
                <button
                  type="button"
                  className="tv-menu__item"
                  data-tv-default
                  onClick={() => {
                    if (view.active) void restore(view, view.active.id, say).then(onClose);
                  }}
                >
                  Restore settings from before {nameOfScene(view, view.active.id)}
                </button>
              )}
              {view.scenes.map((s, i) => (
                <button
                  key={s.id}
                  type="button"
                  className="tv-menu__item"
                  data-tv-default={(!view.active && i === 0) || undefined}
                  onClick={() => onScene(s.id)}
                >
                  {s.name}
                  {view.active?.id === s.id && ", on"}
                </button>
              ))}
            </>
          )}
        </div>
      )}
    </Dialog>
  );
}

/** Settings: the scenes made in the other apps, to run from the sofa. */
export function TvScenes() {
  const { say } = useTv();
  const { view, error } = useScenes();
  const presets = useEqPresets();
  const [scene, setScene] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  if (!view && !error) return null;
  const active = view?.active;
  return (
    <section className="tv-settings__section" aria-labelledby="tv-scenes-title">
      <h2 id="tv-scenes-title" className="tv-row__title">
        Listening scenes
      </h2>
      {error && <p className="tv-error">{error}</p>}
      {view && !view.scenes.length && (
        <p className="tv-hint">
          Create scenes in Tonearm on a phone or computer signed in to the same account.
        </p>
      )}
      {view && active && (
        <div className="tv-chips">
          <button
            type="button"
            id="tv-scene-restore"
            className="tv-pill"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void restore(view, active.id, say).finally(() => setBusy(false));
            }}
          >
            Restore settings from before {nameOfScene(view, active.id)}
          </button>
        </div>
      )}
      <div className="tv-choices">
        {view?.scenes.map((s) => (
          <button
            key={s.id}
            type="button"
            id={tvId("scene", s.id)}
            className="tv-choice"
            onClick={() => setScene(s.id)}
          >
            <span className="tv-choice__text">
              <span>{s.name}</span>
              <span className="tv-choice__detail">
                {[active?.id === s.id && "On", ...describeScene(s, presets)]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </span>
          </button>
        ))}
      </div>
      <SceneMenu
        open={scene !== null}
        scene={scene}
        onScene={setScene}
        onClose={() => setScene(null)}
      />
    </section>
  );
}

/** Now Playing: the same scenes in a menu. */
export function TvScenesButton() {
  const { view } = useScenes();
  const [open, setOpen] = useState(false);
  const [scene, setScene] = useState<string | null>(null);
  if (!view || (!view.scenes.length && !view.active)) return null;
  return (
    <>
      <button
        type="button"
        id="tv-now-scenes"
        className="tv-pill"
        onClick={() => {
          setScene(null);
          setOpen(true);
        }}
      >
        {view.active ? `${nameOfScene(view, view.active.id)} is on` : "Scenes"}
      </button>
      <SceneMenu open={open} scene={scene} onScene={setScene} onClose={() => setOpen(false)} />
    </>
  );
}
