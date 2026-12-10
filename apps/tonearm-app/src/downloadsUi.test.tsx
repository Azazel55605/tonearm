import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import type { Track } from "./bridge";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

const { DownloadStore, DownloadsStoreProvider } = await import("./downloads");
const { DownloadsButton, DownloadsProvider, DownloadsScreen, DownloadSettingsSection } =
  await import("./Downloads");

afterEach(cleanup);

const MB = 1_000_000;
const track = (id: number) =>
  ({ id, title: `Track ${id}`, artist: { id: 1, name: "Kito & Rhee" }, fileSize: 3 * MB }) as Track;
const info = (key: string, title: string) =>
  ({ key, kind: "album", title, subtitle: "Kito & Rhee", artworkId: null, seed: title }) as const;

function setup(children: ReactNode) {
  const store = new DownloadStore(null, false);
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
    act(() => void store.add(info("album:1", "Slow Signal"), [track(1), track(2)]));
    act(() => void store.add(info("album:2", "Low Orbit"), [track(3)]));
    act(() => void store.tick(250));
    act(() => void store.fail("album:2", 1, "The server stopped responding."));
    expect(screen.getByText("2 MB of 6 MB")).toBeTruthy();
    expect(screen.getByText("Couldn't download 1 track")).toBeTruthy();
    expect(screen.getByText("The server stopped responding.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Pause Slow Signal" }));
    expect(store.entry("album:1")?.state).toBe("paused");
    fireEvent.click(screen.getByRole("button", { name: "Retry Low Orbit" }));
    expect(store.entry("album:2")?.state).toBe("waiting");
  });

  it("asks before removing everything", () => {
    const { store } = setup(<DownloadsScreen />);
    act(() => void store.add(info("album:1", "Slow Signal"), [track(1)]));
    act(() => void store.tick(1000));
    fireEvent.click(screen.getByRole("button", { name: "Remove all downloads" }));
    expect(store.getSnapshot().entries).toHaveLength(1);
    const dialog = document.querySelector("dialog:last-of-type");
    if (!(dialog instanceof HTMLElement)) throw new Error("no confirmation");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove all", hidden: true }));
    expect(store.getSnapshot().entries).toHaveLength(0);
  });

  it("the Library button says what's happening and opens the panel", () => {
    const { store, onManage } = setup(<DownloadsButton />);
    act(() => void store.add(info("album:1", "Slow Signal"), [track(1)]));
    const button = screen.getByRole("button", { name: "Downloads, 1 downloading" });
    fireEvent.click(button);
    const panel = document.querySelector("dialog");
    if (!(panel instanceof HTMLElement)) throw new Error("no panel");
    expect(within(panel).getByText("Slow Signal")).toBeTruthy();
    fireEvent.click(within(panel).getByRole("button", { name: "Manage downloads", hidden: true }));
    expect(onManage).toHaveBeenCalled();
  });

  it("sets a storage limit", () => {
    const { store } = setup(<DownloadSettingsSection android={false} onManage={() => {}} />);
    expect(screen.queryByText("Download over Wi-Fi only")).toBeNull();
    fireEvent.click(screen.getByRole("combobox", { name: "Storage limit" }));
    fireEvent.click(screen.getByRole("option", { name: "10 GB" }));
    expect(store.getSnapshot().settings.limitBytes).toBe(10_000_000_000);
  });
});
