import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { demoBitPerfectPath, demoDetails, demoPlaylist } from "../demo";
import { MiniPlayer, PlayerBar, Transport, type NowPlayingTrack } from "./Player";
import { MobileNowPlaying, NowPlayingView } from "./NowPlayingView";

afterEach(cleanup);

const station: NowPlayingTrack = {
  ...(demoPlaylist[0] as NowPlayingTrack),
  title: "Harbour FM",
  album: "Indie · 128 kbps",
  durationSec: 0,
  live: true,
};

describe("Live stations", () => {
  it("stops instead of pausing, and plays again", () => {
    const stop = vi.fn();
    const playPause = vi.fn();
    const { rerender } = render(<Transport live playing onPlayPause={playPause} onStop={stop} />);
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(stop).toHaveBeenCalled();
    rerender(<Transport live playing={false} onPlayPause={playPause} onStop={stop} />);
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    expect(playPause).toHaveBeenCalled();
  });

  it("shows Live in place of seeking in the player bar and mini player", () => {
    render(
      <PlayerBar
        track={station}
        playing
        onPlayPause={() => {}}
        position={30}
        onSeek={() => {}}
        signalPath={demoBitPerfectPath}
        outputName="USB DAC"
      />,
    );
    expect(screen.getByText("Live")).toBeTruthy();
    expect(screen.queryByRole("slider", { name: "Seek" })).toBeNull();
    cleanup();
    const { container } = render(
      <MiniPlayer
        track={station}
        playing
        position={30}
        onPlayPause={() => {}}
        onExpand={() => {}}
        signalPath={demoBitPerfectPath}
      />,
    );
    expect(container.querySelector(".ta-mini-player__progress")).toBeNull();
    expect(screen.getByRole("button", { name: "Stop" })).toBeTruthy();
  });

  it("leaves out lyrics on both Now playing screens", () => {
    const shared = {
      track: station,
      playing: true,
      position: 1,
      signalPath: demoBitPerfectPath,
      lyrics: null,
      details: demoDetails(station),
      queue: null,
      onSeek: () => {},
      onClose: () => {},
    };
    render(<MobileNowPlaying {...shared} onPlayPause={() => {}} />);
    expect(screen.queryByRole("button", { name: "Lyrics" })).toBeNull();
    expect(screen.getByText("Live")).toBeTruthy();
    expect(screen.queryByRole("slider", { name: "Seek" })).toBeNull();
    cleanup();
    render(<NowPlayingView {...shared} tab="lyrics" onTabChange={() => {}} />);
    expect(screen.queryByRole("tab", { name: "Lyrics" })).toBeNull();
    expect(screen.getByRole("tab", { name: "Queue" }).getAttribute("aria-selected")).toBe("true");
  });
});

describe("Generated sound", () => {
  it("shows its settings in place of lyrics on both Now playing screens", () => {
    const track = demoPlaylist[0] as NowPlayingTrack;
    const shared = {
      track,
      playing: true,
      position: 1,
      signalPath: demoBitPerfectPath,
      lyrics: null,
      soundSettings: <p>Fireplace controls</p>,
      details: demoDetails(track),
      queue: null,
      onSeek: () => {},
      onClose: () => {},
    };
    render(<MobileNowPlaying {...shared} onPlayPause={() => {}} />);
    expect(screen.queryByRole("button", { name: "Lyrics" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Sound settings" }));
    expect(screen.getByText("Fireplace controls")).toBeTruthy();
    cleanup();
    // A tab left on Lyrics opens the sound settings instead.
    render(<NowPlayingView {...shared} tab="lyrics" onTabChange={() => {}} />);
    expect(screen.queryByRole("tab", { name: "Lyrics" })).toBeNull();
    expect(screen.getByRole("tab", { name: "Sound settings" }).getAttribute("aria-selected")).toBe(
      "true",
    );
    expect(screen.getByText("Fireplace controls")).toBeTruthy();
  });
});
