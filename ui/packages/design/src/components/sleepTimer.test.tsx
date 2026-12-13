import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { SleepTimer, sleepRemaining } from "./SleepTimer";

afterEach(cleanup);

describe("sleep timer", () => {
  it("says what's left", () => {
    expect(sleepRemaining({ mode: "off", endsAt: null }, 0)).toBeNull();
    expect(sleepRemaining({ mode: "minutes", endsAt: 23 * 60_000 - 5_000 }, 0)).toBe("23 min");
    expect(sleepRemaining({ mode: "minutes", endsAt: 1_000 }, 0)).toBe("1 min");
    expect(sleepRemaining({ mode: "track", endsAt: null }, 0)).toBe("End of track");
    expect(sleepRemaining({ mode: "album", endsAt: null }, 0)).toBe("End of album");
  });

  it("offers the choices and sets one", async () => {
    const choose = vi.fn();
    render(<SleepTimer state={{ mode: "off", endsAt: null }} onChoose={choose} sheet />);
    await userEvent.click(screen.getByRole("button", { name: "Sleep timer" }));
    const items = screen.getAllByRole("menuitem", { hidden: true }).map((i) => i.textContent);
    expect(items).toEqual(["15 min", "30 min", "45 min", "60 min", "End of track", "End of album"]);
    await userEvent.click(screen.getByRole("menuitem", { name: "30 min", hidden: true }));
    expect(choose).toHaveBeenCalledWith({ mode: "minutes", minutes: 30 });
  });

  it("shows a running timer and offers to cancel it", async () => {
    const choose = vi.fn();
    render(<SleepTimer state={{ mode: "track", endsAt: null }} onChoose={choose} sheet />);
    const button = screen.getByRole("button", { name: "Sleep timer: End of track" });
    expect(button.getAttribute("aria-pressed")).toBe("true");
    expect(button.textContent).toContain("End of track");
    await userEvent.click(button);
    await userEvent.click(screen.getByRole("menuitem", { name: "Cancel timer", hidden: true }));
    expect(choose).toHaveBeenCalledWith({ mode: "off" });
  });
});
