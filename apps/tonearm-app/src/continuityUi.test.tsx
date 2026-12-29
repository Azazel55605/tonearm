import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { QueueView, type PlaybackSample } from "@tonearm/design";
import { AndroidOutputSettings } from "./AndroidAudio";
import { outputs, player } from "./bridge";
import { headphoneResume, sessions, timeline, type SessionDirectory } from "./continuity";
import { NoticeProvider, NoticeStore } from "./notices";
import { QueueSessions } from "./QueueSessions";
import { TimelineCard } from "./Timeline";

let directory: SessionDirectory;
let changed: () => void;
const saved = (id: string, name: string) => ({
  id,
  name,
  updatedAt: Date.now(),
  trackCount: 12,
  trackId: 5,
  index: 2,
  positionMs: 83_000,
  shuffle: false,
  repeat: "off" as const,
  state: "playing" as const,
  radio: true,
});

beforeEach(() => {
  directory = {
    guard: { sessionId: "s", revision: 4 },
    canSave: true,
    canUndo: true,
    canRedo: false,
    sessions: [saved("last", "Last session"), saved("a", "Sunday")],
  };
  vi.spyOn(sessions, "get").mockImplementation(async () => directory);
  vi.spyOn(sessions, "onChange").mockImplementation(async (refresh) => {
    changed = refresh;
    return () => {};
  });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function queueTools(tracks = 3, narrow = false) {
  const notices = new NoticeStore();
  render(
    <NoticeProvider value={notices}>
      <QueueSessions tracks={tracks} narrow={narrow} />
    </NoticeProvider>,
  );
  return notices;
}
const openMenu = async (item: string) => {
  fireEvent.click(await screen.findByRole("button", { name: "Saved queues and more" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: item, hidden: true }));
};

describe("Queue history and saved queues", () => {
  it("edits with the guard on screen, and shows a conflict without trying again", async () => {
    const edit = vi.spyOn(sessions, "edit").mockRejectedValue("The queue changed. Try again.");
    const notices = queueTools();
    const undo = (await screen.findByRole("button", {
      name: "Undo queue change",
    })) as HTMLButtonElement;
    const redo = screen.getByRole("button", { name: "Redo queue change" }) as HTMLButtonElement;
    expect(redo.disabled).toBe(true);
    directory = { ...directory, guard: { sessionId: "s", revision: 9 }, canUndo: false };
    fireEvent.click(undo);
    expect(undo.disabled).toBe(true);
    fireEvent.click(undo);
    await waitFor(() =>
      expect(notices.getSnapshot()[0]?.message).toBe("The queue changed. Try again."),
    );
    expect(edit).toHaveBeenCalledTimes(1);
    expect(edit).toHaveBeenCalledWith({ sessionId: "s", revision: 4 }, "undo");
    // The directory was read again: that edit is gone.
    expect(undo.disabled).toBe(true);
  });

  it("saves under a name and opens a saved queue paused, with Play as its own step", async () => {
    const save = vi.spyOn(sessions, "save").mockResolvedValue("b");
    const open = vi.spyOn(sessions, "open").mockResolvedValue(undefined);
    const command = vi.spyOn(player, "command").mockResolvedValue(undefined);
    queueTools();
    await openMenu("Save queue…");
    const name = (await screen.findByLabelText("Name")) as HTMLInputElement;
    expect(name.value).toMatch(/^Queue, /);
    fireEvent.change(name, { target: { value: "  Night drive " } });
    fireEvent.click(screen.getByRole("button", { name: "Save queue", hidden: true }));
    await waitFor(() => expect(save).toHaveBeenCalledWith(directory.guard, "Night drive"));
    await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());

    await openMenu("Saved queues");
    fireEvent.click(await screen.findByRole("button", { name: "Open Sunday", hidden: true }));
    const play = await screen.findByRole("button", { name: "Play", hidden: true });
    expect(open).toHaveBeenCalledWith(directory.guard, "a");
    expect(command).not.toHaveBeenCalled();
    fireEvent.click(play);
    await waitFor(() => expect(command).toHaveBeenCalledWith("play"));
  });

  it("asks before deleting and never offers to delete the last session", async () => {
    const remove = vi.spyOn(sessions, "remove").mockResolvedValue(undefined);
    queueTools();
    await openMenu("Saved queues");
    const list = within(await screen.findByRole("list", { hidden: true }));
    expect(list.queryByRole("button", { name: "Delete Last session", hidden: true })).toBeNull();
    expect(list.getAllByText(/12 tracks · continues at track 3, 1:23 · with radio/)).toHaveLength(
      2,
    );
    fireEvent.click(list.getByRole("button", { name: "Delete Sunday", hidden: true }));
    expect(remove).not.toHaveBeenCalled();
    fireEvent.click(list.getByRole("button", { name: "Delete Sunday for good", hidden: true }));
    await waitFor(() => expect(remove).toHaveBeenCalledWith("a"));
  });

  it("keeps the Play step when the first queue arrives during an open", async () => {
    const command = vi.spyOn(player, "command").mockResolvedValue(undefined);
    const queue = (tracks: number) => (
      <QueueView
        queue={{ history: [], upNext: [], context: { label: "queue", items: [] } }}
        tools={<QueueSessions tracks={tracks} narrow={false} />}
        emptyState={!tracks && <p>No tracks yet</p>}
        onClear={vi.fn()}
        onMoveContext={vi.fn()}
        onMoveUpNext={vi.fn()}
        onRemove={vi.fn()}
      />
    );
    const view = render(queue(0));
    vi.spyOn(sessions, "open").mockImplementation(async () => {
      view.rerender(queue(1));
      return undefined;
    });
    await openMenu("Saved queues");
    fireEvent.click(await screen.findByRole("button", { name: "Open Sunday", hidden: true }));
    const play = await screen.findByRole("button", { name: "Play", hidden: true });
    expect(screen.queryByText("No tracks yet")).toBeNull();
    expect(command).not.toHaveBeenCalled();
    fireEvent.click(play);
    expect(command).toHaveBeenCalledWith("play");
  });

  it("keeps undo in the shared sheet on phones", async () => {
    const edit = vi.spyOn(sessions, "edit").mockResolvedValue(undefined);
    queueTools(3, true);
    fireEvent.click(await screen.findByRole("button", { name: /^Undo, redo/ }));
    fireEvent.click(await screen.findByRole("menuitem", { name: /Undo/, hidden: true }));
    await waitFor(() => expect(edit).toHaveBeenCalledWith(directory.guard, "undo"));
  });

  it("hides while this device follows another player", async () => {
    queueTools();
    await screen.findByRole("button", { name: "Undo queue change" });
    directory = { ...directory, canSave: false, canUndo: false };
    act(() => changed());
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Undo queue change" })).toBeNull(),
    );
  });
});

describe("Timeline in Diagnostics", () => {
  const sample = (seq: number, metric: PlaybackSample["metric"]): PlaybackSample => ({
    seq,
    atMs: seq * 1000,
    session: "a",
    metric,
    value: 0,
  });

  it("asks only for newer samples and exports exactly the report it showed", async () => {
    vi.useFakeTimers();
    try {
      const get = vi
        .spyOn(timeline, "get")
        .mockResolvedValueOnce([sample(7, "playing")])
        .mockResolvedValue([]);
      vi.spyOn(timeline, "mark").mockResolvedValue([sample(7, "playing"), sample(8, "mark")]);
      const preview = vi
        .spyOn(timeline, "preview")
        .mockResolvedValue({ id: 3, text: '[{"seq":8}]' });
      const save = vi.spyOn(timeline, "export").mockResolvedValue("/tmp/report.json");
      render(<TimelineCard />);
      await act(() => vi.advanceTimersByTimeAsync(1100));
      expect(get.mock.calls).toEqual([[undefined], [7]]);
      fireEvent.click(screen.getByRole("button", { name: "Mark glitch" }));
      await act(() => vi.advanceTimersByTimeAsync(0));
      fireEvent.click(screen.getByRole("button", { name: /Glitch marked/ }));
      fireEvent.click(screen.getByRole("button", { name: /30 s around/ }));
      await act(() => vi.advanceTimersByTimeAsync(0));
      expect(preview).toHaveBeenCalledWith(8);
      expect(screen.getByLabelText("Report").textContent).toBe('[{"seq":8}]');
      expect(save).not.toHaveBeenCalled();
      fireEvent.click(screen.getByRole("button", { name: "Export report", hidden: true }));
      await act(() => vi.advanceTimersByTimeAsync(0));
      expect(save).toHaveBeenCalledWith(3);
      expect(screen.getByText("Saved to /tmp/report.json")).toBeTruthy();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("Resume when reconnected", () => {
  beforeEach(() => {
    vi.spyOn(outputs, "androidSettings").mockResolvedValue({
      mode: "auto",
      maxRate: 0,
      aaudioAvailable: true,
    });
    vi.spyOn(outputs, "onAndroidChange").mockResolvedValue(() => {});
  });

  it("is offered for an identified output and goes back when saving fails", async () => {
    vi.spyOn(headphoneResume, "get").mockResolvedValue({ available: true, enabled: false });
    const set = vi.spyOn(headphoneResume, "set").mockRejectedValue("Reconnect the device first.");
    render(<AndroidOutputSettings selectedId="usb:4" />);
    const box = (await screen.findByRole("checkbox", {
      name: /Resume when reconnected/,
    })) as HTMLInputElement;
    expect(box.checked).toBe(false);
    fireEvent.click(box);
    expect(set).toHaveBeenCalledWith("usb:4", true);
    expect(await screen.findByText("Reconnect the device first.")).toBeTruthy();
    expect(box.checked).toBe(false);
  });

  it("is hidden for the system output and for ports without an identity", async () => {
    const get = vi
      .spyOn(headphoneResume, "get")
      .mockResolvedValue({ available: false, enabled: false });
    const view = render(<AndroidOutputSettings selectedId="android" />);
    await screen.findByLabelText("Maximum PCM rate");
    expect(get).not.toHaveBeenCalled();
    view.rerender(<AndroidOutputSettings selectedId="usb:9" />);
    await waitFor(() => expect(get).toHaveBeenCalledWith("usb:9"));
    expect(screen.queryByRole("checkbox")).toBeNull();
  });
});
