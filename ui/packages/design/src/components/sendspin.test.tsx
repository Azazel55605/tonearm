import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SendspinDirectory, SendspinPlayer } from "../types/sendspin";
import {
  PairBrowserDialog,
  SendspinApprovals,
  SendspinPlayers,
  sendspinGroups,
  useSettledDraft,
} from "./Sendspin";

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const player = (over: Partial<SendspinPlayer>): SendspinPlayer => ({
  id: "a",
  name: "Office",
  kind: "browser",
  groupId: "g1",
  groupName: "Office",
  online: true,
  fallback: false,
  volume: 80,
  muted: false,
  delayMs: 0,
  ...over,
});
const desk = player({ id: "b", name: "Desk", kind: "sendspin", groupId: "g2", groupName: "Down" });
const shelf = player({ id: "c", name: "Shelf", groupId: "g2", groupName: "Down", online: false });
const directory = (players: SendspinPlayer[]): SendspinDirectory => ({
  serverId: "s",
  players,
  pending: [],
});
const settle = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));

describe("Synchronized players", () => {
  it("groups players by group in name order", () => {
    const groups = sendspinGroups([player({}), desk, shelf]);
    expect(groups.map((g) => [g.name, g.online, g.players.length])).toEqual([
      ["Down", true, 2],
      ["Office", true, 1],
    ]);
  });

  it("sends all three level settings once the slider settles", async () => {
    const change = vi.fn(() => Promise.resolve());
    render(
      <SendspinPlayers
        directory={directory([player({ delayMs: 40, fallback: true })])}
        change={change}
      />,
    );
    expect(screen.getByText("Basic playback")).toBeTruthy();
    const slider = screen.getByRole("slider", { name: "Volume of Office" });
    fireEvent.change(slider, { target: { value: "60" } });
    fireEvent.change(slider, { target: { value: "50" } });
    expect(change).not.toHaveBeenCalled();
    await settle(300);
    expect(change).toHaveBeenCalledTimes(1);
    expect(change).toHaveBeenCalledWith({
      type: "level",
      id: "a",
      volume: 50,
      muted: false,
      delayMs: 40,
    });
  });

  it("moves, separates and renames offline members, and asks before forgetting", async () => {
    const change = vi.fn(() => Promise.resolve());
    render(<SendspinPlayers directory={directory([player({}), desk, shelf])} change={change} />);
    fireEvent.click(screen.getByRole("button", { name: "Adjust Shelf" }));
    const panel = screen.getByRole("group", { name: "Adjust Shelf" });
    fireEvent.click(within(panel).getByRole("button", { name: "Separate from group" }));
    expect(change).toHaveBeenLastCalledWith({ type: "separate", id: "c" });
    await settle();
    fireEvent.click(within(panel).getByLabelText("Move to group"));
    fireEvent.click(screen.getByRole("option", { name: "Office", hidden: true }));
    expect(change).toHaveBeenLastCalledWith({ type: "join", id: "c", groupId: "g1" });
    await settle();
    fireEvent.change(within(panel).getByLabelText("Player name"), { target: { value: " Den " } });
    fireEvent.click(within(panel).getByRole("button", { name: "Rename" }));
    expect(change).toHaveBeenLastCalledWith({ type: "rename", id: "c", name: "Den" });
    await settle();
    const calls = change.mock.calls.length;
    fireEvent.click(within(panel).getByRole("button", { name: "Forget" }));
    expect(change).toHaveBeenCalledTimes(calls);
    fireEvent.click(within(panel).getByRole("button", { name: "Forget player" }));
    expect(change).toHaveBeenLastCalledWith({ type: "forget", id: "c" });
    await settle();
  });

  it("shows why a change failed and goes back to the saved level", async () => {
    const change = vi.fn(() => Promise.reject(new Error("Player is gone")));
    render(<SendspinPlayers directory={directory([player({})])} change={change} />);
    fireEvent.click(screen.getByRole("button", { name: "Mute Office" }));
    expect(screen.getByRole("button", { name: "Unmute Office" })).toBeTruthy();
    await settle(300);
    expect(screen.getByRole("alert").textContent).toBe("Player is gone");
    expect(screen.getByRole("button", { name: "Mute Office" })).toBeTruthy();
  });

  it("saves one crossfade for the whole group once it settles", async () => {
    const change = vi.fn(() => Promise.resolve());
    const crossfade = { enabled: true, seconds: 6, smart: true };
    render(
      <SendspinPlayers
        directory={directory([
          player({}), // an older server reports no crossfade
          { ...desk, crossfade },
          { ...shelf, crossfade, fallback: true },
        ])}
        change={change}
      />,
    );
    expect(screen.queryByRole("group", { name: "Crossfade in Office" })).toBeNull();
    const fades = within(screen.getByRole("group", { name: "Crossfade in Down" }));
    // The player on basic playback is offline, so it doesn't hold the group back.
    expect(fades.queryByText(/uses basic playback/)).toBeNull();
    const slider = fades.getByRole("slider", { name: "Maximum overlap" });
    fireEvent.change(slider, { target: { value: "7" } });
    fireEvent.change(slider, { target: { value: "9" } });
    await settle(400);
    expect(change).not.toHaveBeenCalled();
    await settle(300);
    expect(change).toHaveBeenCalledTimes(1);
    expect(change).toHaveBeenCalledWith({
      type: "crossfade",
      groupId: "g2",
      crossfade: { enabled: true, seconds: 9, smart: true },
    });
  });

  it("keeps the crossfade apart from playback controls keyed by group", () => {
    const problem = vi.spyOn(console, "error").mockImplementation(() => undefined);
    render(
      <SendspinPlayers
        directory={directory([player({ crossfade: { enabled: false, seconds: 6 } })])}
        change={vi.fn(() => Promise.resolve())}
        groupControls={(g) => <button key={g.id}>Play</button>}
      />,
    );
    expect(problem).not.toHaveBeenCalled();
    problem.mockRestore();
  });

  it("explains basic playback in a lone player's crossfade and rolls back a failed change", async () => {
    const change = vi.fn(() => Promise.reject(new Error("Group is gone")));
    const crossfade = { enabled: true, seconds: 6 };
    render(
      <SendspinPlayers
        directory={directory([player({ fallback: true, crossfade })])}
        change={change}
      />,
    );
    const fades = within(screen.getByRole("group", { name: "Crossfade in Office" }));
    expect(fades.getByText(/uses basic playback/)).toBeTruthy();
    fireEvent.click(fades.getByRole("checkbox", { name: /Crossfade between tracks/ }));
    expect(fades.queryByRole("slider")).toBeNull();
    await settle(700);
    expect(fades.getByRole("alert").textContent).toBe("Group is gone");
    expect(fades.getByRole("slider", { name: "Crossfade length" })).toBeTruthy();
  });

  it("writes one value at a time, ending with the newest", async () => {
    const waiting: (() => void)[] = [];
    const save = vi.fn(
      (v: { n: number }) => new Promise<void>((done) => waiting.push(() => done(void v))),
    );
    function Probe() {
      const { value, change } = useSettledDraft({ n: 0 }, save);
      return <button onClick={() => change({ n: value.n + 1 })}>{value.n}</button>;
    }
    const { unmount } = render(<Probe />);
    const button = screen.getByRole("button");
    fireEvent.click(button);
    await settle(300);
    fireEvent.click(button);
    fireEvent.click(button);
    await settle(300);
    expect(save.mock.calls.map(([v]) => v.n)).toEqual([1]);
    waiting.shift()?.();
    await settle();
    expect(save.mock.calls.map(([v]) => v.n)).toEqual([1, 3]);
    expect(button.textContent).toBe("3");
    waiting.shift()?.();
    await settle();
    // Closing the control saves a change that hasn't settled yet.
    fireEvent.click(button);
    unmount();
    await settle();
    expect(save).toHaveBeenCalledTimes(3);
  });

  it("approves a waiting player after showing its identity", async () => {
    const change = vi.fn(() => Promise.resolve());
    render(
      <SendspinApprovals
        directory={{ ...directory([]), pending: [{ clientId: "key-123", name: "Speaker" }] }}
        change={change}
      />,
    );
    expect(screen.getByText("key-123")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Save as"), { target: { value: "Bath" } });
    fireEvent.click(screen.getByRole("button", { name: "Approve Speaker" }));
    expect(change).toHaveBeenCalledWith({ type: "approve", clientId: "key-123", name: "Bath" });
    await settle();
  });

  it("shows a code in two groups, counts down, replaces it, and notices the new browser", async () => {
    const code = vi
      .fn()
      .mockResolvedValueOnce({ code: "ABCDEFGHJK", expiresIn: 300 })
      .mockResolvedValue({ code: "MNPQR23456", expiresIn: 300 });
    const dialog = (players: SendspinPlayer[]) => (
      <PairBrowserDialog
        api={{ code }}
        open
        onClose={vi.fn()}
        server="http://nas.local:8350/"
        players={players}
      />
    );
    const { rerender } = render(dialog([player({})]));
    await settle(10);
    expect(screen.getByText("http://nas.local:8350/kiosk")).toBeTruthy();
    expect(screen.getByText("ABCDE")).toBeTruthy();
    expect(screen.getByText("FGHJK")).toBeTruthy();
    await settle(60_000);
    expect(screen.getByText(/Expires in 4:00/)).toBeTruthy();
    await settle(240_000);
    expect(screen.getByText("This code has expired.")).toBeTruthy();
    expect(screen.queryByText("ABCDE")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Get a new code", hidden: true }));
    await settle();
    expect(screen.getByText("MNPQR")).toBeTruthy();
    rerender(dialog([player({}), player({ id: "new", name: "Tablet" })]));
    expect(screen.getByText("Tablet")).toBeTruthy();
    expect(screen.queryByText("MNPQR")).toBeNull();
    expect(code).toHaveBeenCalledTimes(2);
  });
});
