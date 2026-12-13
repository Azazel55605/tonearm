import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { ReceiverStatus } from "@tonearm/design";
import type { ReceiverEntry as Entry, Receivers } from "./Receivers";
import type { CastRoute as Route } from "./useCastPlayer";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));

const { ReceiverPage, ReceiversScreen, sortReceivers, useReceivers } = await import("./Receivers");
const { cast } = await import("./castBridge");
const { OutputHub } = await import("./screens");

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function entry(name: string, status: ReceiverStatus, extra: Partial<Entry> = {}): Entry {
  return {
    target: {
      kind: "shared",
      id: name.length,
      device: { id: name, name, protocol: "chromecast", address: "192.0.2.1:8009" },
    },
    status,
    checked: true,
    lastSeen: null,
    connected: false,
    source: "server",
    ...extra,
  };
}

function route(): Route {
  return {
    target: null,
    busy: false,
    volume: 40,
    choose: vi.fn(() => Promise.resolve()),
    leave: vi.fn(() => Promise.resolve()),
    stop: vi.fn(),
    setVolume: vi.fn(),
  } as unknown as Route;
}

const receivers = { check: vi.fn(() => Promise.resolve()) } as unknown as Receivers;

function page(e: Entry, r = route()) {
  render(<ReceiverPage entry={e} route={r} receivers={receivers} queue={null} nowPlaying={null} />);
  return r;
}

describe("receivers list", () => {
  it("lets a server admin save an app-discovered address and shows the verified server entry", async () => {
    const device = {
      id: "upnp:console",
      name: "Xbox",
      protocol: "upnp" as const,
      address: "http://192.0.2.1:10243/unique/description.xml",
    };
    const saved = {
      id: 8,
      device,
      active: false,
      status: "available" as const,
      checkedAt: 1,
      lastSeen: 1,
    };
    let finishPoll!: (rows: (typeof saved)[]) => void;
    vi.spyOn(cast, "saved")
      .mockResolvedValueOnce([])
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            finishPoll = resolve;
          }),
      );
    vi.spyOn(cast, "discover").mockResolvedValue([device]);
    vi.spyOn(cast, "check").mockResolvedValue(["available", null]);
    const register = vi
      .spyOn(cast, "save")
      .mockRejectedValueOnce("The server could not reach the console.")
      .mockResolvedValue(saved);
    const player = route();
    function List({ admin, watch }: { admin: boolean; watch: boolean }) {
      const state = useReceivers(player, watch);
      return <ReceiversScreen canManage={admin} receivers={state} onOpen={() => {}} />;
    }

    const { rerender } = render(<List admin={false} watch />);
    fireEvent.click(screen.getByRole("button", { name: "Scan this network" }));
    await screen.findByText(/From this app/);
    expect(screen.queryByRole("button", { name: "Save Xbox to server" })).toBeNull();
    rerender(<List admin watch={false} />);
    rerender(<List admin watch />);
    fireEvent.click(screen.getByRole("button", { name: "Save Xbox to server" }));
    await screen.findByText("The server could not reach the console.");
    fireEvent.click(screen.getByRole("button", { name: "Save Xbox to server" }));
    await screen.findByText(/Via server/);
    await act(async () => finishPoll([]));
    expect(register).toHaveBeenCalledWith(device);
    expect(screen.getAllByText("Xbox")).toHaveLength(1);
    expect(screen.queryByText(/From this app/)).toBeNull();
    expect(screen.queryByRole("button", { name: "Save Xbox to server" })).toBeNull();
    expect(player.choose).not.toHaveBeenCalled();
  });

  it("puts the connected receiver first and offline ones last", () => {
    const sorted = sortReceivers([
      entry("Offline", "offline"),
      entry("Busy", "busy"),
      entry("Free", "available"),
      entry("Mine", "available", { connected: true }),
      entry("Session", "playing"),
      entry("New", "unknown"),
    ]).map((e) => e.target.device.name);
    expect(sorted).toEqual(["Mine", "Session", "Free", "Busy", "New", "Offline"]);
  });
});

describe("receiver page", () => {
  it("offers Play here when the receiver is free", () => {
    const r = page(entry("Kitchen", "available"));
    fireEvent.click(screen.getByRole("button", { name: "Play here" }));
    expect(r.choose).toHaveBeenCalled();
  });

  it("offers Join when a Tonearm session is playing", () => {
    page(entry("Kitchen", "playing"));
    expect(screen.getByRole("button", { name: "Join" })).toBeTruthy();
  });

  it("asks before taking over a receiver another app is using", () => {
    const r = page(entry("Living room", "busy"));
    fireEvent.click(screen.getByRole("button", { name: "Take over" }));
    expect(r.choose).not.toHaveBeenCalled();
    expect(screen.getByText(/This stops what is playing on Living room/)).toBeTruthy();
    const dialog = document.querySelector("dialog");
    if (!dialog) throw new Error("no confirmation");
    fireEvent.click(within(dialog).getByRole("button", { name: "Take over", hidden: true }));
    expect(r.choose).toHaveBeenCalled();
  });

  it("offers Check again for an offline receiver", () => {
    page(entry("Garage", "offline"));
    expect(screen.queryByRole("button", { name: "Play here" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Check again" }));
    expect(receivers.check).toHaveBeenCalled();
  });

  it("is a remote while connected", () => {
    const r = page(entry("Kitchen", "playing", { connected: true }));
    expect(screen.getByRole("slider", { name: "Receiver volume" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    expect(r.leave).toHaveBeenCalled();
  });
});

describe("output chooser", () => {
  it("separates this device from receivers", () => {
    const onReceivers = vi.fn();
    render(
      <OutputHub
        outputName="HD-Audio Generic"
        receiversText="2 available"
        onDevice={() => {}}
        onReceivers={onReceivers}
      />,
    );
    expect(screen.getByText("HD-Audio Generic")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Receivers/ }));
    expect(onReceivers).toHaveBeenCalled();
  });
});

it("joins the Sonos coordinator from a member and controls the member separately", async () => {
  const makeRoom = (id: string, name: string, status: ReceiverStatus) =>
    entry(name, status, {
      info: {
        model: "SYMFONISK",
        volume: 33,
        muted: false,
        video: [],
        audio: ["audio/flac"],
        nextUri: false,
        hevc: false,
        sonos: {
          id,
          name,
          members: ["Kitchen", "Study"],
          coordinator: "a",
          groupVolume: null,
          groupMuted: null,
        },
      },
    });
  const kitchen = makeRoom("a", "Kitchen", "playing");
  const study = makeRoom("b", "Study", "busy");
  const player = route();
  const room = vi.fn().mockResolvedValue(undefined);
  render(
    <ReceiverPage
      entry={study}
      route={player}
      receivers={{ ...receivers, entries: [kitchen, study], room }}
      queue={null}
      nowPlaying={null}
    />,
  );
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Join" }));
  });
  expect(player.choose).toHaveBeenCalledWith(kitchen.target);
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Mute room" }));
  });
  expect(room).toHaveBeenCalledWith(study, { type: "mute", muted: true });
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Leave group" }));
  });
  expect(room).toHaveBeenCalledWith(study, { type: "leave" });
});
