import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { SeekBar, imposeTheme, initializeMaterials, updateMaterials } from "@tonearm/design";
import { useAnalysis } from "./analysis";
import { coverTheme, useCoverTheme } from "./appearance";
import { defaultBindings, ShortcutSettings, useShortcuts } from "./Shortcuts";
import { AnnualRecap } from "./AnnualRecap";
import { useListeningRoom, ViewActions } from "./ListeningRoom";
import { server } from "./bridge";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  imposeTheme(null);
  localStorage.clear();
  initializeMaterials();
});

function mockOrientation(landscape: boolean) {
  const media = Object.assign(new EventTarget(), { matches: landscape });
  vi.stubGlobal("matchMedia", (query: string) => {
    expect(query).toBe("(orientation: landscape)");
    return media;
  });
  return (matches: boolean) => {
    act(() => {
      media.matches = matches;
      media.dispatchEvent(new Event("change"));
    });
  };
}

it("offers Listening Room in Android landscape and exits on portrait without reopening", () => {
  const rotate = mockOrientation(false);
  function MobileViews() {
    const { available, room, setRoom } = useListeningRoom(false);
    return (
      <>
        {available && (
          <ViewActions desktop={false} narrow open={() => setRoom(true)} detach={vi.fn()} />
        )}
        {room && <div role="dialog" aria-label="Listening room" />}
      </>
    );
  }
  render(<MobileViews />);
  expect(screen.queryByLabelText("Open listening room")).toBeNull();
  rotate(true);
  expect(screen.queryByLabelText("Open detached visualizer")).toBeNull();
  fireEvent.click(screen.getByLabelText("Open listening room"));
  expect(screen.getByRole("dialog")).toBeTruthy();
  rotate(false);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByLabelText("Open listening room")).toBeNull();
  rotate(true);
  expect(screen.getByLabelText("Open listening room")).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("allows entering from landscape at startup and keeps desktop rooms open in portrait", () => {
  const rotate = mockOrientation(true);
  const { result } = renderHook(() => useListeningRoom(false));
  expect(result.current.available).toBe(true);
  const desktop = renderHook(() => useListeningRoom(true));
  act(() => desktop.result.current.setRoom(true));
  rotate(false);
  expect(desktop.result.current.available).toBe(true);
  expect(desktop.result.current.room).toBe(true);
});

it("offers the room on an upright phone while ambient sound plays", () => {
  mockOrientation(false);
  const room = renderHook(({ ambient }) => useListeningRoom(false, ambient), {
    initialProps: { ambient: true },
  });
  expect(room.result.current.available).toBe(true);
  room.rerender({ ambient: false });
  expect(room.result.current.available).toBe(false);
});

it("keeps Listening Room on desktop even in a narrow window", () => {
  const actions = { open: vi.fn(), detach: vi.fn() };
  const { rerender } = render(<ViewActions {...actions} desktop narrow />);
  fireEvent.click(screen.getByRole("button", { name: "Open listening room" }));
  expect(actions.open).toHaveBeenCalledOnce();
  expect(screen.queryByLabelText("Open detached visualizer")).toBeNull();
  rerender(<ViewActions {...actions} desktop narrow={false} />);
  expect(screen.getByLabelText("Open listening room")).toBeTruthy();
  expect(screen.getByLabelText("Open detached visualizer")).toBeTruthy();
});

describe("track analysis", () => {
  it("only polls pending server tracks, clears results and stops after unmount", async () => {
    vi.useFakeTimers();
    const request = vi
      .spyOn(server, "get")
      .mockResolvedValueOnce({ status: "pending" })
      .mockResolvedValue({ status: "ready", waveform: [1, 2] });
    const { result, rerender, unmount } = renderHook((id: number) => useAnalysis(id), {
      initialProps: -3,
    });
    expect(request).not.toHaveBeenCalled();
    rerender(5);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(result.current?.status).toBe("pending");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(8000);
    });
    expect(request).toHaveBeenCalledTimes(2);
    expect(request).toHaveBeenLastCalledWith("tracks/5/analysis");
    expect(result.current?.status).toBe("ready");
    rerender(-2);
    expect(result.current).toBeUndefined();
    unmount();
    await vi.advanceTimersByTimeAsync(5000);
    expect(request).toHaveBeenCalledTimes(2);
  });

  it("keeps a native seek slider and its keyboard path with or without peaks", () => {
    const seek = vi.fn();
    const { rerender, container } = render(<SeekBar duration={60} position={3} onSeek={seek} />);
    expect(container.querySelector(".ta-waveform")).toBeNull();
    rerender(<SeekBar waveform={[10, 45, 87]} duration={60} position={3} onSeek={seek} />);
    expect(container.querySelector(".ta-waveform")).not.toBeNull();
    fireEvent.change(screen.getByRole("slider", { name: "Seek" }), { target: { value: "42" } });
    expect(seek).toHaveBeenCalledWith(42);
  });
});

it("uses the chosen theme when artwork disappears and keeps the last theme while loading", () => {
  expect(coverTheme("#171315", "light")).toBe("dark");
  expect(coverTheme(undefined, "light")).toBe("light");
  const root = document.documentElement;
  const { result, rerender } = renderHook(
    (dominant: string | null | undefined) =>
      useCoverTheme(dominant == null ? dominant : { dominant, vibrant: dominant }, false, false),
    { initialProps: "#fcf1ec" as string | null | undefined },
  );
  // Off by default: the theme setting (dark) decides.
  expect(result.current).toBe("dark");
  expect(root.dataset.theme).toBeUndefined();
  act(() => updateMaterials({ artworkTheme: true }));
  expect(result.current).toBe("light");
  expect(root.dataset.theme).toBe("light");
  rerender(undefined);
  expect(result.current).toBe("light");
  rerender(null);
  expect(result.current).toBe("dark");
  expect(root.dataset.theme).toBeUndefined();
});

it("plays shortcuts around hidden controls but leaves editing and dialogs alone", () => {
  const perform = vi.fn();
  renderHook(() => useShortcuts(true, defaultBindings, perform));
  render(
    <>
      <ul role="listbox" hidden />
      <input aria-label="Search" />
    </>,
  );
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "f" });
  expect(perform).not.toHaveBeenCalled();
  fireEvent.keyDown(document.body, { key: "f" });
  fireEvent.keyDown(document.body, { key: "ArrowRight", shiftKey: true });
  expect(perform.mock.calls).toEqual([["room"], ["next"]]);
  render(<dialog open />);
  fireEvent.keyDown(document.body, { key: " " });
  expect(perform).toHaveBeenCalledTimes(2);
});

it("captures a chord and reports conflicts before replacing a shortcut", () => {
  const change = vi.fn();
  render(<ShortcutSettings bindings={defaultBindings} change={change} />);
  fireEvent.click(screen.getByText("Keyboard shortcuts"));
  // Keys read as on the keyboard, not as stored.
  expect(screen.getByLabelText("Change shortcut for Next track").textContent).toBe("Shift + →");
  expect(screen.getByLabelText("Change shortcut for Play or pause").textContent).toBe("Space");
  const button = screen.getByLabelText("Change shortcut for Open or close listening room");
  fireEvent.click(button);
  fireEvent.keyDown(button, { key: "v" });
  expect(screen.getByRole("alert").textContent).toContain("already assigned");
  expect(change).not.toHaveBeenCalled();
  fireEvent.keyDown(button, { key: "g", ctrlKey: true });
  expect(change).toHaveBeenCalledWith({ ...defaultBindings, room: "Ctrl+G" });
});

it("loads private recaps by year and removes cleared history on refresh", async () => {
  const request = vi
    .spyOn(server, "get")
    .mockResolvedValueOnce({
      year: 2025,
      years: [2025, 2024],
      months: [60000, ...Array<number>(11).fill(0)],
      listenedMs: 60000,
      plays: 1,
      days: 1,
      artists: [{ name: "Studio", artist: "Studio", plays: 1 }],
      albums: [],
      tracks: [],
    })
    .mockResolvedValue({ year: null, years: [] });
  const { container } = render(<AnnualRecap />);
  expect(await screen.findByText("Studio")).toBeTruthy();
  expect(request).toHaveBeenCalledWith("recap");
  // The busiest month stands out without the accent; the accent marks a chosen month.
  const bars = container.querySelectorAll(".app-recap__months button > span");
  expect(bars[0]?.hasAttribute("data-busiest")).toBe(true);
  expect(container.querySelector("[data-selected]")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "February · 0 min" }));
  expect(screen.getByText("February · 0 min")).toBeTruthy();
  expect(bars[1]?.hasAttribute("data-selected")).toBe(true);
  fireEvent.click(screen.getByRole("combobox"));
  fireEvent.click(screen.getByRole("option", { name: "2024" }));
  expect(request).toHaveBeenLastCalledWith("recap?year=2024");
  expect(await screen.findByText(/Your recap will appear/)).toBeTruthy();
  expect(screen.queryByText("Studio")).toBeNull();
});

it("retries the chosen year and offers the latest one when a year has no plays", async () => {
  const year = (y: number, plays: number) => ({
    year: y,
    years: [2025, 2024],
    months: Array<number>(12).fill(plays * 60000),
    listenedMs: plays * 60000,
    plays,
    days: plays,
    artists: [],
    albums: [],
    tracks: [],
  });
  const request = vi
    .spyOn(server, "get")
    .mockResolvedValueOnce(year(2025, 3))
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValueOnce(year(2024, 0))
    .mockResolvedValue(year(2025, 3));
  render(<AnnualRecap />);
  fireEvent.click(await screen.findByRole("combobox"));
  fireEvent.click(screen.getByRole("option", { name: "2024" }));
  expect((await screen.findByRole("alert")).className).toBe("app-error");
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(request).toHaveBeenLastCalledWith("recap?year=2024");
  fireEvent.click(await screen.findByRole("button", { name: "Show 2025" }));
  expect(request).toHaveBeenLastCalledWith("recap");
});
