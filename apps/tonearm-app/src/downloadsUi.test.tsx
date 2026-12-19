import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DownloadEntry } from "./downloads";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

const { DownloadStore, DownloadsStoreProvider } = await import("./downloads");
const { DownloadsButton, DownloadsProvider, DownloadsScreen, DownloadSettingsSection } =
  await import("./DownloadsUi");

afterEach(cleanup);

/** jsdom has no showModal, so find a dialog by its title. */
function dialogTitled(title: string): HTMLElement {
  const found = [...document.querySelectorAll("dialog")].find((d) =>
    d.textContent?.includes(title),
  );
  if (!(found instanceof HTMLElement)) throw new Error(`no dialog titled ${title}`);
  return found;
}

const account = "test library";
const entry = (
  key: string,
  title: string,
  ids: number[],
  state: DownloadEntry["state"] = "waiting",
): DownloadEntry => ({
  key,
  kind: "album",
  title,
  subtitle: "Kito & Rhee",
  artworkId: null,
  seed: title,
  tracks: ids.map((id) => ({ id, title: `Track ${id}`, artist: "Kito & Rhee", bytes: 3_000_000 })),
  state,
  addedAt: 1,
  failure: state === "failed" ? { tracks: 1, reason: "The server stopped responding." } : null,
});
function setup(children: ReactNode) {
  const store = new DownloadStore(account);
  vi.mocked(invoke).mockClear();
  vi.mocked(invoke).mockImplementation(async (cmd) =>
    cmd === "downloads_state" ? store.getSnapshot() : undefined,
  );
  const onManage = vi.fn();
  render(
    <DownloadsStoreProvider value={store}>
      <DownloadsProvider onManage={onManage}>{children}</DownloadsProvider>
    </DownloadsStoreProvider>,
  );
  return { store, onManage };
}

describe("downloads screens", () => {
  it("says how to download when nothing is", () => {
    setup(<DownloadsScreen />);
    expect(screen.getByText("Nothing downloaded yet")).toBeTruthy();
  });

  it("lists downloads with their state and actions", () => {
    const { store } = setup(<DownloadsScreen />);
    act(() =>
      store.receive({
        ...store.getSnapshot(),
        entries: [
          entry("album:1", "Slow Signal", [1, 2], "downloading"),
          entry("album:2", "Low Orbit", [3], "failed"),
        ],
        partial: { id: 1, bytes: 1_500_000 },
      }),
    );
    expect(screen.getByText("2 MB of 6 MB")).toBeTruthy();
    expect(screen.getByText("Couldn't download 1 track")).toBeTruthy();
    expect(screen.getByText("The server stopped responding.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Pause Slow Signal" }));
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "pause", key: "album:1" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Retry Low Orbit" }));
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "retry", key: "album:2" },
    });
  });

  it("plays saved tracks without calling the library API", async () => {
    const onPlay = vi.fn();
    const { store } = setup(<DownloadsScreen onPlay={onPlay} />);
    act(() =>
      store.receive({
        ...store.getSnapshot(),
        entries: [entry("album:1", "Saved album", [1, 2], "done")],
        stored: { 1: 3000000, 2: 3000000 },
      }),
    );
    const tracks = [
      { id: 1, title: "First" },
      { id: 2, title: "Second" },
    ];
    vi.mocked(invoke).mockResolvedValueOnce(tracks);
    await act(async () =>
      fireEvent.click(screen.getByRole("button", { name: "Play downloaded Saved album" })),
    );
    expect(onPlay).toHaveBeenCalledWith(tracks, 0);
    expect(invoke).toHaveBeenCalledWith("downloads_tracks", { account, key: "album:1" });
    expect(invoke).not.toHaveBeenCalledWith("api_get", expect.anything());
  });

  it("reads every root of the library and asks before downloading it", async () => {
    setup(<DownloadSettingsSection android={false} onManage={() => {}} />);
    const one = { id: 1, title: "First", fileSize: 2_000_000 },
      two = { id: 2, title: "Second", fileSize: 3_000_000 };
    vi.mocked(invoke)
      .mockResolvedValueOnce({
        folders: [
          { rootId: 1, path: "" },
          { rootId: 2, path: "" },
        ],
      })
      .mockResolvedValueOnce([one])
      .mockResolvedValueOnce([one, two]);
    await act(async () =>
      fireEvent.click(screen.getByRole("button", { name: "Download entire library…" })),
    );
    expect(invoke).not.toHaveBeenCalledWith("downloads_action", expect.anything());
    const dialog = dialogTitled("Download the entire library?");
    expect(dialog.textContent).toContain("2 tracks (5 MB)");
    await act(async () =>
      fireEvent.click(
        within(dialog).getByRole("button", { name: "Download library", hidden: true }),
      ),
    );
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: {
        kind: "add",
        info: expect.objectContaining({ key: "library" }),
        tracks: [one, two],
      },
    });
  });

  it("can cancel reading the library, and asks before stopping its download", async () => {
    const { store } = setup(<DownloadSettingsSection android={false} onManage={() => {}} />);
    let answer!: (v: unknown) => void;
    vi.mocked(invoke).mockImplementationOnce(() => new Promise((r) => (answer = r)));
    fireEvent.click(screen.getByRole("button", { name: "Download entire library…" }));
    expect(screen.getByRole("status").textContent).toBe("Reading the library…");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await act(async () => answer({ folders: [] }));
    expect(document.body.textContent).not.toContain("will be saved on this device");
    expect(screen.getByRole("button", { name: "Download entire library…" })).toBeTruthy();

    act(() =>
      store.receive({
        ...store.getSnapshot(),
        entries: [{ ...entry("library", "Entire library", [1], "downloading"), kind: "library" }],
      }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Stop downloading" }));
    expect(invoke).not.toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "remove", key: "library" },
    });
    const dialog = dialogTitled("Stop downloading the library?");
    fireEvent.click(within(dialog).getByRole("button", { name: "Stop and remove", hidden: true }));
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "remove", key: "library" },
    });
  });

  it("asks before removing everything", () => {
    const { store } = setup(<DownloadsScreen />);
    act(() =>
      store.receive({ ...store.getSnapshot(), entries: [entry("album:1", "Slow Signal", [1])] }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Remove all downloads" }));
    expect(store.getSnapshot().entries).toHaveLength(1);
    const dialog = document.querySelector("dialog:last-of-type");
    if (!(dialog instanceof HTMLElement)) throw new Error("no confirmation");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove all", hidden: true }));
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "removeAll" },
    });
  });

  it("the Library button says what's happening and opens the panel", () => {
    const { store, onManage } = setup(<DownloadsButton />);
    act(() =>
      store.receive({ ...store.getSnapshot(), entries: [entry("album:1", "Slow Signal", [1])] }),
    );
    const button = screen.getByRole("button", { name: "Downloads, 1 downloading" });
    fireEvent.click(button);
    const panel = document.querySelector("dialog");
    if (!(panel instanceof HTMLElement)) throw new Error("no panel");
    expect(within(panel).getByText("Slow Signal")).toBeTruthy();
    fireEvent.click(within(panel).getByRole("button", { name: "Manage downloads", hidden: true }));
    expect(onManage).toHaveBeenCalled();
  });

  it("keeps mobile quality, downloads and offline mode independent", async () => {
    setup(<DownloadSettingsSection android onManage={() => {}} />);
    await act(async () => fireEvent.click(screen.getByRole("checkbox", { name: /^Offline mode/ })));
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "setOffline", value: true },
    });
    fireEvent.click(screen.getByRole("combobox", { name: "Mobile data quality" }));
    await act(async () => fireEvent.click(screen.getByRole("option", { name: "MP3 · 192 kbps" })));
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "setQuality", target: "mobile", quality: "192" },
    });
    fireEvent.click(screen.getByRole("combobox", { name: "Download quality" }));
    await act(async () => fireEvent.click(screen.getByRole("option", { name: "MP3 · 320 kbps" })));
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "setQuality", target: "download", quality: "320" },
    });
  });

  it("sets a storage limit", () => {
    setup(<DownloadSettingsSection android={false} onManage={() => {}} />);
    expect(screen.queryByText("Download over Wi-Fi only")).toBeNull();
    fireEvent.click(screen.getByRole("combobox", { name: "Storage limit" }));
    fireEvent.click(screen.getByRole("option", { name: "10 GB" }));
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account,
      action: { kind: "setLimit", bytes: 10_000_000_000 },
    });
  });
});
