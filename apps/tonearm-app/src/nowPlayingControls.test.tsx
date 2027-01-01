// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { NO_EXTRAS, NowPlayingControls } from "./NowPlayingControls";

afterEach(cleanup);

it("starts with both controls hidden and turns on one at a time", () => {
  const change = vi.fn();
  render(<NowPlayingControls value={NO_EXTRAS} desktop onChange={change} />);
  const loop = screen.getByRole<HTMLInputElement>("checkbox", { name: /A–B loop/ });
  const glitch = screen.getByRole<HTMLInputElement>("checkbox", { name: /Mark a glitch/ });
  expect([loop.checked, glitch.checked]).toEqual([false, false]);
  fireEvent.click(loop);
  expect(change).toHaveBeenLastCalledWith({ loop: true, glitch: false });
  fireEvent.click(glitch);
  expect(change).toHaveBeenLastCalledWith({ loop: false, glitch: true });
});
