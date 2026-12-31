import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import example from "../../../../../fixtures/signal-path.example.json";
import { parseSignalPath } from "../types/signalPath";
import { IconButton } from "./Button";
import { Dialog } from "./Dialog";
import { SignalPathPanel, SignalTrace } from "./SignalPath";
import { StatusBadge } from "./Status";
import { ToastRegion } from "./Toast";
import { ArtMosaic } from "./Library";
import { Artwork } from "./Artwork";
import { ReorderableList } from "./Queue";
import { PlayerFlyout, signalSummary } from "./PlayerFlyout";
import { PlayerBar } from "./Player";
import { formatDuration } from "../util";

const path = parseSignalPath(example);

describe("StatusBadge", () => {
  it("always carries a text label, not colour alone", () => {
    render(<StatusBadge status="bitPerfect" />);
    expect(screen.getByText("Bit-perfect")).toBeTruthy();
  });
});

describe("SignalTrace", () => {
  it("describes the path for screen readers", () => {
    render(<SignalTrace path={path} />);
    const img = screen.getByRole("img");
    expect(img.getAttribute("aria-label")).toBe(
      "Signal path, Modified. Processing: Resampled to 48 kHz.",
    );
  });

  it("keeps five positions even when stages are missing", () => {
    const { container } = render(<SignalTrace path={{ stages: path.stages.slice(0, 2) }} />);
    const segs = container.querySelectorAll(".ta-trace__segment");
    expect(segs).toHaveLength(5);
    expect(segs[4]?.getAttribute("data-status")).toBe("absent");
  });
});

describe("SignalPathPanel", () => {
  it("shows configured and reported values side by side", () => {
    render(<SignalPathPanel path={path} />);
    expect(screen.getByRole("heading", { name: "Processing: Resampled to 48 kHz" })).toBeTruthy();
    expect(screen.getAllByText("not reported")).toHaveLength(2);
    expect(screen.getByText("sinc, 48 kHz").closest("tr")?.hasAttribute("data-mismatch")).toBe(
      true,
    );
  });
});

describe("IconButton", () => {
  it("exposes its label as the accessible name", async () => {
    const onClick = vi.fn();
    render(<IconButton label="Next" icon={<span />} onClick={onClick} />);
    await userEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(onClick).toHaveBeenCalledOnce();
  });
});

describe("Dialog", () => {
  it("closes from its close button", async () => {
    const onClose = vi.fn();
    render(
      <Dialog open onClose={onClose} title="Add library folder">
        body
      </Dialog>,
    );
    await userEvent.click(screen.getByRole("button", { name: "Close", hidden: true }));
    expect(onClose).toHaveBeenCalled();
  });
});

describe("formatDuration", () => {
  it.each([
    [0, "0:00"],
    [245, "4:05"],
    [3725, "1:02:05"],
  ])("%d → %s", (s, out) => expect(formatDuration(s)).toBe(out));
});

describe("toasts", () => {
  it("announces problems as alerts and can be dismissed", () => {
    const onDismiss = vi.fn();
    render(
      <ToastRegion
        toasts={[
          { id: "a", message: "Back online" },
          { id: "b", message: "Couldn't play", tone: "problem" },
        ]}
        onDismiss={onDismiss}
      />,
    );
    expect(screen.getByRole("status").textContent).toContain("Back online");
    expect(screen.getByRole("alert").textContent).toContain("Couldn't play");
    fireEvent.click(screen.getAllByRole("button", { name: "Dismiss" })[1] as HTMLElement);
    expect(onDismiss).toHaveBeenCalledWith("b");
  });
});

describe("playlist pieces", () => {
  it("draws four covers as a mosaic, fewer as one cover", () => {
    const { container, rerender } = render(<ArtMosaic urls={["a", "b", "c", "d"]} seed="x" />);
    expect(container.querySelectorAll(".ta-art-mosaic > *")).toHaveLength(4);
    rerender(<ArtMosaic urls={["a"]} seed="x" />);
    expect(container.querySelector(".ta-art-mosaic")).toBeNull();
  });

  it("shows rows that can't move or play", () => {
    render(
      <ReorderableList
        label="Tracks"
        items={[
          { id: "1", title: "Here", artist: "A", durationSec: 1 },
          {
            id: "2",
            title: "Gone",
            artist: "A",
            durationSec: 0,
            note: "Unavailable",
            unplayable: true,
          },
        ]}
        reorderable={false}
        onMove={() => {}}
        onRemove={() => {}}
        removeLabel={(t) => `Remove ${t} from Mix`}
      />,
    );
    expect(screen.queryByRole("button", { name: /^Move/ })).toBeNull();
    expect(screen.getByText(/Unavailable/)).toBeTruthy();
    expect(screen.getByRole("button", { name: /^Gone/ }).hasAttribute("disabled")).toBe(true);
    expect(screen.getByRole("button", { name: "Remove Gone from Mix" })).toBeTruthy();
  });
});

describe("PlayerBar", () => {
  beforeEach(cleanup);
  it("lights the bar only when asked and keeps a cover in place during transitions", () => {
    const props = {
      track: { title: "Blue Room", artist: "Ada", album: "Rooms", durationSec: 245 },
      playing: true,
      position: 0,
      onSeek: vi.fn(),
      onPlayPause: vi.fn(),
      onPrevious: vi.fn(),
      onNext: vi.fn(),
      shuffle: false,
      onShuffle: vi.fn(),
      repeat: "off" as const,
      onRepeat: vi.fn(),
      signalPath: path,
      outputName: "USB DAC",
    };
    const { container, rerender } = render(<PlayerBar {...props} />);
    expect(container.querySelector(".ta-player-bar__glow")).toBeNull();
    // Only one cover is lifted out by a view transition; the other keeps its place in the bar.
    rerender(<PlayerBar {...props} artTransitionName="now-art" />);
    const covers = [...container.querySelectorAll<HTMLElement>(".ta-player-bar__art > *")];
    expect(covers.map((c) => c.getAttribute("style")?.includes("now-art") ?? false)).toEqual([
      false,
      true,
    ]);
    rerender(<PlayerBar {...props} glow />);
    expect(container.querySelector(".ta-player-bar__glow")?.getAttribute("aria-hidden")).toBe(
      "true",
    );
  });
});

describe("PlayerBar output", () => {
  it("is an icon named after the output in use", async () => {
    const open = vi.fn();
    const noop = () => {};
    render(
      <PlayerBar
        track={{ title: "Rooms", artist: "Ada", album: "Rooms", durationSec: 60 }}
        playing={false}
        position={0}
        onSeek={noop}
        onPlayPause={noop}
        onPrevious={noop}
        onNext={noop}
        signalPath={path}
        outputName="USB DAC"
        onOpenOutput={open}
      />,
    );
    const button = screen.getByRole("button", { name: "Output: USB DAC. Choose another" });
    expect(button.textContent).toBe("");
    expect(button.title).toContain("USB DAC");
    await userEvent.click(button);
    expect(open).toHaveBeenCalled();
  });
});

describe("PlayerFlyout", () => {
  beforeEach(cleanup);
  const handlers = () => ({
    onSeek: vi.fn(),
    onPlayPause: vi.fn(),
    onPrevious: vi.fn(),
    onNext: vi.fn(),
    onShuffle: vi.fn(),
    onRepeat: vi.fn(),
    onOpenSignalPath: vi.fn(),
    onOpenOutput: vi.fn(),
    onPin: vi.fn(),
    onClose: vi.fn(),
    onOpenApp: vi.fn(),
  });
  const track = { title: "Blue Room", artist: "Ada", album: "Rooms", durationSec: 245 };

  it("shows the track, its signal path and what plays next", async () => {
    const h = handlers();
    render(
      <PlayerFlyout
        {...h}
        track={track}
        playing
        position={30}
        shuffle={false}
        repeat="off"
        signalPath={path}
        outputName="USB DAC"
        next={{ title: "Green Room", artist: "Ada" }}
        pinned={false}
      />,
    );
    expect(screen.getByText("Ada · Rooms")).toBeTruthy();
    expect(screen.getByText("Modified")).toBeTruthy();
    expect(screen.getByText(/Green Room — Ada/)).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "Pause" }));
    expect(h.onPlayPause).toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: /Show signal path/ }));
    expect(h.onOpenSignalPath).toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Output: USB DAC. Choose another" }));
    expect(h.onOpenOutput).toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Keep open" }));
    expect(h.onPin).toHaveBeenCalledWith(true);
  });

  it("lights the panel with the cover only when asked and something plays", () => {
    const h = handlers();
    const props = {
      ...h,
      playing: true,
      position: 0,
      shuffle: false,
      repeat: "off" as const,
      signalPath: path,
      outputName: "USB DAC",
      pinned: false,
    };
    const { container, rerender } = render(<PlayerFlyout {...props} track={track} />);
    expect(container.querySelector(".ta-flyout__glow")).toBeNull();
    rerender(<PlayerFlyout {...props} track={track} glow />);
    expect(container.querySelector(".ta-flyout__glow")?.getAttribute("aria-hidden")).toBe("true");
    rerender(<PlayerFlyout {...props} track={null} glow />);
    expect(container.querySelector(".ta-flyout__glow")).toBeNull();
  });

  it("offers only Open Tonearm when nothing plays, and closes on Escape", () => {
    const h = handlers();
    render(
      <PlayerFlyout
        {...h}
        track={null}
        playing={false}
        position={0}
        shuffle={false}
        repeat="off"
        signalPath={{ stages: [] }}
        outputName="USB DAC"
        pinned
      />,
    );
    expect(screen.getByText("Nothing playing")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Play" })).toBeNull();
    expect(screen.getByRole("button", { name: "Keep open" }).getAttribute("aria-pressed")).toBe(
      "true",
    );
    fireEvent.keyDown(window, { key: "Escape" });
    expect(h.onClose).toHaveBeenCalled();
  });
});

describe("signalSummary", () => {
  it("gives the overall status and the format that reaches the output", () => {
    expect(signalSummary(path).status).toBe("modified");
    expect(signalSummary({ stages: [] })).toEqual({ status: "unknown", format: null });
  });
});

describe("Artwork", () => {
  it("can draw the glow from a different image than the cover", () => {
    const { container } = render(
      <Artwork src="moving.svg" glowSrc="still.svg" seed="x" alt="Cover" glow />,
    );
    expect(container.querySelector(".ta-artwork__glow")?.getAttribute("src")).toBe("still.svg");
    expect(screen.getByAltText("Cover").getAttribute("src")).toBe("moving.svg");
    cleanup();
    render(<Artwork src="cover.svg" seed="x" alt="Cover" glow />);
    expect(document.querySelector(".ta-artwork__glow")?.getAttribute("src")).toBe("cover.svg");
  });
});
