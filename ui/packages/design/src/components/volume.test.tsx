import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { VolumeButton, VolumeControl, VolumePanel } from "./Volume";

afterEach(cleanup);

describe("Volume", () => {
  it("toggles mute with a pressed button and names a group's slider", () => {
    const muted = vi.fn();
    const level = vi.fn();
    render(<VolumeControl level={40} onLevel={level} muted onMuted={muted} label="Group volume" />);
    const mute = screen.getByRole("button", { name: "Mute" });
    expect(mute.getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(mute);
    expect(muted).toHaveBeenCalledWith(false);
    const slider = screen.getByRole("slider", { name: "Group volume" });
    expect(slider.getAttribute("aria-valuetext")).toBe("Muted, 40 percent");
    fireEvent.change(slider, { target: { value: "0" } });
    expect(level).toHaveBeenCalledWith(0);
  });

  it("hides mute when the output can't report it", () => {
    render(<VolumeControl level={40} onLevel={() => undefined} />);
    expect(screen.queryByRole("button", { name: "Mute" })).toBeNull();
    expect(screen.getByRole("slider", { name: "Volume" })).toBeTruthy();
  });

  it("steps the level from the phone sheet and stops at the ends", () => {
    const step = vi.fn();
    const { rerender } = render(<VolumePanel level={50} onLevel={() => undefined} onStep={step} />);
    fireEvent.click(screen.getByRole("button", { name: "Turn down" }));
    fireEvent.click(screen.getByRole("button", { name: "Turn up" }));
    expect(step.mock.calls).toEqual([[-2], [2]]);
    rerender(<VolumePanel level={100} onLevel={() => undefined} onStep={step} />);
    expect(screen.getByRole("button", { name: "Turn up" })).toHaveProperty("disabled", true);
  });

  it("says where the volume applies on the phone button", () => {
    const open = vi.fn();
    render(<VolumeButton level={38} name="Kitchen" onOpen={open} />);
    fireEvent.click(screen.getByRole("button", { name: "Volume on Kitchen: 38%. Change" }));
    expect(open).toHaveBeenCalled();
  });
});
