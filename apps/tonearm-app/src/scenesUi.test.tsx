import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ambient, outputs, sound } from "./bridge";
import { NoticeProvider, NoticeStore } from "./notices";
import { LastScene, SceneNotices, ScenesButton, ScenesPanel } from "./SceneControls";
import { SceneSettings } from "./SceneSettings";
import { cleanScene, describeScene, liveSetup, sceneStore, withEndpoint } from "./sceneStore";
import { scenes, type Scene, type SceneLibrary, type ScenePreview } from "./scenes";

const evening: Scene = { id: "evening", name: "Evening", target: "local", volume: 25, ceiling: 40 };
const desk: Scene = { id: "desk", name: "Desk", target: "output", crossfeed: "light" };
let view: SceneLibrary;
let check: ScenePreview;
let changed: () => void;
let failed: (message: string) => void;
let notices: NoticeStore;

beforeEach(() => {
  view = {
    scope: "a",
    version: 3,
    revision: 1,
    scenes: [evening, desk],
    bindings: {},
    pending: false,
    conflict: null,
    syncError: null,
    lastRun: null,
    active: null,
    gain: { level: 100, muted: false },
    shortcuts: false,
  };
  check = {
    ready: true,
    destination: "Headphones",
    issues: [],
    warnings: [],
    playing: false,
    remote: false,
  };
  notices = new NoticeStore();
  const off = () => {};
  vi.spyOn(scenes, "get").mockImplementation(async () => view);
  vi.spyOn(scenes, "preview").mockImplementation(async () => check);
  vi.spyOn(scenes, "outputs").mockResolvedValue([
    { id: "1", name: "USB DAC", key: "usb", trigger: true, direct: true },
    { id: "2", name: "Twin", key: "twin", trigger: true, direct: false },
    { id: "3", name: "Twin", key: "twin", trigger: true, direct: false },
    { id: "4", name: "Unnamed", key: null, trigger: false, direct: false },
  ]);
  vi.spyOn(scenes, "save").mockImplementation(async (_, rows) => {
    view = { ...view, version: view.version + 1, scenes: rows };
    return view;
  });
  vi.spyOn(scenes, "configure").mockImplementation(async (_, id, setup) => {
    view = {
      ...view,
      version: view.version + 1,
      bindings: { ...view.bindings, [id]: setup },
    };
    return view;
  });
  vi.spyOn(scenes, "onChange").mockImplementation(async (cb) => {
    changed = cb;
    return off;
  });
  vi.spyOn(scenes, "onError").mockImplementation(async (cb) => {
    failed = cb;
    return off;
  });
  vi.spyOn(outputs, "onAndroidChange").mockResolvedValue(off);
  vi.spyOn(outputs, "onDesktopChange").mockResolvedValue(off);
  vi.spyOn(sound, "onChange").mockResolvedValue(off);
  vi.spyOn(sound, "get").mockRejectedValue("no sound");
  vi.spyOn(ambient, "get").mockRejectedValue("no sounds");
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const show = (ui: React.ReactNode) =>
  render(
    <NoticeProvider value={notices}>
      <SceneNotices />
      {ui}
    </NoticeProvider>,
  );
const hidden = { hidden: true };
const button = (name: string | RegExp) =>
  screen.findByRole<HTMLButtonElement>("button", { name, ...hidden });
const messages = () => notices.getSnapshot().map((n) => n.message);

describe("Scene rules", () => {
  it("drops what a shared destination can't use", () => {
    const scene = cleanScene({
      ...evening,
      target: "room",
      eq: "off",
      lighting: { mode: "off" },
      ambient: { mode: "source", mix: { rain: 40 } },
      transport: "play",
    });
    expect(scene).toEqual({ ...evening, target: "room", transport: "play" });
    // A soundscape always plays, and zero is a volume.
    expect(
      cleanScene({
        ...evening,
        volume: 0,
        transport: "pause",
        ambient: { mode: "source", mix: { rain: 40 } },
      }),
    ).toEqual({ ...evening, volume: 0, ambient: { mode: "source", mix: { rain: 40 } } });
    expect(describeScene({ ...evening, volume: 0 })).toEqual(["Volume 0%", "At most 40%"]);
  });

  it("drops a passed schedule, and the connection trigger of another output", () => {
    const setup = {
      endpoint: { kind: "output", key: "usb" } as const,
      onConnect: "usb",
      schedule: { kind: "once", atMs: 5 } as const,
    };
    expect(liveSetup(setup, 10)).not.toHaveProperty("schedule");
    expect(withEndpoint(setup, { kind: "output", key: "hdmi" }).onConnect).toBeNull();
    expect(withEndpoint(setup, { kind: "output", key: "usb" }).onConnect).toBe("usb");
  });
});

describe("Running scenes", () => {
  it("previews the saved mapping, then runs once and shows its own error once", async () => {
    const run = vi.spyOn(scenes, "run").mockImplementation(async () => {
      failed("The output changed.");
      throw "The output changed.";
    });
    show(<ScenesPanel narrow={false} onEdit={() => {}} />);
    fireEvent.click(await screen.findByRole("button", { name: "Evening" }));
    const go = await button("Run scene");
    await waitFor(() => expect(go.disabled).toBe(false));
    expect(scenes.preview).toHaveBeenCalledWith(evening, undefined);
    expect(run).not.toHaveBeenCalled();
    fireEvent.click(go);
    fireEvent.click(go);
    expect((await screen.findByRole("alert", hidden)).textContent).toBe("The output changed.");
    act(() => failed("The output changed."));
    expect(run).toHaveBeenCalledTimes(1);
    expect(run.mock.calls[0]?.[0].version).toBe(3);
    expect(messages()).toEqual([]);
    act(() => failed("The scheduled scene was skipped."));
    expect(messages()).toEqual(["The scheduled scene was skipped."]);
  });

  it("maps a missing destination beside the problem, without outputs it can't tell apart", async () => {
    check = {
      ...check,
      ready: false,
      destination: null,
      issues: [{ component: "target", message: "Map this scene first." }],
    };
    show(<ScenesPanel narrow={false} onEdit={() => {}} />);
    fireEvent.click(await screen.findByRole("button", { name: "Desk" }));
    await screen.findByText("Map this scene first.");
    expect((await button("Run scene")).disabled).toBe(true);
    fireEvent.click(
      await screen.findByRole("combobox", { name: /Output on this device/, hidden: true }),
    );
    expect(screen.queryByRole("option", { name: "Twin", hidden: true })).toBeNull();
    check = { ...check, ready: true, issues: [] };
    fireEvent.click(await screen.findByRole("option", { name: "USB DAC", hidden: true }));
    await waitFor(() =>
      expect(scenes.configure).toHaveBeenCalledWith(
        expect.objectContaining({ version: 3 }),
        "desk",
        {
          endpoint: { kind: "output", key: "usb" },
          onConnect: null,
        },
      ),
    );
    // The new mapping is checked before it can run.
    await waitFor(async () => expect((await button("Run scene")).disabled).toBe(false));
  });

  it("keeps Restore for a deleted scene and passes its warnings on", async () => {
    view = { ...view, scenes: [], active: { id: "gone", ceiling: 40 } };
    const restore = vi
      .spyOn(scenes, "restore")
      .mockResolvedValue({ warnings: ["The queue stays as it is."] });
    show(<ScenesButton narrow={false} onEdit={() => {}} />);
    fireEvent.click(await button(/Listening scenes, A deleted scene is on/));
    fireEvent.click(await button(/^Restore/));
    await waitFor(() =>
      expect(messages()).toEqual(["Previous settings restored. The queue stays as it is."]),
    );
    expect(restore).toHaveBeenCalledWith(expect.objectContaining({ scope: "a" }), "gone");
  });

  it("reports a run that happened before the window opened, but not an old one", async () => {
    view = {
      ...view,
      lastRun: {
        id: "evening",
        reason: "shortcut",
        atMs: Date.now() - 5000,
        error: "The output is missing.",
        warnings: [],
      },
    };
    const { unmount } = show(<LastScene />);
    await waitFor(() => expect(messages()).toEqual(["The output is missing."]));
    expect(screen.getByText("Shortcut")).toBeTruthy();
    unmount();
    notices = new NoticeStore();
    view = { ...view, lastRun: view.lastRun && { ...view.lastRun, atMs: Date.now() - 900_000 } };
    show(<LastScene />);
    await screen.findByText("Evening");
    expect(messages()).toEqual([]);
    view = {
      ...view,
      lastRun: { id: "desk", reason: "schedule", atMs: Date.now(), error: null, warnings: [] },
    };
    act(() => changed());
    await waitFor(() => expect(messages()).toEqual(["Desk is on."]));
  });
});

describe("Editing scenes", () => {
  it("saves a scene it can't run here, then asks separately before arming it", async () => {
    check = {
      ...check,
      ready: false,
      issues: [{ component: "volume", message: "No adjustable volume." }],
    };
    show(<SceneSettings narrow />);
    fireEvent.click(await screen.findByRole("button", { name: "New scene" }));
    const save = await button("Save scene");
    expect(save.disabled).toBe(true);
    fireEvent.change(screen.getByRole("textbox", { name: "Name", ...hidden }), {
      target: { value: " Night " },
    });
    // The issue is shown with its section, which stays closed.
    const volume = await button(/^Volume/);
    expect(
      await within(volume.closest("section") ?? volume).findByText("No adjustable volume."),
    ).toBeTruthy();
    fireEvent.click(volume);
    // Phones open one section at a time.
    expect((await button(/^Where it plays/)).getAttribute("aria-expanded")).toBe("false");
    const start = screen.getByRole("radiogroup", { name: "Starting volume", ...hidden });
    fireEvent.click(within(start).getByRole("radio", { name: "Set", ...hidden }));
    fireEvent.click(save);
    await screen.findByText("Night on this device");
    const rows = vi.mocked(scenes.save).mock.calls[0]?.[1];
    expect(rows).toHaveLength(3);
    expect(rows?.[2]).toMatchObject({ name: "Night", target: "local", volume: 25 });
    expect(scenes.configure).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole("radio", { name: "Every week", ...hidden }));
    fireEvent.click(await button("Saturday"));
    fireEvent.click(await button("Sunday"));
    fireEvent.click(await button("Save for this device"));
    await waitFor(() =>
      expect(scenes.configure).toHaveBeenCalledWith(
        expect.objectContaining({ version: 4 }),
        rows?.[2]?.id,
        { schedule: { kind: "weekly", days: [1, 2, 3, 4, 5], minute: 21 * 60 } },
      ),
    );
  });

  it("keeps the saved ceiling when editing the starting volume", async () => {
    show(<SceneSettings narrow />);
    fireEvent.click(await button("Edit Evening"));
    fireEvent.click(await button(/^Volume/));
    const start = screen.getByRole<HTMLInputElement>("slider", { name: "Start at", ...hidden });
    expect(start.max).toBe("40");
    fireEvent.change(start, { target: { value: "92" } });
    fireEvent.click(await button("Save scene"));
    await waitFor(() => expect(scenes.save).toHaveBeenCalledOnce());
    expect(vi.mocked(scenes.save).mock.calls[0]?.[1][0]).toMatchObject({ volume: 40, ceiling: 40 });
  });

  it("can turn off a trigger while the mapped output is unplugged", async () => {
    const endpoint = { kind: "output", key: "missing" } as const;
    view = { ...view, bindings: { desk: { endpoint, onConnect: endpoint.key } } };
    show(<SceneSettings narrow={false} />);
    fireEvent.click(await button("More for Desk"));
    fireEvent.click(await screen.findByRole("menuitem", { name: "On this device…", ...hidden }));
    const box = await screen.findByRole<HTMLInputElement>("checkbox", {
      name: /Run when this output connects/,
      ...hidden,
    });
    expect(box.checked).toBe(true);
    fireEvent.click(box);
    fireEvent.click(await button("Save for this device"));
    await waitFor(() =>
      expect(scenes.configure).toHaveBeenCalledWith(expect.anything(), "desk", { endpoint }),
    );
  });

  it("won't overwrite a scene that changed on another device", async () => {
    show(<SceneSettings narrow={false} />);
    fireEvent.click(await screen.findByRole("button", { name: "Edit Evening" }));
    const name = screen.getByRole<HTMLInputElement>("textbox", { name: "Name", ...hidden });
    fireEvent.change(name, { target: { value: "Late" } });
    view = { ...view, version: 9, scenes: [{ ...evening, volume: 10 }, desk] };
    act(() => changed());
    await screen.findByText("This scene changed on another device.");
    expect((await button("Save scene")).disabled).toBe(true);
    fireEvent.click(await button("Load the new version"));
    expect(name.value).toBe("Evening");
    expect(scenes.save).not.toHaveBeenCalled();
  });

  it("asks before discarding edits", async () => {
    show(<SceneSettings narrow={false} />);
    fireEvent.click(await screen.findByRole("button", { name: "Edit Evening" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Name", ...hidden }), {
      target: { value: "Late" },
    });
    const editor = screen.getByText("Edit Evening").closest("dialog") ?? document.body;
    const close = within(editor).getByRole("button", { name: "Close", ...hidden });
    fireEvent.click(close);
    fireEvent.click(await button("Keep editing"));
    fireEvent.click(close);
    fireEvent.click(await button("Discard changes"));
    expect(screen.queryByRole("textbox", { name: "Name", ...hidden })).toBeNull();
  });

  it("compares both lists before a conflict is settled, and blocks edits until then", async () => {
    view = {
      ...view,
      pending: true,
      conflict: { revision: 2, scenes: [{ ...evening, volume: 10 }] },
    };
    const sync = vi.spyOn(scenes, "sync").mockImplementation(async () => {
      view = { ...view, conflict: null, pending: false };
      return view;
    });
    show(<SceneSettings narrow={false} />);
    expect((await button("New scene")).disabled).toBe(true);
    expect((await button("Edit Evening")).disabled).toBe(true);
    fireEvent.click(await button("Compare lists"));
    expect(screen.getAllByText("Different")).toHaveLength(2);
    expect(screen.getByText("Only here")).toBeTruthy();
    fireEvent.click(await button("Keep the server's list"));
    await waitFor(() => expect(sync).toHaveBeenCalledWith(expect.anything(), true));
    await waitFor(async () => expect((await button("New scene")).disabled).toBe(false));
  });

  it("only lets a scene run on connect when that can't start playback", async () => {
    view = {
      ...view,
      scenes: [desk, { ...desk, id: "loud", name: "Loud", transport: "play" }],
      bindings: { loud: { endpoint: { kind: "output", key: "usb" } } },
    };
    show(<SceneSettings narrow={false} />);
    fireEvent.click(await button("More for Loud"));
    fireEvent.click(await screen.findByRole("menuitem", { name: "On this device…", ...hidden }));
    const box = await screen.findByRole<HTMLInputElement>("checkbox", {
      name: /Run when USB DAC connects/,
      ...hidden,
    });
    expect(box.disabled).toBe(true);
    expect(screen.getByText("Not for scenes that start playback.")).toBeTruthy();
  });

  it("reorders by sending the whole list, and reads again after a stale edit", async () => {
    vi.mocked(scenes.save).mockRejectedValue("Scenes changed. Refresh and try again.");
    show(<SceneSettings narrow={false} />);
    fireEvent.click(await button("More for Desk"));
    const reads = vi.mocked(scenes.get).mock.calls.length;
    fireEvent.click(await screen.findByRole("menuitem", { name: "Move up", ...hidden }));
    await screen.findByText("Scenes changed. Refresh and try again.");
    expect(vi.mocked(scenes.save).mock.calls).toHaveLength(1);
    expect(vi.mocked(scenes.save).mock.calls[0]?.[1].map((s) => s.id)).toEqual(["desk", "evening"]);
    expect(vi.mocked(scenes.get).mock.calls.length).toBe(reads + 1);
    expect(sceneStore.get().view?.scenes[0]?.id).toBe("evening");
  });
});
