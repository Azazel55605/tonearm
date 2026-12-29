import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { DEFAULT_NORMALIZATION, flatGraphic, type SoundStore } from "@tonearm/design";
import { DeviceStoreProvider, type DeviceStore } from "./device";
import type * as Bridge from "./bridge";

const calls: [string, unknown][] = [];
let store: SoundStore;

vi.mock("./bridge", async (original) => ({
  ...(await original<typeof Bridge>()),
  inTauri: () => true,
  sound: {
    get: () =>
      Promise.resolve({
        store,
        builtins: [{ ...flatGraphic("Flat"), id: "builtin:flat" }],
        notice: null,
      }),
    set: (s: SoundStore, save: boolean) => {
      calls.push(["set", { s, save }]);
      return Promise.resolve(undefined);
    },
    export: () => Promise.resolve("/downloads/Flat.txt"),
  },
  history: {
    get: () => Promise.resolve({ paused: false }),
    setPaused: (paused: boolean) => {
      calls.push(["history", { paused }]);
      return Promise.resolve(undefined);
    },
    remember: () => Promise.resolve(undefined),
  },
  outputs: {
    ...(await original<typeof Bridge>()).outputs,
    tile: () => Promise.resolve({ available: true, added: false }),
    addTile: () => {
      calls.push(["addTile", null]);
      return Promise.resolve(undefined);
    },
  },
}));

const { CrossfadeSection, HistorySection, SoundSection, SoundProvider } =
  await import("./SoundSettings");

beforeEach(() => {
  calls.length = 0;
  store = { presets: [], outputs: {}, crossfade: { enabled: false, seconds: 6 } };
});
afterEach(cleanup);

describe("sound settings in the app", () => {
  it("saves crossfeed for the selected output", async () => {
    render(
      <SoundSection
        outputId="hw:DAC"
        outputName="USB DAC"
        casting={false}
        dsd={false}
        compact={false}
      />,
      { wrapper: SoundProvider },
    );
    fireEvent.click(await screen.findByRole("radio", { name: "Strong" }));
    await waitFor(() => expect(calls.length).toBeGreaterThan(0));
    const [, last] = calls.at(-1) ?? [];
    expect(last).toMatchObject({
      save: true,
      s: { outputs: { "hw:DAC": { crossfeed: "strong" } } },
    });
  });

  it("inherits a DAC model setting and saves edits only for the identified unit", async () => {
    store.outputs["usb-model"] = { preset: "builtin:flat", crossfeed: "strong", bypass: false };
    render(
      <SoundSection
        outputId="usb-unit"
        fallbackId="usb-model"
        outputName="DAC"
        casting={false}
        dsd={false}
        compact
      />,
      { wrapper: SoundProvider },
    );
    await screen.findByRole("radio", { name: "Strong", checked: true });
    fireEvent.click(screen.getByRole("combobox", { name: "Maximum channels for this output" }));
    fireEvent.click(screen.getByRole("option", { name: "5.1 surround", hidden: true }));
    await waitFor(() =>
      expect(calls.at(-1)?.[1]).toMatchObject({
        save: true,
        s: {
          outputs: {
            "usb-unit": { channels: "surround51", crossfeed: "strong", preset: "builtin:flat" },
          },
        },
      }),
    );
    fireEvent.click(screen.getByRole("radio", { name: "Light" }));
    await waitFor(() =>
      expect(calls.at(-1)?.[1]).toMatchObject({
        s: {
          outputs: {
            "usb-model": { crossfeed: "strong" },
            "usb-unit": { channels: "surround51", crossfeed: "light", preset: "builtin:flat" },
          },
        },
      }),
    );
  });

  it("says when the settings don't apply", async () => {
    render(
      <SoundSection outputId="hw:DAC" outputName="USB DAC" casting dsd={false} compact={false} />,
      { wrapper: SoundProvider },
    );
    expect(await screen.findByText("Not applied while casting")).toBeTruthy();
  });

  it("keeps crossfeed and crossfade when both settings are open", async () => {
    render(
      <>
        <CrossfadeSection />
        <SoundSection outputId="dac" outputName="DAC" casting={false} dsd={false} compact />
      </>,
      { wrapper: SoundProvider },
    );
    fireEvent.click(await screen.findByRole("checkbox", { name: /Crossfade between tracks/ }));
    fireEvent.click(screen.getByRole("radio", { name: "Light" }));
    await waitFor(() =>
      expect(calls.at(-1)?.[1]).toMatchObject({
        save: true,
        s: { crossfade: { enabled: true }, outputs: { dac: { crossfeed: "light" } } },
      }),
    );
  });

  it("turns crossfade on from Settings", async () => {
    render(<CrossfadeSection />, { wrapper: SoundProvider });
    fireEvent.click(await screen.findByRole("checkbox", { name: /Crossfade between tracks/ }));
    await waitFor(() =>
      expect(calls.at(-1)?.[1]).toMatchObject({ save: true, s: { crossfade: { enabled: true } } }),
    );
  });

  it("saves smart fades with the length and mentions battery only on a phone", async () => {
    store = { ...store, crossfade: { enabled: true, seconds: 4 } };
    const { rerender } = render(<CrossfadeSection />, { wrapper: SoundProvider });
    fireEvent.click(await screen.findByRole("checkbox", { name: /Smart fades/ }));
    await waitFor(() =>
      expect(calls.at(-1)?.[1]).toEqual({
        save: true,
        s: { ...store, crossfade: { enabled: true, seconds: 4, smart: true } },
      }),
    );
    expect(screen.getByRole("slider", { name: "Maximum overlap" })).toBeTruthy();
    expect(screen.queryByText(/extra battery/)).toBeNull();
    rerender(<CrossfadeSection phone />);
    expect(screen.getByText(/extra battery/)).toBeTruthy();
  });

  it("turns loudness normalization on for older settings and keeps the rest", async () => {
    store = { ...store, crossfade: { enabled: true, seconds: 4 } };
    render(<CrossfadeSection />, { wrapper: SoundProvider });
    fireEvent.click(await screen.findByRole("radio", { name: "Track" }));
    await waitFor(() =>
      expect(calls.at(-1)?.[1]).toEqual({
        save: true,
        s: {
          ...store,
          normalization: { ...DEFAULT_NORMALIZATION, mode: "track" },
        },
      }),
    );
    // The target plays while it moves and is saved when it's let go.
    const target = screen.getByRole("slider", { name: "Target loudness" });
    fireEvent.change(target, { target: { value: "-14" } });
    await waitFor(() =>
      expect(calls.at(-1)?.[1]).toMatchObject({
        save: false,
        s: { normalization: { mode: "track", targetLufs: -14 } },
      }),
    );
    fireEvent.pointerUp(target);
    await waitFor(() =>
      expect(calls.at(-1)?.[1]).toMatchObject({
        save: true,
        s: { crossfade: { seconds: 4 }, normalization: { mode: "track", targetLufs: -14 } },
      }),
    );
  });

  it("explains measuring on a phone and shows how far it has got", async () => {
    store = { ...store, normalization: { ...DEFAULT_NORMALIZATION, mode: "album" } };
    const snapshot = {
      folders: [],
      scan: null,
      loaded: true,
      unavailable: false,
      error: null,
      loudness: { enabled: true, running: true, pending: 12 },
    };
    const device = {
      subscribe: () => () => undefined,
      getSnapshot: () => snapshot,
    } as unknown as DeviceStore;
    render(
      <DeviceStoreProvider value={device}>
        <SoundProvider>
          <CrossfadeSection phone />
        </SoundProvider>
      </DeviceStoreProvider>,
    );
    expect(await screen.findByText(/uses some CPU and battery/)).toBeTruthy();
    expect(screen.getByRole("status").textContent).toBe(
      "Measuring music on this device: 12 tracks to go.",
    );
  });

  it("pauses history on this device", async () => {
    render(<HistorySection />);
    fireEvent.click(await screen.findByRole("checkbox", { name: /Pause history/ }));
    expect(calls.at(-1)).toEqual(["history", { paused: true }]);
  });

  it("offers to add the Quick Settings tile", async () => {
    render(<CrossfadeSection />, { wrapper: SoundProvider });
    fireEvent.click(await screen.findByRole("button", { name: "Add to Quick Settings" }));
    expect(calls.at(-1)).toEqual(["addTile", null]);
  });
});
