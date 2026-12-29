import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { SendspinDirectory } from "@tonearm/design";
import { ConnectPlayerScreen, ConnectScreen } from "./Connect";
import { connect, type Directory } from "./connectBridge";
import { SyncReceiver, receiverText } from "./Sendspin";
import { sendspin, type ReceiverStatus } from "./sendspinBridge";
import type { CastRoute } from "./useCastPlayer";
import type { VolumeModel } from "./useVolume";

const groupId = `spin-${"g".repeat(43)}`;
const directory: SendspinDirectory = {
  serverId: "s",
  pending: [],
  players: [
    {
      id: "p1",
      name: "Desk",
      kind: "browser",
      groupId,
      groupName: "Downstairs",
      online: true,
      fallback: false,
      volume: 80,
      muted: false,
      delayMs: 0,
    },
  ],
};
const peers: Directory = {
  players: [
    {
      id: groupId,
      name: "Downstairs",
      mine: true,
      here: false,
      current: null,
      state: "stopped",
      output: "Sendspin",
      outputs: [],
    },
  ],
  resume: null,
  schedules: [],
};

function route(track: object = {}, target: unknown = null) {
  return {
    connect: {
      details: { output: "", outputs: [], presets: [], sound: {}, signalPath: null },
      tracks: [{ id: 3, title: "Test music", ...track }],
      index: 0,
      error: null,
      move: vi.fn().mockResolvedValue(undefined),
    },
    target,
    busy: false,
    hasDeviceQueue: false,
    choose: vi.fn().mockResolvedValue(undefined),
    leave: vi.fn().mockResolvedValue(undefined),
  } as unknown as CastRoute;
}
const target = { kind: "connect", id: groupId, device: { id: groupId, name: "Downstairs" } };

beforeEach(() => {
  vi.spyOn(connect, "list").mockResolvedValue(peers);
  vi.spyOn(sendspin, "list").mockResolvedValue(directory);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("synchronized groups in Tonearm Connect", () => {
  it("lists a group as Sendspin and opens it from Manage players", async () => {
    const open = vi.fn();
    render(
      <ConnectScreen route={route()} narrow={false} onOpen={open} serverUrl="http://nas:8350" />,
    );
    expect(await screen.findByText("Sendspin")).toBeTruthy();
    expect(sendspin.list).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Manage players" }));
    fireEvent.click(await screen.findByRole("button", { name: "Open Downstairs", hidden: true }));
    expect(open).toHaveBeenCalledWith(groupId);
  });

  it("hides management without a connection", async () => {
    render(<ConnectScreen route={route()} narrow={false} onOpen={vi.fn()} />);
    await screen.findByText("Sendspin");
    expect(screen.queryByRole("button", { name: "Manage players" })).toBeNull();
  });

  it("moves a server queue to a group, but not streams", async () => {
    const r = route();
    const { unmount } = render(<ConnectPlayerScreen id={groupId} route={r} />);
    fireEvent.click(await screen.findByRole("button", { name: "Move my queue here" }));
    await waitFor(() => expect(r.connect.move).toHaveBeenCalledWith(target));
    unmount();
    render(<ConnectPlayerScreen id={groupId} route={route({ provider: { id: "x" } })} />);
    await screen.findByRole("button", { name: "Connect" });
    expect(screen.queryByRole("button", { name: "Move my queue here" })).toBeNull();
  });

  it("shows members and the group volume instead of output and sound", async () => {
    const onLevel = vi.fn();
    const volume = { level: 100, muted: false, disabled: false, onLevel } as unknown as VolumeModel;
    render(<ConnectPlayerScreen id={groupId} route={route({}, target)} volume={volume} />);
    expect(await screen.findByRole("slider", { name: "Volume of Desk" })).toBeTruthy();
    fireEvent.change(screen.getByRole("slider", { name: "Group volume" }), {
      target: { value: "50" },
    });
    expect(onLevel).toHaveBeenCalledWith(50);
    expect(screen.queryByLabelText("Output")).toBeNull();
  });
});

describe("receiving on this device", () => {
  const off: ReceiverStatus = {
    enabled: false,
    name: "",
    clientId: null,
    connected: false,
    playing: false,
    groupId: null,
    group: null,
    title: null,
    artist: null,
    volume: 80,
    output: null,
    error: null,
  };

  it("turns on under the device's name, follows events and shows a problem", async () => {
    let emit: (s: ReceiverStatus) => void = () => {};
    const stop = vi.fn();
    vi.spyOn(sendspin, "onChange").mockImplementation((cb) => {
      emit = cb;
      return Promise.resolve(stop);
    });
    vi.spyOn(sendspin, "receiver").mockResolvedValue(off);
    vi.spyOn(connect, "settings").mockResolvedValue({
      name: "Studio",
      enabled: false,
      shared: false,
      endAction: "stop",
    });
    const on = { ...off, enabled: true, name: "Studio" };
    const configure = vi.spyOn(sendspin, "configure").mockResolvedValue(on);
    const { unmount } = render(<SyncReceiver />);
    await screen.findByDisplayValue("Studio");
    fireEvent.click(screen.getByRole("checkbox", { name: /Receive synchronized audio/ }));
    expect(await screen.findByText("Connecting…")).toBeTruthy();
    expect(configure).toHaveBeenCalledWith(true, "Studio");
    act(() => emit({ ...on, connected: true, playing: true, group: "Studio", title: "Song" }));
    expect(screen.getByText("Playing Song in Studio")).toBeTruthy();
    act(() => emit({ ...on, error: "Disconnected. Reconnecting…" }));
    expect(screen.getByRole("alert").textContent).toContain("Reconnecting");
    unmount();
    await waitFor(() => expect(stop).toHaveBeenCalled());
  });

  it("describes an idle group", () => {
    expect(receiverText({ ...off, enabled: true, connected: true, group: "Den" })).toBe(
      "Ready in Den",
    );
  });
});
