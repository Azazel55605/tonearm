import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { StrictMode, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import type {
  DownloadEntry,
  DownloadSnapshot,
  DynamicPolicy,
  DynamicPreview,
  DynamicState,
} from "./downloads";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

const { DownloadStore, DownloadsStoreProvider } = await import("./downloads");
const { DownloadsButton, DownloadsProvider, DownloadsScreen, DownloadSettingsSection, statusText } =
  await import("./DownloadsUi");
const { dynamicStatus } = await import("./DynamicDownloads");
const { menuActions } = await import("./ItemMenu");
const { MixScreen } = await import("./You");

beforeAll(() => {
  // jsdom has no modal dialogs; open them plainly so their content is reachable by role.
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
});
afterEach(cleanup);

const account = "test library";
const policy: DynamicPolicy = {
  budgetBytes: 2_000_000_000,
  sources: { favourites: "original", recent: "192" },
  network: "any",
  chargingOnly: false,
  discoveryMode: "forYou",
};
const dynamic = (patch: Partial<DynamicState> = {}): DynamicState => ({
  policy,
  updatedAt: 1,
  blockedBy: null,
  refreshing: false,
  error: null,
  budgetBytes: 2_000_000_000,
  plannedBytes: 0,
  storedBytes: 500_000_000,
  spaceLimited: false,
  freeBytes: 9_000_000_000,
  reserveBytes: 67_108_864,
  ...patch,
});
const rotating = (
  source: NonNullable<DownloadEntry["dynamicSource"]>,
  ids: number[],
  state: DownloadEntry["state"] = "done",
): DownloadEntry => ({
  key: `dynamic:${source}`,
  dynamicSource: source,
  quality: "192",
  kind: "mix",
  title: `Native ${source}`,
  subtitle: "Dynamic downloads",
  artworkId: null,
  seed: source,
  tracks: ids.map((id) => ({ id, title: `Track ${id}`, artist: "Kito & Rhee", bytes: 3_000_000 })),
  state,
  addedAt: 1,
  failure: null,
});
const preview: DynamicPreview = {
  add: [
    { id: 7, title: "Ember", artist: "Pale Fires", bytes: 4e6, source: "recent", quality: "192" },
  ],
  remove: [],
  kept: 5,
  sources: { recent: { tracks: 6, bytes: 24e6 } },
  plannedBytes: 24e6,
  downloadBytes: 4e6,
  reclaimBytes: 0,
  pinnedBytes: 0,
  budgetBytes: 2e9,
  freeBytes: 9e9,
  reserveBytes: 67_108_864,
  spaceLimited: false,
  blockedBy: null,
};

function setup(children: ReactNode, patch: Partial<DownloadSnapshot> = {}) {
  const store = new DownloadStore(account);
  store.receive({ ...store.getSnapshot(), dynamic: dynamic(), ...patch });
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (cmd) =>
    cmd === "downloads_state" ? store.getSnapshot() : undefined,
  );
  render(
    <StrictMode>
      <DownloadsStoreProvider value={store}>
        <DownloadsProvider onManage={() => {}}>{children}</DownloadsProvider>
      </DownloadsStoreProvider>
    </StrictMode>,
  );
  return store;
}
const click = (name: string | RegExp, role = "button") =>
  act(async () => fireEvent.click(screen.getByRole(role, { name })));
const settings = <DownloadSettingsSection android={false} onManage={() => {}} />;
const saved = () =>
  vi
    .mocked(invoke)
    .mock.calls.map(([, args]) => (args as { action?: { kind: string } } | undefined)?.action)
    .filter((a) => a?.kind === "setDynamic" || a?.kind === "clearDynamic");

describe("dynamic download settings", () => {
  it("stays hidden until the app reports it", () => {
    const store = setup(settings);
    expect(screen.getByText("Dynamic downloads · On")).toBeTruthy();
    const older = { ...store.getSnapshot() };
    delete older.dynamic;
    act(() => store.receive(older));
    expect(screen.queryByText(/Dynamic downloads/)).toBeNull();
  });

  it("starts from a safe draft and saves only the enabled sources", async () => {
    setup(settings, { dynamic: dynamic({ policy: null }) });
    expect(screen.queryByRole("button", { name: "Sync downloads now" })).toBeNull();
    await click("Set up dynamic downloads…");
    await click(/^Recently added/, "checkbox");
    await click(/^Discovery/, "checkbox");
    await click("Unheard", "radio");
    expect(saved()).toEqual([]);
    await click("Turn on");
    expect(saved()).toEqual([
      {
        kind: "setDynamic",
        policy: {
          budgetBytes: 2_000_000_000,
          sources: { favourites: "original", discovery: "original" },
          network: "any",
          chargingOnly: false,
          discoveryMode: "unheard",
        },
      },
    ]);
    expect(document.querySelector("dialog[open]")).toBeNull();
  });

  it("needs a source, and a change, before saving", async () => {
    setup(settings);
    expect(screen.getByRole("button", { name: "Sync downloads now" })).toBeTruthy();
    await click("Edit dynamic downloads…");
    const save = () => screen.getByRole<HTMLButtonElement>("button", { name: "Save changes" });
    expect(save().disabled).toBe(true);
    await click(/^Recently added/, "checkbox");
    expect(save().disabled).toBe(false);
    expect(screen.getByText(/can remove automatic copies right away/)).toBeTruthy();
    await click(/^Favourite tracks/, "checkbox");
    expect(screen.getByText("Choose at least one source.")).toBeTruthy();
    expect(save().disabled).toBe(true);
  });

  it("previews on demand and drops the result of an older draft", async () => {
    setup(settings);
    await click("Edit dynamic downloads…");
    let answer!: (p: DynamicPreview) => void;
    vi.mocked(invoke).mockImplementationOnce(() => new Promise((r) => (answer = r as never)));
    await click("Preview changes");
    expect(invoke).toHaveBeenLastCalledWith("downloads_preview_dynamic", { account, policy });
    await click(/^Only while charging/, "checkbox");
    await act(async () => answer(preview));
    expect(screen.queryByText("5 tracks stay as they are")).toBeNull();

    vi.mocked(invoke).mockResolvedValueOnce(preview);
    await click("Preview changes");
    expect(screen.getByText("5 tracks stay as they are")).toBeTruthy();
    expect(screen.getByText("Nothing to remove")).toBeTruthy();
    expect(screen.queryByText("Ember")).toBeNull();
    await click("1 track to download · 4 MB");
    expect(screen.getByText("Ember")).toBeTruthy();
  });

  it("explains a blocked preview, keeps saving possible and reports a failed save", async () => {
    setup(settings);
    await click("Edit dynamic downloads…");
    await click(/^Only while charging/, "checkbox");
    vi.mocked(invoke).mockRejectedValueOnce("Dynamic downloads are waiting (unmetered).");
    await click("Preview changes");
    expect(screen.getByText(/^Connect to an unmetered network/)).toBeTruthy();
    vi.mocked(invoke).mockRejectedValueOnce("The disk is full.");
    await click("Save changes");
    expect(screen.getByRole("alert").textContent).toBe("The disk is full.");
    expect(document.querySelector("dialog[open]")).toBeTruthy();
  });

  it("says what turning off removes, and works without a preview", async () => {
    setup(settings);
    vi.mocked(invoke).mockImplementation(async (cmd) => {
      if (cmd === "downloads_preview_dynamic")
        return { ...preview, remove: preview.add, reclaimBytes: 4e6 };
      return undefined;
    });
    await click("Turn off…");
    expect(screen.getByText(/removes 1 automatic copy \(4 MB\)/)).toBeTruthy();
    await click("Cancel");
    vi.mocked(invoke).mockImplementation(async (cmd) => {
      if (cmd === "downloads_preview_dynamic") throw new Error("Downloads changed.");
      return undefined;
    });
    await click("Turn off…");
    expect(screen.getByText(/removes the automatic copies \(500 MB\)/)).toBeTruthy();
    await click("Turn off");
    expect(saved()).toEqual([{ kind: "clearDynamic" }]);
  });
});

describe("dynamic downloads in lists", () => {
  it("groups rotating rows, turns a source off and keeps one track", async () => {
    setup(<DownloadsScreen onPlay={() => {}} />, {
      entries: [
        rotating("previous", [3]),
        rotating("recent", [1, 2]),
        { ...rotating("recent", [4]), key: "album:1", kind: "album", dynamicSource: undefined },
      ] as DownloadEntry[],
      stored: { 1: 3e6, 2: 3e6, 3: 3e6, 4: 3e6 },
    });
    const group = screen.getByRole("list", { name: "Dynamic downloads" });
    const rows = [...group.children] as [HTMLElement, HTMLElement];
    expect(rows[0].textContent).toContain("Recently added");
    expect(rows[0].textContent).toContain("MP3 · 192 kbps");
    expect(rows[1].textContent).toContain("Previous downloads");
    expect(within(rows[1]).queryByRole("button", { name: /Turn off|Remove/ })).toBeNull();
    expect(screen.getByRole("list", { name: "Downloads" }).children).toHaveLength(1);

    fireEvent.click(within(rows[0]).getByRole("button", { name: "Show tracks" }));
    await click("Keep Track 2 offline");
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "pinDynamic", id: 2 },
    });
    await click("Turn off this source: Recently added");
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "remove", key: "dynamic:recent" },
    });
  });

  it("doesn't look busy while rotation waits for power", () => {
    const store = setup(<DownloadsButton />, {
      entries: [rotating("recent", [1], "waiting")],
      dynamic: dynamic({ blockedBy: "charging" }),
    });
    expect(screen.getByRole("button", { name: "Downloads" })).toBeTruthy();
    expect(dynamicStatus(store.getSnapshot())).toBe("Waiting until this device is charging");
    act(() => store.receive({ ...store.getSnapshot(), dynamic: dynamic() }));
    expect(screen.getByRole("button", { name: "Downloads, 1 downloading" })).toBeTruthy();
  });

  it("counts tracks whose new quality failed", () => {
    const store = setup(null);
    const e = rotating("recent", [1, 2], "failed");
    e.failure = { tracks: 0, reason: "Stopped" };
    e.tracks = e.tracks.map((t) => ({ ...t, replacing: true }));
    expect(statusText(e, store.getSnapshot())).toBe("Couldn't download 2 tracks");
    e.failure.tracks = 1;
    e.tracks = e.tracks.map((t) => ({ ...t, replacing: t.id === 2 }));
    expect(statusText(e, store.getSnapshot())).toBe("Couldn't download 2 tracks");
  });

  it("reports a refresh failure even when all previous downloads finished", () => {
    setup(settings, {
      entries: [rotating("recent", [1])],
      dynamic: dynamic({ error: "The server is scanning." }),
    });
    expect(screen.queryByText("Up to date")).toBeNull();
    expect(screen.getByRole("alert").textContent).toBe("The server is scanning.");
  });

  it("can resume a paused queue after its last entry was removed", async () => {
    setup(<DownloadsButton />, { paused: true, entries: [] });
    await click("Downloads");
    await click("Resume all");
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "setPaused", paused: false },
    });
  });

  it("offers Keep offline for a rotating track, also without the server", async () => {
    const keepOffline = vi.fn(() => Promise.resolve());
    const run = vi.fn((_: string, f: () => Promise<void>) => void f());
    const track = {
      id: 5,
      title: "Ember",
      artist: { id: 1, name: "A" },
      album: { id: 1, name: "B" },
      albumArtist: { id: 1, name: "A" },
      fileSize: 1,
    };
    const actions = (rotates: boolean) =>
      menuActions(
        { kind: "track", track: track as never },
        { keepOffline } as never,
        run,
        () => {},
        { entry: undefined, progress: 0, storedElsewhere: true, rotating: rotates },
        { kind: "offline" } as never,
      ).flat();
    actions(true)
      .find((a) => a.label === "Keep offline")
      ?.onSelect?.();
    expect(keepOffline).toHaveBeenCalledWith(5);
    expect(actions(false).some((a) => a.label === "Keep offline")).toBe(false);
  });

  it("opens a rotating selection offline by its own key", async () => {
    const store = new DownloadStore(account);
    store.receive({ ...store.getSnapshot(), entries: [rotating("recent", [1])] });
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockResolvedValue([]);
    render(
      <DownloadsStoreProvider value={store}>
        <MixScreen
          api={null}
          id="dynamic:recent"
          onPlay={() => {}}
          onSave={() => {}}
          onEdit={() => {}}
          onDelete={() => {}}
        />
      </DownloadsStoreProvider>,
    );
    expect(await screen.findByRole("heading", { name: "Native recent" })).toBeTruthy();
    expect(invoke).toHaveBeenCalledWith("downloads_tracks", { account, key: "dynamic:recent" });
  });
});
