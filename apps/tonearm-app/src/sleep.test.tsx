import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import type * as Bridge from "./bridge";

const set = vi.fn((mode: string, minutes?: number) =>
  Promise.resolve({ mode, endsAt: minutes ? 99 : null }),
);
vi.mock("./bridge", async (original) => ({
  ...(await original<typeof Bridge>()),
  inTauri: () => true,
  sleep: {
    get: () => Promise.resolve({ mode: "off", endsAt: null }),
    set,
    listen: () => Promise.resolve(() => {}),
    onError: () => Promise.resolve(() => {}),
  },
}));

const { useSleepTimer } = await import("./sleep");

afterEach(cleanup);

function Probe() {
  const timer = useSleepTimer();
  if (!timer) return <p>none</p>;
  return (
    <button type="button" onClick={() => timer.choose({ mode: "minutes", minutes: 45 })}>
      {timer.state.mode}
    </button>
  );
}

it("loads the timer and sets a new one", async () => {
  render(<Probe />);
  const button = await screen.findByRole("button", { name: "off" });
  button.click();
  await waitFor(() => expect(screen.getByRole("button", { name: "minutes" })).toBeTruthy());
  expect(set).toHaveBeenCalledWith("minutes", 45);
});
