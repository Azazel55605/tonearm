import { afterEach, describe, it, expect, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import {
  ConnectPlayerScreen,
  ConnectPreferences,
  ConnectScreen,
  QueueEndSetting,
  alarmTime,
  startedElsewhere,
} from "./Connect";
import { connect, type Directory } from "./connectBridge";
import type { CastRoute } from "./useCastPlayer";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});
const directory: Directory = {
  players: [
    {
      id: "studio",
      name: "Studio",
      mine: true,
      here: true,
      current: 3,
      state: "playing",
      output: "dac",
      outputs: [{ id: "dac", name: "USB" }],
    },
    {
      id: "kitchen",
      name: "Kitchen",
      mine: false,
      here: false,
      current: null,
      state: "stopped",
      output: "a",
      outputs: [{ id: "a", name: "Speaker" }],
    },
  ],
  schedules: [],
  resume: null,
};
function route(id = 3, target: CastRoute["target"] = null) {
  return {
    connect: {
      index: 0,
      tracks: [{ id, title: "Test music" }],
      details: {
        output: "a",
        outputs: [{ id: "a", name: "Speaker" }],
        presets: [{ id: "harman", name: "Harman" }],
        sound: { preset: null, bypass: false, crossfeed: "off" },
        signalPath: null,
      },
      error: null,
      move: vi.fn().mockResolvedValue(undefined),
      playHere: vi.fn().mockResolvedValue(undefined),
      adjust: vi.fn().mockResolvedValue(undefined),
    },
    target,
    busy: false,
    hasDeviceQueue: id < 0,
    choose: vi.fn().mockResolvedValue(undefined),
    leave: vi.fn().mockResolvedValue(undefined),
  } as unknown as CastRoute;
}
/** Opens a SelectField and chooses an option; dialogs stay closed in jsdom, so look in hidden ones. */
function pick(label: string, option: string) {
  fireEvent.click(screen.getByLabelText(label));
  fireEvent.click(screen.getByRole("option", { name: option, hidden: true }));
}
const kitchen = { kind: "connect", id: "kitchen", device: { id: "kitchen", name: "Kitchen" } };
describe("Tonearm Connect", () => {
  it("continues with similar music at the end of the queue, at a chosen balance", async () => {
    vi.spyOn(connect, "settings").mockResolvedValue({
      enabled: false,
      shared: false,
      name: "Studio",
      endAction: "stop",
    });
    const save = vi.spyOn(connect, "configure").mockImplementation((v) => Promise.resolve(v));
    render(<QueueEndSetting signedIn />);
    await screen.findByLabelText("At the end of the queue");
    pick("At the end of the queue", "Continue with similar music");
    await waitFor(() =>
      expect(save).toHaveBeenLastCalledWith(
        expect.objectContaining({ endAction: "radio", discovery: 50 }),
      ),
    );
    const slider = await screen.findByRole("slider", { name: "Balance for new radio" });
    fireEvent.change(slider, { target: { value: "75" } });
    fireEvent.pointerUp(slider);
    await waitFor(() =>
      expect(save).toHaveBeenLastCalledWith(
        expect.objectContaining({ endAction: "radio", discovery: 75 }),
      ),
    );
    // Leaving radio and coming back keeps the chosen balance.
    pick("At the end of the queue", "Stop");
    await waitFor(() =>
      expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ endAction: "stop" })),
    );
    pick("At the end of the queue", "Continue with similar music");
    await waitFor(() =>
      expect(save).toHaveBeenLastCalledWith(
        expect.objectContaining({ endAction: "radio", discovery: 75 }),
      ),
    );
    pick("At the end of the queue", "Stop");
    await waitFor(() =>
      expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ endAction: "stop" })),
    );
  });
  it("makes control and cross-account sharing separate choices", async () => {
    vi.spyOn(connect, "settings").mockResolvedValue({
      enabled: false,
      shared: false,
      name: "Studio",
      endAction: "stop",
    });
    const save = vi.spyOn(connect, "configure").mockImplementation((v) => Promise.resolve(v));
    render(
      <>
        <QueueEndSetting signedIn />
        <ConnectPreferences signedIn />
      </>,
    );
    const enable = await screen.findByRole("checkbox", { name: /Use this device/ });
    expect(screen.queryByText("Share with other accounts")).toBeNull();
    fireEvent.click(enable);
    await screen.findByText("Share with other accounts");
    expect(save).toHaveBeenCalledWith(expect.objectContaining({ enabled: true, shared: false }));
    // Both cards share one copy, so a later change keeps the first.
    pick("At the end of the queue", "Play the queue again");
    await waitFor(() =>
      expect(save).toHaveBeenLastCalledWith(
        expect.objectContaining({ enabled: true, endAction: "restart" }),
      ),
    );
    // The name saves when the field loses focus, not with a button.
    const name = screen.getByLabelText("Player name");
    fireEvent.change(name, { target: { value: "Desk" } });
    fireEvent.blur(name);
    await waitFor(() =>
      expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ name: "Desk" })),
    );
  });

  it("lists other players as rows, and keeps device music on this device", async () => {
    vi.spyOn(connect, "list").mockResolvedValue(directory);
    const open = vi.fn();
    render(<ConnectScreen route={route(-33)} narrow={false} onOpen={open} />);
    fireEvent.click(await screen.findByRole("button", { name: /Kitchen/ }));
    expect(open).toHaveBeenCalledWith("kitchen");
    expect(screen.queryByText("Studio")).toBeNull();
    expect(screen.getByText(/Music on this device can’t move/)).toBeTruthy();
  });

  it("connects to a player, and offers to move only server queues", async () => {
    vi.spyOn(connect, "list").mockResolvedValue(directory);
    const local = route(-33);
    const { unmount } = render(<ConnectPlayerScreen id="kitchen" route={local} />);
    fireEvent.click(await screen.findByRole("button", { name: "Connect" }));
    expect(local.choose).toHaveBeenCalledWith(expect.objectContaining({ id: "kitchen" }));
    expect(screen.queryByRole("button", { name: "Move my queue here" })).toBeNull();
    unmount();
    const served = route(3);
    render(<ConnectPlayerScreen id="kitchen" route={served} />);
    fireEvent.click(await screen.findByRole("button", { name: "Move my queue here" }));
    expect(served.connect.move).toHaveBeenCalledWith(expect.objectContaining({ id: "kitchen" }));
  });

  it("shows the connected player's output and sound, and disconnects", async () => {
    vi.spyOn(connect, "list").mockResolvedValue(directory);
    const r = route(3, kitchen as CastRoute["target"]);
    render(<ConnectPlayerScreen id="kitchen" route={r} />);
    expect(await screen.findByText("Connected")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Sound on Speaker" })).toBeTruthy();
    fireEvent.click(screen.getByRole("radio", { name: "Light" }));
    await waitFor(() =>
      expect(r.connect.adjust).toHaveBeenCalledWith({
        type: "sound",
        output: "a",
        sound: { preset: null, bypass: false, crossfeed: "light" },
      }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    await waitFor(() => expect(r.leave).toHaveBeenCalled());
  });

  it("sets an alarm for the chosen music on an owned player and output", async () => {
    vi.spyOn(connect, "list").mockResolvedValue(directory);
    const save = vi.spyOn(connect, "schedule").mockResolvedValue({});
    render(<ConnectScreen route={route()} narrow={false} onOpen={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "New alarm" }));
    pick("Hour", new Date(2000, 0, 1, 8).toLocaleTimeString(undefined, { hour: "numeric" }));
    pick("Minute", "30");
    fireEvent.click(screen.getByRole("button", { name: "Set alarm", hidden: true }));
    await waitFor(() =>
      expect(save).toHaveBeenCalledWith({
        name: "Test music",
        ids: [3],
        output: "dac",
        player: "studio",
        atMs: alarmTime(1, 8, 30),
        daily: false,
      }),
    );
  });

  it("offers control once when one of your other players starts playing", () => {
    const [, kitchenPeer] = directory.players;
    if (!kitchenPeer) throw new Error("fixture");
    const peer = (over: Partial<typeof kitchenPeer>) => ({
      ...kitchenPeer,
      mine: true,
      state: "playing" as const,
      ...over,
    });
    const phone = peer({ id: "phone", name: "Phone" });
    // Already playing when the app opens: offer it.
    let seen = new Set<string>();
    let r = startedElsewhere(seen, [phone, peer({ id: "here", here: true })]);
    expect(r.prompt.map((p) => p.id)).toEqual(["phone"]);
    // Still playing: not again.
    r = startedElsewhere(r.playing, [phone]);
    expect(r.prompt).toEqual([]);
    // Paused, then playing again: offer it again.
    r = startedElsewhere(r.playing, [peer({ id: "phone", state: "paused" })]);
    r = startedElsewhere(r.playing, [phone]);
    expect(r.prompt.map((p) => p.id)).toEqual(["phone"]);
    // Shared players from other accounts never ask.
    seen = new Set();
    expect(startedElsewhere(seen, [peer({ id: "guest", mine: false })]).prompt).toEqual([]);
  });
});
