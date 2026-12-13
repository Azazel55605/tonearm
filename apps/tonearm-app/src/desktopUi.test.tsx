import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import type { MiniState } from "./miniBridge";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(null)),
  convertFileSrc: (p: string) => p,
}));
type Handler = (e: { payload: unknown }) => void;
const handlers = new Map<string, Handler>();
vi.mock("@tauri-apps/api/event", () => ({
  emit: vi.fn(() => Promise.resolve()),
  listen: vi.fn((name: string, h: Handler) => {
    handlers.set(name, h);
    return Promise.resolve(() => handlers.delete(name));
  }),
}));

const { DesktopSettingsSection } = await import("./DesktopSettings");
const { resetDesktopPrefs } = await import("./desktop");
const { miniKey, useMiniHost, useMiniVisible, MINI_ACTION, MINI_READY, MINI_STATE } =
  await import("./miniBridge");
const { readPlacement } = await import("./MiniApp");

const state = (over: Partial<MiniState> = {}): MiniState => ({
  track: { title: "Blue Room", artist: "Ada", album: "Rooms", durationSec: 245 },
  playing: true,
  positionMs: 1200,
  signalPath: { stages: [] },
  outputName: "USB DAC",
  next: null,
  shuffle: false,
  repeat: "off",
  ...over,
});

beforeEach(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
  localStorage.clear();
  resetDesktopPrefs();
  vi.mocked(invoke).mockClear();
  vi.mocked(emit).mockClear();
  handlers.clear();
});
afterEach(() => {
  cleanup();
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
});

describe("mini player bridge", () => {
  it("knows when the mini player is on screen, so the glow only streams then", async () => {
    vi.mocked(invoke).mockImplementation((cmd: string) =>
      Promise.resolve(cmd === "mini_visible" ? true : null),
    );
    const { result } = renderHook(() => useMiniVisible());
    expect(result.current).toBe(false);
    await vi.waitFor(() => expect(result.current).toBe(true));
    handlers.get("mini-visible")?.({ payload: false });
    await vi.waitFor(() => expect(result.current).toBe(false));
    vi.mocked(invoke).mockImplementation(() => Promise.resolve(null));
  });

  it("sends position at most once a second", () => {
    expect(miniKey(state({ positionMs: 1200 }))).toBe(miniKey(state({ positionMs: 1900 })));
    expect(miniKey(state({ positionMs: 1900 }))).not.toBe(miniKey(state({ positionMs: 2000 })));
  });

  it("sends state when it changes and when the mini player asks, and carries out actions", async () => {
    const act = vi.fn();
    const { rerender } = renderHook(({ s }) => useMiniHost(s, act), {
      initialProps: { s: state() },
    });
    await Promise.resolve();
    expect(emit).toHaveBeenCalledTimes(1);
    rerender({ s: state({ positionMs: 1700 }) });
    expect(emit).toHaveBeenCalledTimes(1);
    rerender({ s: state({ playing: false }) });
    expect(emit).toHaveBeenLastCalledWith(MINI_STATE, expect.objectContaining({ playing: false }));
    handlers.get(MINI_READY)?.({ payload: null });
    expect(emit).toHaveBeenCalledTimes(3);
    handlers.get(MINI_ACTION)?.({ payload: { type: "seek", sec: 30 } });
    expect(act).toHaveBeenCalledWith({ type: "seek", sec: 30 });
  });

  it("stays quiet when turned off (phones)", () => {
    renderHook(() => useMiniHost(state(), vi.fn(), false));
    expect(emit).not.toHaveBeenCalled();
    expect(listen).not.toHaveBeenCalled();
  });

  it("reads how the native side placed the window", () => {
    expect(readPlacement("?placement=layer&backdrop=blur")).toEqual({
      placement: "layer",
      blur: true,
    });
    expect(readPlacement("")).toEqual({ placement: "window", blur: false });
  });
});

describe("Settings → Desktop", () => {
  it("saves closing to the tray and tells the native side", () => {
    render(<DesktopSettingsSection os="windows" onOpenMini={vi.fn()} />);
    const box = screen.getByRole("checkbox", { name: /Keep playing when the window is closed/ });
    expect((box as HTMLInputElement).checked).toBe(true);
    fireEvent.click(box);
    expect(JSON.parse(localStorage.getItem("tonearm.desktop") ?? "{}")).toMatchObject({
      keepRunning: false,
    });
    expect(invoke).toHaveBeenCalledWith("desktop_prefs", {
      prefs: { keepRunning: false, miniCorner: "top-right" },
    });
    expect(screen.queryByText("Mini player corner")).toBeNull();
  });

  it("offers the corner on Linux and opens the mini player", () => {
    const open = vi.fn();
    render(<DesktopSettingsSection os="linux" onOpenMini={open} />);
    expect(screen.getByText("Mini player corner")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Open mini player" }));
    expect(open).toHaveBeenCalled();
  });
});
