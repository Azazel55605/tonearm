import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke, Channel: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));

const { readSetup, saveSetup, SetupGuide, Welcome } = await import("./Setup");
const { AboutSection, VersionNotices } = await import("./About");
const { firstTime, mismatch, updateText } = await import("./versions");
const { DeviceStore, DeviceStoreProvider } = await import("./device");
const { ConnectionMonitor, ConnectionProvider } = await import("./connection");
const { NoticeProvider, NoticeStore } = await import("./notices");

const off = {
  enabled: false,
  current: "0.2.0",
  available: null as string | null,
  url: "https://github.com/Azazel55605/tonearm/releases/",
  checked: false,
};
let updates: typeof off;
let tracks: number;
let server: string;
let selected: string;

beforeEach(() => {
  localStorage.clear();
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  updates = { ...off };
  tracks = 0;
  server = "0.2.3";
  selected = "speakers";
  HTMLDialogElement.prototype.showModal ??= () => undefined;
  invoke.mockImplementation((command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "app_info":
        return Promise.resolve({ version: "0.2.0", os: "linux" });
      case "server_version":
        return Promise.resolve(server);
      case "updates_get":
        return Promise.resolve({ ...updates });
      case "updates_set":
        updates.enabled = args?.enabled as boolean;
        return Promise.resolve(null);
      case "local_state":
        return Promise.resolve({
          folders: tracks
            ? [{ id: 1, name: "Music", location: "/music", trackCount: tracks, scanning: false }]
            : [],
          scan: null,
        });
      case "output_devices":
        return Promise.resolve({
          devices: [
            { id: "speakers", name: "Speakers", direct: false },
            { id: "dac", name: "USB DAC", direct: true },
          ],
          selected,
        });
      case "output_select":
        selected = args?.id as string;
        return Promise.resolve(null);
      default:
        return Promise.resolve(null);
    }
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  invoke.mockReset();
});

describe("versions", () => {
  it("compares releases and ignores patch versions", () => {
    expect(mismatch("0.2.0", "0.2.7")).toBeNull();
    expect(mismatch("0.2.0-beta.1", "0.2.0")).toBeNull();
    expect(mismatch("0.2.0", "0.1.5")).toMatch(/server is older.*Update the server/);
    expect(mismatch("0.9.0", "0.10.0")).toMatch(/app is older.*Update the app/);
    expect(mismatch("0.9.0", "1.0.0")).toMatch(/app is older/);
    expect(mismatch("dev", "0.2.0")).toBeNull();
  });

  it("says each thing once, also after a restart", () => {
    expect(firstTime("a")).toBe(true);
    expect(firstTime("a")).toBe(false);
    expect(firstTime("b")).toBe(true);
    localStorage.setItem("tonearm.versions.told", "{broken");
    expect(firstTime("a")).toBe(true);
  });

  it("says nothing about updates while they're off", () => {
    expect(updateText({ ...off, available: "0.3.0" }, false)).toBeNull();
    expect(updateText({ ...off, enabled: true }, false)).toBeNull();
    expect(updateText({ ...off, enabled: true, checked: true }, false)).toMatch(/newest/);
  });
});

async function online() {
  const monitor = new ConnectionMonitor(() => Promise.resolve("online" as never));
  await monitor.tryNow();
  return monitor;
}

describe("version notices", () => {
  const show = async () => {
    const store = new NoticeStore();
    const onDetails = vi.fn();
    const monitor = await online();
    const view = render(
      <NoticeProvider value={store}>
        <ConnectionProvider value={monitor}>
          <VersionNotices onDetails={onDetails} />
        </ConnectionProvider>
      </NoticeProvider>,
    );
    return { store, onDetails, view };
  };

  it("warns once about an older server and leads to the details", async () => {
    server = "0.1.5";
    const { store, onDetails, view } = await show();
    await waitFor(() => expect(store.getSnapshot()).toHaveLength(1));
    const [notice] = store.getSnapshot();
    expect(notice?.message).toMatch(/server is older/);
    notice?.action?.onSelect();
    expect(onDetails).toHaveBeenCalled();
    view.unmount();
    const again = await show();
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("server_version"));
    expect(again.store.getSnapshot()).toHaveLength(0);
  });

  it("stays quiet when everything fits, and names a new version", async () => {
    updates = { ...off, enabled: true, available: "0.3.0" };
    const { store } = await show();
    await waitFor(() => expect(store.getSnapshot()).toHaveLength(1));
    expect(store.getSnapshot()[0]?.message).toBe("Tonearm 0.3.0 is available.");
  });
});

describe("About", () => {
  it("turns update news on and opens the release", async () => {
    updates.available = "0.3.0";
    updates.url += "tag/v0.3.0";
    render(<AboutSection onSetup={() => undefined} />);
    const choice = await screen.findByRole<HTMLInputElement>("checkbox", {
      name: /Tell me about new versions/,
    });
    await waitFor(() => expect(choice.disabled).toBe(false));
    expect(choice.checked).toBe(false);
    expect(screen.queryByText(/is available/)).toBeNull();
    fireEvent.click(choice);
    expect(await screen.findByText("Tonearm 0.3.0 is available.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Open download page" }));
    expect(invoke).toHaveBeenCalledWith("open_link", { url: updates.url });
  });
});

describe("first start", () => {
  it("welcomes new installs only, until setup is finished", () => {
    expect(readSetup()).toBe("welcome");
    // Closed without choosing: the question comes back.
    expect(readSetup()).toBe("welcome");
    saveSetup("done");
    expect(readSetup()).toBe("done");
    localStorage.clear();
    localStorage.setItem("tonearm.deviceOnly", "true");
    expect(readSetup()).toBe("done");
  });

  it("offers a server, this device or skipping", () => {
    const pick = { onServer: vi.fn(), onDevice: vi.fn(), onSkip: vi.fn() };
    render(<Welcome {...pick} />);
    fireEvent.click(screen.getByRole("button", { name: /On a Tonearm server/ }));
    fireEvent.click(screen.getByRole("button", { name: /On this device/ }));
    fireEvent.click(screen.getByRole("button", { name: "Skip setup" }));
    for (const fn of Object.values(pick)) expect(fn).toHaveBeenCalledTimes(1);
  });

  const guide = async (device: boolean) => {
    const store = new DeviceStore();
    await store.refresh();
    const on = { onOutput: vi.fn(), onShuffle: vi.fn(), onAmbient: vi.fn(), onClose: vi.fn() };
    render(
      <DeviceStoreProvider value={store}>
        <SetupGuide device={device} narrow={false} {...on} />
      </DeviceStoreProvider>,
    );
    return on;
  };
  const press = (name: string) =>
    fireEvent.click(screen.getByRole("button", { name, hidden: true }));

  it("goes from a folder to an output to playing", async () => {
    tracks = 12;
    const on = await guide(true);
    expect(screen.getByText("Step 1 of 3")).toBeTruthy();
    expect(screen.getByText("12 tracks found.")).toBeTruthy();
    press("Continue");
    fireEvent.click(await screen.findByRole("button", { name: /USB DAC/, hidden: true }));
    await waitFor(() => expect(on.onOutput).toHaveBeenCalled());
    expect(selected).toBe("dac");
    press("Continue");
    press("Shuffle my library");
    expect(on.onShuffle).toHaveBeenCalled();
    expect(on.onClose).toHaveBeenCalled();
  });

  it("doesn't offer to shuffle an empty library", async () => {
    await guide(true);
    press("Continue");
    press("Continue");
    expect(screen.queryByRole("button", { name: "Shuffle my library", hidden: true })).toBeNull();
    expect(screen.getByRole("button", { name: "Play ambient sound", hidden: true })).toBeTruthy();
  });

  it("starts with the output when a server holds the music, and can be skipped", async () => {
    const on = await guide(false);
    expect(screen.getByText("Step 1 of 2")).toBeTruthy();
    press("Skip setup");
    expect(on.onClose).toHaveBeenCalled();
  });
});
