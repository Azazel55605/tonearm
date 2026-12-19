import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { imposeTheme, initializeMaterials, updateMaterials, useMaterials } from "../materials";
import { MaterialSettings } from "./MaterialSettings";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  localStorage.clear();
  initializeMaterials();
});

describe("advanced materials", () => {
  it("can start without blur and grain while preserving explicit choices", () => {
    initializeMaterials({ simpleDefaults: true });
    const root = document.documentElement;
    expect(root.dataset.transparency).toBe("reduced");
    expect(root.dataset.grain).toBe("off");
    expect(localStorage.getItem("tonearm.materials")).toBeNull();
    localStorage.setItem("tonearm.materials", '{"grain":true}');
    initializeMaterials({ simpleDefaults: true });
    expect(root.dataset.grain).toBe("on");
    expect(root.dataset.transparency).toBe("reduced");
    initializeMaterials();
    expect(root.dataset.transparency).toBeUndefined();
  });

  it("keeps the cover glow off until chosen and remembers it", () => {
    const { result } = renderHook(() => useMaterials());
    expect(result.current.glow).toBe("off");
    render(<MaterialSettings />);
    const select = screen.getByRole("combobox", { name: "Glow behind the cover" });
    fireEvent.keyDown(select, { key: "End" }); // opens
    fireEvent.keyDown(select, { key: "End" }); // moves to the last option
    fireEvent.keyDown(select, { key: "Enter" });
    expect(result.current.glow).toBe("lively");
    expect(JSON.parse(localStorage.getItem("tonearm.materials") ?? "{}").glow).toBe("lively");
    localStorage.setItem("tonearm.materials", '{"glow":"blinding"}');
    act(initializeMaterials);
    expect(result.current.glow).toBe("off");
  });

  it("lets the cover choose light or dark only when asked, over the chosen theme", () => {
    const { result } = renderHook(() => useMaterials());
    const root = document.documentElement;
    expect(result.current.artworkTheme).toBe(false);
    act(() => imposeTheme("light"));
    // Off: the theme setting still decides.
    expect(root.dataset.theme).toBeUndefined();
    render(<MaterialSettings />);
    fireEvent.click(screen.getByRole("checkbox", { name: /Match theme to album artwork/ }));
    expect(result.current.artworkTheme).toBe(true);
    expect(root.dataset.theme).toBe("light");
    act(() => imposeTheme(null));
    expect(root.dataset.theme).toBeUndefined();
    expect(JSON.parse(localStorage.getItem("tonearm.materials") ?? "{}").artworkTheme).toBe(true);
  });

  it("lets a companion window follow the main window's theme", () => {
    act(() => imposeTheme("light", { always: true }));
    expect(document.documentElement.dataset.theme).toBe("light");
    act(() => imposeTheme(null));
    expect(document.documentElement.dataset.theme).toBeUndefined();
  });

  it("offers the glow in the player bar on desktop, off until chosen", () => {
    const { result } = renderHook(() => useMaterials());
    expect(result.current.barGlow).toBe(false);
    act(() => updateMaterials({ glow: "lively" }));
    const { unmount } = render(<MaterialSettings playerBar />);
    fireEvent.click(screen.getByRole("checkbox", { name: /Also in the player bar/ }));
    expect(result.current.barGlow).toBe(true);
    expect(JSON.parse(localStorage.getItem("tonearm.materials") ?? "{}").barGlow).toBe(true);
    unmount();
    render(<MaterialSettings />);
    expect(screen.queryByRole("checkbox", { name: /Also in the player bar/ })).toBeNull();
  });

  it("offers the glow in the mini player only where there is one, on by default", () => {
    const { result } = renderHook(() => useMaterials());
    expect(result.current.miniGlow).toBe(true);
    const { unmount } = render(<MaterialSettings miniPlayer />);
    // Only once the glow is on at all.
    expect(screen.queryByRole("checkbox", { name: /Also in the mini player/ })).toBeNull();
    act(() => updateMaterials({ glow: "subtle" }));
    fireEvent.click(screen.getByRole("checkbox", { name: /Also in the mini player/ }));
    expect(result.current.miniGlow).toBe(false);
    expect(JSON.parse(localStorage.getItem("tonearm.materials") ?? "{}").miniGlow).toBe(false);
    unmount();
    render(<MaterialSettings />);
    expect(screen.queryByRole("checkbox", { name: /Also in the mini player/ })).toBeNull();
    localStorage.setItem("tonearm.materials", '{"miniGlow":"no"}');
    act(initializeMaterials);
    expect(result.current.miniGlow).toBe(true);
  });

  it("keeps the legacy glass choice and remembers transparency and grain independently", () => {
    localStorage.setItem("tonearm.transparency", "reduced");
    initializeMaterials();
    render(<MaterialSettings />);
    const glass = screen.getByRole<HTMLInputElement>("checkbox", { name: "Glass surfaces" });
    const grain = screen.getByRole<HTMLInputElement>("checkbox", { name: /Fine grain/ });
    const slider = screen.getByRole<HTMLInputElement>("slider", { name: "Glass transparency" });
    expect(glass.checked).toBe(false);
    expect(slider.disabled).toBe(true);
    fireEvent.click(glass);
    fireEvent.change(slider, { target: { value: "100" } });
    fireEvent.click(grain);
    fireEvent.click(glass);
    act(initializeMaterials);
    expect(slider.value).toBe("100");
    expect(glass.checked).toBe(false);
    expect(grain.checked).toBe(false);
    fireEvent.click(glass);
    fireEvent.change(slider, { target: { value: "0" } });
    expect(document.documentElement.style.getPropertyValue("--ta-preferred-transparency")).toBe(
      "0%",
    );
    expect(document.documentElement.dataset.grain).toBe("off");
  });

  it("restores grain strength from older preferences and remembers it while grain or glass is off", () => {
    localStorage.setItem(
      "tonearm.materials",
      JSON.stringify({ glass: false, grain: true, transparency: 78 }),
    );
    initializeMaterials();
    render(<MaterialSettings />);
    const strength = screen.getByRole<HTMLInputElement>("slider", { name: "Grain strength" });
    const grain = screen.getByRole("checkbox", { name: /Fine grain/ });
    const root = document.documentElement;
    expect(strength.value).toBe("35");
    expect(strength.disabled).toBe(false);
    for (const value of [0, 62, 100]) {
      fireEvent.change(strength, { target: { value: String(value) } });
      expect(root.dataset.grain).toBe(value ? "on" : "off");
      expect(root.style.getPropertyValue("--ta-grain-strength")).toBe(String(value / 100));
      expect(strength.getAttribute("aria-valuetext")).toBe(value + "%");
    }
    fireEvent.click(grain);
    act(initializeMaterials);
    expect(root.dataset.grain).toBe("off");
    expect(strength.disabled).toBe(true);
    fireEvent.click(grain);
    expect(strength.value).toBe("100");
    expect(root.dataset.grain).toBe("on");
    expect(root.dataset.transparency).toBe("reduced");
  });

  it.each([
    [-10, "0"],
    [230, "100"],
    [48.6, "49"],
    ["invalid", "35"],
  ])("normalizes stored grain strength %s", (stored, expected) => {
    localStorage.setItem("tonearm.materials", JSON.stringify({ grainStrength: stored }));
    initializeMaterials();
    render(<MaterialSettings />);
    expect(screen.getByRole<HTMLInputElement>("slider", { name: "Grain strength" }).value).toBe(
      expected,
    );
  });

  it("recovers from invalid settings, clamps stored values and works without storage", () => {
    localStorage.setItem("tonearm.transparency", "reduced");
    localStorage.setItem("tonearm.materials", "{");
    initializeMaterials();
    expect(document.documentElement.dataset.transparency).toBe("reduced");
    localStorage.setItem("tonearm.materials", JSON.stringify({ transparency: 210, grain: "off" }));
    initializeMaterials();
    render(<MaterialSettings />);
    expect(screen.getByRole<HTMLInputElement>("slider", { name: "Glass transparency" }).value).toBe(
      "100",
    );
    expect(document.documentElement.dataset.grain).toBe("on");
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("unavailable");
    });
    fireEvent.click(screen.getByRole("checkbox", { name: /Fine grain/ }));
    expect(document.documentElement.dataset.grain).toBe("off");
  });

  it("honours changes to the system preference without losing the saved level", () => {
    const media = Object.assign(new EventTarget(), { matches: true });
    vi.stubGlobal("matchMedia", () => media);
    initializeMaterials();
    render(<MaterialSettings />);
    const slider = screen.getByRole<HTMLInputElement>("slider", { name: "Glass transparency" });
    expect(slider.disabled).toBe(true);
    expect(screen.getByText(/system’s reduced transparency/)).toBeTruthy();
    act(() => {
      media.matches = false;
      media.dispatchEvent(new Event("change"));
    });
    expect(slider.disabled).toBe(false);
    expect(slider.value).toBe("65");
  });

  it("applies the light theme, follows the system when asked and remembers the choice", () => {
    const root = document.documentElement;
    let light = false;
    const listeners = new Set<() => void>();
    vi.stubGlobal("matchMedia", (query: string) => ({
      matches: query.includes("light") ? light : false,
      addEventListener: (_: string, l: () => void) => listeners.add(l),
      removeEventListener: (_: string, l: () => void) => listeners.delete(l),
    }));
    initializeMaterials();
    expect(root.dataset.theme).toBeUndefined();

    act(() => updateMaterials({ theme: "light" }));
    expect(root.dataset.theme).toBe("light");
    act(initializeMaterials);
    expect(root.dataset.theme).toBe("light");

    act(() => updateMaterials({ theme: "system" }));
    expect(root.dataset.theme).toBeUndefined();
    light = true;
    act(() => listeners.forEach((l) => l()));
    expect(root.dataset.theme).toBe("light");

    localStorage.setItem("tonearm.materials", JSON.stringify({ theme: "sepia" }));
    act(initializeMaterials);
    expect(root.dataset.theme).toBeUndefined();
  });
});
