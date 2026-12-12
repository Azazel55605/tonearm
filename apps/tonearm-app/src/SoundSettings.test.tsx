import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { flatGraphic, type SoundStore } from "@tonearm/design";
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
}));

const { CrossfadeSection, SoundSection } = await import("./SoundSettings");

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
    );
    fireEvent.click(await screen.findByRole("radio", { name: "Strong" }));
    const [, last] = calls.at(-1) ?? [];
    expect(last).toMatchObject({
      save: true,
      s: { outputs: { "hw:DAC": { crossfeed: "strong" } } },
    });
  });

  it("says when the settings don't apply", async () => {
    render(
      <SoundSection outputId="hw:DAC" outputName="USB DAC" casting dsd={false} compact={false} />,
    );
    expect(await screen.findByText("Not applied while casting")).toBeTruthy();
  });

  it("turns crossfade on from Settings", async () => {
    render(<CrossfadeSection />);
    fireEvent.click(await screen.findByRole("checkbox", { name: /Crossfade between tracks/ }));
    await waitFor(() =>
      expect(calls.at(-1)?.[1]).toMatchObject({ save: true, s: { crossfade: { enabled: true } } }),
    );
  });
});
