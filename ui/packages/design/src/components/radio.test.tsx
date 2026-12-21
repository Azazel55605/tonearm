import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { DiscoverySlider, RadioControls, discoveryText, type RadioState } from "./Radio";
import { QueueView } from "./Queue";

afterEach(cleanup);

const playing: RadioState = {
  discovery: 50,
  continuing: true,
  pending: false,
  exhausted: false,
  error: null,
};

describe("Radio", () => {
  it("names the balance in words", () => {
    expect(discoveryText(0)).toBe("Familiar");
    expect(discoveryText(30)).toBe("Mostly familiar");
    expect(discoveryText(50)).toBe("Balanced");
    expect(discoveryText(70)).toBe("Mostly discovery");
    expect(discoveryText(100)).toBe("Discovery");
  });

  it("commits the balance once, when the slider is let go", () => {
    const commit = vi.fn();
    render(<DiscoverySlider value={50} onCommit={commit} />);
    const slider = screen.getByRole("slider", { name: "Familiar or discovery" });
    expect(slider.getAttribute("aria-valuetext")).toBe("Balanced, 50 of 100");
    fireEvent.change(slider, { target: { value: "80" } });
    fireEvent.change(slider, { target: { value: "90" } });
    expect(commit).not.toHaveBeenCalled();
    expect(slider.getAttribute("aria-valuetext")).toBe("Discovery, 90 of 100");
    fireEvent.pointerUp(slider);
    fireEvent.blur(slider);
    expect(commit).toHaveBeenCalledTimes(1);
    expect(commit).toHaveBeenCalledWith(90);
  });

  it("offers to continue while off, and waits for the player", () => {
    const start = vi.fn();
    const { rerender } = render(
      <RadioControls radio={null} disabled onStart={start} onContinue={vi.fn()} onStop={vi.fn()} />,
    );
    const button = screen.getByRole("button", { name: "Continue with similar music" });
    expect(button).toHaveProperty("disabled", true);
    rerender(<RadioControls radio={null} onStart={start} onContinue={vi.fn()} onStop={vi.fn()} />);
    fireEvent.click(button);
    expect(start).toHaveBeenCalled();
  });

  it("shows the balance, progress and stop while on", () => {
    const stop = vi.fn();
    const { rerender } = render(
      <RadioControls
        radio={{ ...playing, pending: true }}
        onStart={vi.fn()}
        onContinue={vi.fn()}
        onStop={stop}
      />,
    );
    expect(screen.getByText("Continuing with similar music")).toBeTruthy();
    expect(screen.getByRole("status").textContent).toBe("Finding more music…");
    fireEvent.click(screen.getByRole("button", { name: "Stop radio" }));
    expect(stop).toHaveBeenCalled();
    rerender(
      <RadioControls
        radio={{ ...playing, continuing: false, exhausted: true }}
        onStart={vi.fn()}
        onContinue={vi.fn()}
        onStop={stop}
      />,
    );
    expect(screen.getByText("Station")).toBeTruthy();
    expect(screen.getByRole("status").textContent).toMatch(/Nothing new to add/);
  });

  it("explains a problem and tries again at the same balance", () => {
    const retry = vi.fn();
    render(
      <RadioControls
        radio={{ ...playing, discovery: 30, error: "The server is busy" }}
        onStart={vi.fn()}
        onContinue={retry}
        onStop={vi.fn()}
      />,
    );
    expect(screen.getByRole("alert").textContent).toMatch(/The server is busy/);
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(retry).toHaveBeenCalledWith(30);
  });

  it("sits below the queue", () => {
    render(
      <QueueView
        queue={{ history: [], upNext: [], context: { label: "Album", items: [] } }}
        onMoveUpNext={vi.fn()}
        onMoveContext={vi.fn()}
        onRemove={vi.fn()}
        onClear={vi.fn()}
        footer={<p>Radio here</p>}
      />,
    );
    expect(screen.getByText("Radio here")).toBeTruthy();
  });
});
