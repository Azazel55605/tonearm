import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ServerInfo } from "./bridge";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

const { ConnectionMonitor, ConnectionProvider } = await import("./connection");
const { DeviceStore, DeviceStoreProvider } = await import("./device");
const {
  AccountFooter,
  ConnectionPill,
  DeviceFoldersSection,
  SourcePicker,
  retryText,
  lastSeenText,
} = await import("./SourcesUi");

/** jsdom has no matchMedia: a full-width window unless a test narrows it. */
function windowWidth(rail: boolean) {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: rail && query.includes("max-width: 1100px"),
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
}
beforeEach(() => windowWidth(false));
afterEach(() => {
  cleanup();
  vi.mocked(invoke).mockReset();
  vi.unstubAllGlobals();
});

const info: ServerInfo = {
  url: "http://nas.local:8350",
  username: "listener",
  role: "user",
  checkCertificate: true,
};

async function offlineMonitor() {
  const check = vi.fn(() => Promise.resolve("offline" as const));
  const monitor = new ConnectionMonitor(check);
  await monitor.tryNow();
  return { monitor, check };
}

const withMonitor = (monitor: InstanceType<typeof ConnectionMonitor>, ui: ReactNode) => (
  <ConnectionProvider value={monitor}>{ui}</ConnectionProvider>
);

describe("connection status", () => {
  it("shows the offline state in the desktop footer and checks again on Try now", async () => {
    const { monitor, check } = await offlineMonitor();
    render(
      withMonitor(
        monitor,
        <AccountFooter info={info} onDisconnect={vi.fn()} onConnect={vi.fn()} />,
      ),
    );
    expect(screen.getByRole("status").textContent).toContain("Offline · showing downloads");
    expect(screen.getByText(/Trying again in \d+ s/)).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Try now" }));
      await Promise.resolve();
    });
    expect(check).toHaveBeenCalledTimes(2);
  });

  it("keeps the footer's actions as icons in a mid-size window", async () => {
    windowWidth(true);
    const { monitor, check } = await offlineMonitor();
    const onDisconnect = vi.fn();
    render(
      withMonitor(
        monitor,
        <AccountFooter info={info} onDisconnect={onDisconnect} onConnect={vi.fn()} />,
      ),
    );
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /^Offline · showing downloads/ }));
      await Promise.resolve();
    });
    expect(check).toHaveBeenCalledTimes(2);
    fireEvent.click(screen.getByRole("button", { name: /^Disconnect from nas\.local:8350/ }));
    expect(onDisconnect).toHaveBeenCalled();
  });

  it("offers to connect when the app is used without a server", () => {
    const onConnect = vi.fn();
    render(<AccountFooter info={null} onDisconnect={vi.fn()} onConnect={onConnect} />);
    fireEvent.click(screen.getByRole("button", { name: "Connect to a server" }));
    expect(onConnect).toHaveBeenCalled();
  });

  it("shows the phone pill only while offline", async () => {
    const online = new ConnectionMonitor(() => Promise.resolve("online"));
    await online.tryNow();
    const { unmount } = render(
      withMonitor(
        online,
        <ConnectionPill info={info} onDisconnect={vi.fn()} onSettings={vi.fn()} />,
      ),
    );
    expect(screen.queryByRole("button", { name: "Offline" })).toBeNull();
    unmount();
    const { monitor } = await offlineMonitor();
    render(
      withMonitor(
        monitor,
        <ConnectionPill info={info} onDisconnect={vi.fn()} onSettings={vi.fn()} />,
      ),
    );
    fireEvent.click(screen.getByRole("button", { name: "Offline" }));
    expect(screen.getByText(/Can't reach nas.local:8350/)).toBeTruthy();
  });

  it("words the countdown and the last answer", () => {
    const base = { status: "offline" as const, checking: false, lastSeen: null };
    expect(retryText({ ...base, nextCheck: 20_000 }, 0)).toBe("Trying again in 20 s");
    expect(retryText({ ...base, nextCheck: 60_000 }, 0)).toBe("Trying again in 1 min");
    expect(retryText({ ...base, checking: true, nextCheck: null }, 0)).toBe("Checking…");
    expect(lastSeenText(null, 0)).toBe("Not reached since the app started");
    expect(lastSeenText(0, 5 * 60_000)).toBe("Last reached 5 min ago");
  });
});

describe("source picker", () => {
  it("marks the chosen source and switches", () => {
    const onChange = vi.fn();
    render(<SourcePicker value="server" onChange={onChange} />);
    expect(screen.getByRole("button", { name: "Server" }).getAttribute("aria-pressed")).toBe(
      "true",
    );
    fireEvent.click(screen.getByRole("button", { name: "This device" }));
    expect(onChange).toHaveBeenCalledWith("device");
  });
});

describe("music on this device", () => {
  it("lists folders and asks the native side to rescan or add", async () => {
    vi.mocked(invoke).mockImplementation(async (cmd) =>
      cmd === "local_state"
        ? {
            folders: [
              {
                id: 2,
                name: "Music",
                location: "/home/listener/Music",
                trackCount: 1204,
                scannedAt: null,
                scanning: false,
                issueCount: 1,
                issues: [{ path: "Records/02.flac", message: "Missing FLAC header" }],
              },
            ],
            scan: null,
          }
        : undefined,
    );
    const store = new DeviceStore();
    await store.refresh();
    render(
      <DeviceStoreProvider value={store}>
        <DeviceFoldersSection />
      </DeviceStoreProvider>,
    );
    expect(screen.getByText("1 folder · 1,204 tracks")).toBeTruthy();
    const details = screen.getByText("Couldn’t read 1 file");
    fireEvent.click(details);
    expect(screen.getByText("Records/02.flac")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Scan Music again" }));
      fireEvent.click(screen.getByRole("button", { name: "Add folder" }));
      await Promise.resolve();
    });
    expect(invoke).toHaveBeenCalledWith("local_action", { action: { kind: "rescan", id: 2 } });
    expect(invoke).toHaveBeenCalledWith("local_action", { action: { kind: "addFolder" } });
  });
});
