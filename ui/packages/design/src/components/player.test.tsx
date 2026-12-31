import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import example from "../../../../../fixtures/signal-path.example.json";
import { parseSignalPath } from "../types/signalPath";
import { MiniPlayer, PlayerBar } from "./Player";

afterEach(cleanup);

const track = { title: "First Light", artist: "North Harbour", album: "", durationSec: 90 };
const path = parseSignalPath(example);
const noop = () => {};
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });

describe("a player waiting for its output", () => {
  it("says what it's doing in place of the artist, and can't be pressed", () => {
    render(
      <PlayerBar
        track={track}
        signalPath={path}
        status="Connecting…"
        disabled
        playing={false}
        position={0}
        onPlayPause={noop}
        onPrevious={noop}
        onNext={noop}
        onSeek={noop}
        outputName="Den"
        onOpenOutput={noop}
        onOpenSignalPath={noop}
        onOpenNowPlaying={noop}
      />,
    );
    expect(screen.getByText("Connecting…")).toBeTruthy();
    expect(screen.queryByText("North Harbour")).toBeNull();
    for (const name of ["Previous", "Play", "Next"]) expect(button(name).disabled).toBe(true);
  });

  it("does the same in the mini player", () => {
    render(
      <MiniPlayer
        track={track}
        signalPath={path}
        status="Buffering…"
        disabled
        playing
        position={0}
        onPlayPause={noop}
        onExpand={noop}
      />,
    );
    expect(screen.getByText("Buffering…")).toBeTruthy();
    expect(button("Pause").disabled).toBe(true);
  });
});
