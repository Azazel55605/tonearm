/** Settings → Playback → Listening scenes: the list, its order, and keeping it in sync. */
import { useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Copy,
  Ellipsis,
  Plus,
  SlidersHorizontal,
  Trash2,
  QrCode,
} from "lucide-react";
import {
  Button,
  Dialog,
  EmptyState,
  Glass,
  IconButton,
  ItemMenu,
  type EqPreset,
  type MenuPoint,
} from "@tonearm/design";
import { errorText } from "./bridge";
import { useCardHost } from "./cardHost";
import { useNoticeStore } from "./notices";
import { SceneEditor, SceneSetupEditor } from "./SceneEditor";
import {
  SCENES_MAX,
  SCENE_NAME_LENGTH,
  describeScene,
  describeSetup,
  sameScene,
  sceneStore,
  targetLabels,
  useEqPresets,
  useScenes,
} from "./sceneStore";
import type { Scene, SceneLibrary } from "./scenes";

type Open =
  | { kind: "edit"; scene: Scene; isNew: boolean }
  | { kind: "setup"; scene: Scene }
  | { kind: "delete"; scene: Scene }
  | { kind: "conflict" };

const blank = (): Scene => ({ id: crypto.randomUUID(), name: "", target: "local" });
const copyOf = (scene: Scene): Scene => ({
  ...scene,
  id: crypto.randomUUID(),
  name: `${[...scene.name].slice(0, SCENE_NAME_LENGTH - 5).join("")} copy`,
});

const summary = (scene: Scene, presets?: EqPreset[]) =>
  [targetLabels[scene.target], ...describeScene(scene, presets)].join(" · ");

/** One side of a conflict, with what differs from the other. */
function Version({
  title,
  rows,
  others,
  only,
  presets,
}: {
  title: string;
  rows: Scene[];
  others: Scene[];
  only: string;
  presets: EqPreset[] | undefined;
}) {
  return (
    <section className="app-scene-version">
      <h3 className="ta-label">{title}</h3>
      {rows.length === 0 && <p className="ta-secondary">No scenes</p>}
      <ol>
        {rows.map((s) => {
          const other = others.find((o) => o.id === s.id);
          const mark = !other ? only : sameScene(s, other) ? null : "Different";
          return (
            <li key={s.id}>
              <span className="app-scene-text">
                <strong>{s.name}</strong>
                {mark && <span>{mark}</span>}
                <span className="ta-secondary">{summary(s, presets)}</span>
              </span>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

function Conflict({
  view,
  presets,
  narrow,
  onClose,
}: {
  view: SceneLibrary;
  presets: EqPreset[] | undefined;
  narrow: boolean;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const server = view.conflict?.scenes ?? [];
  const choose = (useServer: boolean) => {
    setBusy(true);
    setError(null);
    sceneStore.sync(view, useServer).then(onClose, (e: unknown) => {
      setError(errorText(e));
      setBusy(false);
    });
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title="Choose which scenes to keep"
      variant={narrow ? "sheet" : "dialog"}
      className="ta-dialog--wide"
    >
      <div className="app-scene-run">
        <p className="ta-secondary">
          Scenes changed here and on another device. The whole list you choose replaces the other
          one, on every device.
        </p>
        <div className="app-scene-versions">
          <Version
            title="On this device"
            rows={view.scenes}
            others={server}
            only="Only here"
            presets={presets}
          />
          <Version
            title="On the server"
            rows={server}
            others={view.scenes}
            only="Only on the server"
            presets={presets}
          />
        </div>
        {error && (
          <p className="app-error" role="alert">
            {error}
          </p>
        )}
        <div className="app-scene-row">
          <Button disabled={busy} onClick={() => choose(false)}>
            Keep this device's list
          </Button>
          <Button disabled={busy} onClick={() => choose(true)}>
            Keep the server's list
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

export function SceneSettings({ narrow }: { narrow: boolean }) {
  const { view, error: unread } = useScenes();
  const presets = useEqPresets();
  const notices = useNoticeStore();
  const cards = useCardHost();
  const [open, setOpen] = useState<Open | null>(null);
  const [menu, setMenu] = useState<{ id: string; at: MenuPoint } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (!view)
    return unread ? (
      <Glass as="section" className="app-scene-settings">
        <h2 className="ta-title">Listening scenes</h2>
        <p role="alert">{unread}</p>
        <div>
          <Button size="sm" onClick={() => void sceneStore.refresh()}>
            Try again
          </Button>
        </div>
      </Glass>
    ) : null;

  const close = () => setOpen(null);
  const work = (action: Promise<unknown>, done?: () => void) => {
    setBusy(true);
    setError(null);
    action.then(done, (e: unknown) => setError(errorText(e))).finally(() => setBusy(false));
  };
  const locked = busy || !!view.conflict;
  // A card runs the scene as the server knows it.
  const synced = view.scope !== "device" && !view.pending && !view.conflict;
  const move = (from: number, by: number) => {
    const rows = [...view.scenes];
    rows.splice(from + by, 0, ...rows.splice(from, 1));
    work(sceneStore.save(view, rows));
  };
  const menuAt = view.scenes.findIndex((s) => s.id === menu?.id);
  const menuScene = view.scenes[menuAt];
  const full = view.scenes.length >= SCENES_MAX;

  return (
    <Glass as="section" className="app-scene-settings">
      <div className="app-scenes__head">
        <h2 className="ta-title">Listening scenes</h2>
        <Button
          size="sm"
          icon={<Plus size={16} />}
          disabled={locked || full}
          onClick={() => setOpen({ kind: "edit", scene: blank(), isNew: true })}
        >
          New scene
        </Button>
      </div>
      <p className="ta-secondary">
        {view.scope === "device"
          ? "Scenes are kept on this device."
          : "Scenes follow your account. Each device keeps its own destinations and schedules."}
        {full && ` You have ${SCENES_MAX} scenes, the most a library can hold.`}
      </p>
      {view.conflict ? (
        <div className="app-scene-row" role="alert">
          <p>
            Scenes changed here and on another device. Editing and automatic runs wait until you
            choose.
          </p>
          <Button size="sm" onClick={() => setOpen({ kind: "conflict" })}>
            Compare lists
          </Button>
        </div>
      ) : (
        view.pending && (
          <p className="ta-secondary" role="status">
            Your latest changes haven't reached the server yet.
          </p>
        )
      )}
      {view.syncError && (
        <div className="app-scene-row">
          <p role="alert">Couldn't sync scenes: {view.syncError}</p>
          <Button size="sm" disabled={busy} onClick={() => work(sceneStore.sync(view))}>
            Sync now
          </Button>
        </div>
      )}
      {(error ?? unread) && (
        <p className="app-error" role="alert">
          {error ?? unread}
        </p>
      )}
      {view.scenes.length === 0 ? (
        <EmptyState
          icon={<SlidersHorizontal size={22} />}
          title="No scenes yet"
          body="A scene sets the volume, sound, lights, ambient sound and sleep timer together."
        />
      ) : (
        <ul className="app-scene-rows" role="list">
          {view.scenes.map((s) => {
            const here = describeSetup(view.bindings[s.id]);
            return (
              <li key={s.id}>
                <span className="app-scene-text">
                  <strong>{s.name}</strong>
                  <span className="ta-secondary">{summary(s, presets)}</span>
                  {here.length > 0 && (
                    <span className="ta-tertiary">On this device: {here.join(" · ")}</span>
                  )}
                </span>
                <span className="app-scene-rows__actions">
                  <Button
                    size="sm"
                    disabled={locked}
                    aria-label={`Edit ${s.name}`}
                    onClick={() => setOpen({ kind: "edit", scene: s, isNew: false })}
                  >
                    Edit
                  </Button>
                  <IconButton
                    label={`More for ${s.name}`}
                    icon={<Ellipsis size={18} />}
                    aria-haspopup="menu"
                    disabled={locked}
                    onClick={(e) => {
                      const box = e.currentTarget.getBoundingClientRect();
                      setMenu({ id: s.id, at: { x: box.left, y: box.bottom, touch: false } });
                    }}
                  />
                </span>
              </li>
            );
          })}
        </ul>
      )}
      <ItemMenu
        open={!!menuScene}
        onClose={() => setMenu(null)}
        title={menuScene?.name ?? ""}
        at={menu?.at ?? null}
        sheet={narrow}
        groups={
          menuScene
            ? [
                [
                  {
                    label: "On this device…",
                    icon: <SlidersHorizontal size={16} />,
                    onSelect: () => setOpen({ kind: "setup", scene: menuScene }),
                  },
                  ...(cards && synced
                    ? [
                        {
                          label: "Make music card…",
                          icon: <QrCode size={16} />,
                          disabled: cards.offline,
                          ...(cards.offline ? { hint: "Needs the server" } : {}),
                          onSelect: () =>
                            cards.make({ type: "scene", id: menuScene.id }, menuScene.name),
                        },
                      ]
                    : []),
                  {
                    label: "Duplicate",
                    icon: <Copy size={16} />,
                    disabled: full,
                    onSelect: () =>
                      setOpen({ kind: "edit", scene: copyOf(menuScene), isNew: true }),
                  },
                ],
                [
                  {
                    label: "Move up",
                    icon: <ArrowUp size={16} />,
                    disabled: menuAt === 0,
                    onSelect: () => move(menuAt, -1),
                  },
                  {
                    label: "Move down",
                    icon: <ArrowDown size={16} />,
                    disabled: menuAt === view.scenes.length - 1,
                    onSelect: () => move(menuAt, 1),
                  },
                ],
                [
                  {
                    label: "Delete…",
                    icon: <Trash2 size={16} />,
                    onSelect: () => setOpen({ kind: "delete", scene: menuScene }),
                  },
                ],
              ]
            : []
        }
      />
      {open?.kind === "edit" && (
        <SceneEditor
          key={open.scene.id}
          view={view}
          scene={open.scene}
          isNew={open.isNew}
          narrow={narrow}
          onClose={close}
          onSaved={(scene, disarmed) => {
            notices?.show({
              id: "scene",
              message: disarmed
                ? `Saved ${scene.name}. Set its schedule and shortcuts again if you still want them.`
                : `Saved ${scene.name}`,
            });
            // Starting on its own is a separate decision, so it gets a separate step.
            setOpen(open.isNew || disarmed ? { kind: "setup", scene } : null);
          }}
        />
      )}
      {open?.kind === "setup" && (
        <SceneSetupEditor
          key={open.scene.id}
          view={view}
          scene={open.scene}
          narrow={narrow}
          onClose={close}
          onSaved={(setup) => {
            const here = describeSetup(setup);
            notices?.show({
              id: "scene",
              message: here.length
                ? `${open.scene.name} on this device: ${here.join(", ")}`
                : `${open.scene.name} runs only when you start it`,
            });
            close();
          }}
        />
      )}
      {open?.kind === "conflict" && view.conflict && (
        <Conflict view={view} presets={presets} narrow={narrow} onClose={close} />
      )}
      <Dialog
        open={open?.kind === "delete"}
        onClose={close}
        title={`Delete ${open?.kind === "delete" ? open.scene.name : "scene"}?`}
      >
        {open?.kind === "delete" && (
          <div className="app-scene-run">
            <p className="ta-secondary">
              {view.active?.id === open.scene.id
                ? "It's on now. You can still restore the settings from before it."
                : view.scope === "device"
                  ? "Its schedule and shortcuts go with it."
                  : "It's deleted on all your devices, with its schedules and shortcuts."}
            </p>
            <div className="app-scene-row">
              <Button
                disabled={locked}
                onClick={() => {
                  const { id } = open.scene;
                  close();
                  work(
                    sceneStore.save(
                      view,
                      view.scenes.filter((s) => s.id !== id),
                    ),
                  );
                }}
              >
                Delete scene
              </Button>
              <Button variant="ghost" onClick={close}>
                Keep it
              </Button>
            </div>
          </div>
        )}
      </Dialog>
    </Glass>
  );
}
