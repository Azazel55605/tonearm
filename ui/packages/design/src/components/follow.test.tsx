import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { demoBitPerfectPath as signalPath } from "../demo";
import { MiniPlayer, PositionBar, Transport, type NowPlayingTrack } from "./Player";

afterEach(cleanup);
const track: NowPlayingTrack = {
  id: 1,
  title: "Low Tide",
  artist: "The Northern Sound",
  album: "Harbour",
  durationSec: 200,
};
const onLeave = vi.fn();
const onRejoin = vi.fn();
const live = { name: "House radio", live: true, onLeave, onRejoin };
const away = { ...live, live: false };

it("keeps only play and pause while following a station", () => {
  render(<Transport playing follow={live} onPlayPause={vi.fn()} onNext={vi.fn()} />);
  expect(screen.getAllByRole("button")).toHaveLength(1);
});

it("replaces seeking with Live and Leave, then offers the way back", () => {
  const bar = { position: 3, duration: 200, onSeek: vi.fn() };
  const view = render(<PositionBar {...bar} follow={live} />);
  expect(screen.queryByRole("slider")).toBeNull();
  screen.getByRole("button", { name: "Leave House radio" }).click();
  expect(onLeave).toHaveBeenCalled();
  view.rerender(<PositionBar {...bar} follow={away} />);
  expect(screen.getByRole("slider")).toBeTruthy();
  screen.getByRole("button", { name: /Rejoin/ }).click();
  expect(onRejoin).toHaveBeenCalled();
});

it("names the station in the mini player and offers to rejoin it", () => {
  const props = { track, playing: true, position: 0, signalPath, onPlayPause: vi.fn() };
  const view = render(<MiniPlayer {...props} follow={live} onExpand={vi.fn()} />);
  expect(screen.getByText("Live · House radio")).toBeTruthy();
  view.rerender(<MiniPlayer {...props} follow={away} onExpand={vi.fn()} />);
  expect(screen.getByText("The Northern Sound")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Rejoin House radio live" })).toBeTruthy();
});
