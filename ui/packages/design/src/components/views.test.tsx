import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { demoBitPerfectPath, demoDetails, demoLyrics, demoQueue, demoSessions } from "../demo";
import { useSwipe } from "../useSwipe";
import { activeLine, LyricsView } from "./Lyrics";
import { describeDelivery } from "./NowStreaming";
import { moveItem, QueueView, ReorderableList } from "./Queue";
import { Tabs } from "./Tabs";
import { SeekBar } from "./Player";
import { MobileNowPlaying, NowPlayingView, type NowPlayingTab } from "./NowPlayingView";
import { Dialog } from "./Dialog";
import { initializeMaterials } from "../materials";

afterEach(cleanup);

describe("Seek bar", () => {
  // The native slider's value never changes here, as in WebKitGTK while the pointer is captured.
  it.each([
    ["touch", undefined],
    ["mouse", undefined],
    ["mouse", [10, 45, 87]],
  ])("previews a %s drag through playback ticks and seeks once on release", (type, waveform) => {
    const seek = vi.fn();
    const bar = (position: number) => (
      <SeekBar position={position} duration={120} onSeek={seek} waveform={waveform} />
    );
    const { rerender } = render(bar(12));
    const input = screen.getByRole("slider", { name: "Seek" });
    // 240px of travel between the 7px insets: 2px a second.
    input.getBoundingClientRect = () => new DOMRect(100, 0, 254, 24);
    const pointer = (sec: number) => ({
      pointerId: 7,
      isPrimary: true,
      pointerType: type,
      button: 0,
      buttons: 1,
      clientX: 107 + sec * 2,
    });
    fireEvent.pointerDown(input, pointer(20));
    fireEvent.pointerMove(input, pointer(68));
    rerender(bar(13));
    expect(input.getAttribute("aria-valuetext")).toBe("1:08 of 2:00");
    // Positions between the slider's whole-second steps, so the fill follows the pointer.
    fireEvent.pointerMove(input, pointer(68.5));
    expect(input.closest<HTMLElement>(".ta-seek")?.style.getPropertyValue("--seek-fill")).toBe(
      `${(100 * 68.5) / 120}%`,
    );
    expect(seek).not.toHaveBeenCalled();
    fireEvent.pointerUp(input, pointer(68.5));
    expect(seek.mock.calls).toEqual([[68.5]]);
    // Past the end stops at the end, and a cancelled drag doesn't seek.
    fireEvent.pointerDown(input, pointer(22));
    fireEvent.pointerMove(input, pointer(500));
    expect(input.getAttribute("aria-valuetext")).toBe("2:00 of 2:00");
    fireEvent.pointerCancel(input, pointer(500));
    expect(seek).toHaveBeenCalledTimes(1);
    // The keyboard changes the native slider and seeks at once.
    fireEvent.change(input, { target: { value: "14" } });
    expect(seek).toHaveBeenLastCalledWith(14);
  });

  it("lets go when the mouse comes back without its button pressed", () => {
    const seek = vi.fn();
    render(<SeekBar position={12} duration={120} onSeek={seek} />);
    const input = screen.getByRole("slider", { name: "Seek" });
    input.getBoundingClientRect = () => new DOMRect(100, 0, 254, 24);
    const mouse = { pointerId: 1, isPrimary: true, pointerType: "mouse", button: 0 };
    fireEvent.pointerDown(input, { ...mouse, buttons: 1, clientX: 147 });
    expect(input.getAttribute("aria-valuetext")).toBe("0:20 of 2:00");
    fireEvent.pointerMove(input, { ...mouse, buttons: 0, clientX: 247 });
    fireEvent.pointerMove(input, { ...mouse, buttons: 0, clientX: 267 });
    expect(input.getAttribute("aria-valuetext")).toBe("0:12 of 2:00");
    expect(seek).not.toHaveBeenCalled();
    // The browser's own thumb drag never starts, and the keyboard still works afterwards.
    expect(fireEvent.mouseDown(input)).toBe(false);
    expect(document.activeElement).toBe(input);
  });
});

describe("Touch navigation", () => {
  it("activates a tapped browse link once even if WebView omits the click after a swipe", () => {
    const open = vi.fn();
    const back = vi.fn();
    function Pane() {
      return (
        <section {...useSwipe({ right: back, tapSelector: "[data-browse-link]" })}>
          <button data-browse-link="" onClick={open}>
            Open folder
          </button>
        </section>
      );
    }
    render(<Pane />);
    const link = screen.getByRole("button", { name: "Open folder" });
    const pointer = {
      pointerId: 7,
      isPrimary: true,
      pointerType: "touch",
      button: 0,
      clientX: 20,
      clientY: 15,
    };
    const touch = { identifier: 7, clientX: 20, clientY: 15 };
    fireEvent.pointerDown(link, pointer);
    fireEvent.touchStart(link, { touches: [touch] });
    fireEvent.pointerUp(link, pointer);
    fireEvent.touchEnd(link, { changedTouches: [touch] });
    fireEvent.click(link, { detail: 1 });
    expect(open).toHaveBeenCalledOnce();
    fireEvent.pointerDown(link, pointer);
    fireEvent.touchStart(link, { touches: [touch] });
    fireEvent.pointerUp(link, { ...pointer, clientX: 100 });
    fireEvent.touchEnd(link, { changedTouches: [{ ...touch, clientX: 100 }] });
    expect(back).toHaveBeenCalledOnce();
    expect(open).toHaveBeenCalledOnce();
  });
  it("dismisses a sheet on a downward pull from the top and preserves scrolling inside it", () => {
    const close = vi.fn();
    const { container } = render(
      <Dialog open title="Details" variant="sheet" swipeToClose onClose={close}>
        <p>Track details</p>
      </Dialog>,
    );
    const dialog = container.querySelector("dialog");
    if (!dialog) throw new Error("Missing sheet");
    const body = screen.getByText("Track details");
    const point = (y: number) => [{ identifier: 7, clientX: 45, clientY: y }];
    const swipe = (from: number, to: number) => {
      fireEvent.touchStart(body, { touches: point(from) });
      fireEvent.touchMove(body, { changedTouches: point(to) });
      fireEvent.touchEnd(body, { changedTouches: point(to) });
    };
    const scroller = dialog.querySelector(".ta-dialog__body") as HTMLElement;
    scroller.scrollTop = 90;
    swipe(40, 120);
    scroller.scrollTop = 0;
    swipe(120, 40);
    expect(close).not.toHaveBeenCalled();
    fireEvent.touchStart(body, { touches: point(40) });
    fireEvent.touchMove(body, { changedTouches: point(190) });
    fireEvent.touchMove(body, { changedTouches: point(120) });
    fireEvent.touchEnd(body, { changedTouches: point(120) });
    expect(close).not.toHaveBeenCalled();
    swipe(40, 120);
    expect(close).toHaveBeenCalledOnce();
  });
  it("reverses a cover and title drag without skipping, then reuses the preview when a skip is confirmed", () => {
    const next = vi.fn();
    const first = {
      id: 1,
      title: "Opening",
      artist: "Field Unit",
      album: "Record",
      durationSec: 90,
    };
    const second = { ...first, id: 2, title: "Finale" };
    const renderTrack = (index: number) => (
      <MobileNowPlaying
        track={index ? second : first}
        queueIndex={index}
        previousTrack={index ? first : null}
        nextTrack={index ? null : second}
        playing
        position={1}
        signalPath={demoBitPerfectPath}
        lyrics={null}
        details={demoDetails(first)}
        queue={null}
        onSeek={() => {}}
        onPlayPause={() => {}}
        onClose={() => {}}
        onNext={next}
      />
    );
    const { container, rerender } = render(renderTrack(0));
    const cover = container.querySelector<HTMLElement>(".ta-np-mobile__main");
    const title = container.querySelector<HTMLElement>(".ta-np-mobile__title .ta-track-strip");
    if (!cover || !title) throw new Error("Missing track stage");
    Object.defineProperty(cover, "clientWidth", { value: 300 });
    const pos = (x: number) => ({
      pointerId: 7,
      isPrimary: true,
      pointerType: "touch",
      button: 0,
      clientX: x,
      clientY: 40,
    });
    const preview = screen.getByText("Finale");
    expect(cover.querySelectorAll('img[loading="eager"]')).toHaveLength(2);
    fireEvent.pointerDown(cover, pos(260));
    fireEvent.pointerMove(cover, pos(110));
    expect(title.style.getPropertyValue("--track-drag")).toBe("-50%");
    fireEvent.pointerMove(cover, pos(165));
    fireEvent.pointerUp(cover, pos(165));
    expect(next).not.toHaveBeenCalled();
    expect(title.style.getPropertyValue("--track-drag")).toBe("0%");
    expect(screen.getByRole("heading", { name: "Opening" })).toBeTruthy();
    fireEvent.pointerDown(cover, pos(260));
    fireEvent.pointerMove(cover, pos(110));
    fireEvent.pointerUp(cover, pos(110));
    expect(next).toHaveBeenCalledOnce();
    expect(
      preview.closest<HTMLElement>(".ta-track-slot")?.style.getPropertyValue("--track-slot"),
    ).toBe("0");
    rerender(renderTrack(1));
    expect(screen.getByRole("heading", { name: "Finale" })).toBe(preview);
    fireEvent.pointerDown(cover, pos(260));
    fireEvent.pointerUp(cover, pos(90));
    expect(next).toHaveBeenCalledOnce();
  });

  it("fades and slides only its layers as the player is pulled", () => {
    const track = { id: 1, title: "Opening", artist: "A", album: "B", durationSec: 90 };
    const player = (open: boolean) => (
      <MobileNowPlaying
        open={open}
        track={track}
        playing
        position={1}
        signalPath={demoBitPerfectPath}
        lyrics={null}
        details={demoDetails(track)}
        queue={null}
        onSeek={() => {}}
        onPlayPause={() => {}}
        onClose={() => {}}
      />
    );
    const { container, rerender } = render(player(true));
    const section = container.querySelector<HTMLElement>(".ta-np-mobile");
    if (!section) throw new Error("Missing player");
    Object.defineProperty(section, "clientHeight", { value: 500 });
    const opacity = () =>
      [".ta-np-focus", ".ta-np-mobile__ground", ".ta-np-mobile__body"].map(
        (layer) => container.querySelector<HTMLElement>(layer)?.style.opacity,
      );
    const body = section.querySelector<HTMLElement>(".ta-np-mobile__body");

    const handle = screen.getByRole("button", { name: "Close now playing" });
    const at = (clientY: number) => ({
      pointerId: 3,
      isPrimary: true,
      pointerType: "touch",
      button: 0,
      clientX: 100,
      clientY,
    });
    const own = section.getAttribute("style");
    fireEvent.pointerDown(handle, at(10));
    // Even before the swipe locks a direction, so a fast flick can't end in a fling.
    expect(fireEvent.touchMove(handle, { touches: [{ clientX: 100, clientY: 14 }] })).toBe(false);
    fireEvent.pointerMove(handle, at(160));
    expect(opacity()).toEqual(["0.75", "0.2", ""]);
    expect(body?.style.transform).toBe("translateY(150px)");
    // Anything set on the section is inherited and restyles the whole player every frame.
    expect(section.getAttribute("style")).toBe(own);
    expect(body?.getAttribute("style")).not.toContain("--");
    // A cancelled move keeps Android from ending the pull in a fling that eats the next tap.
    expect(fireEvent.touchMove(handle, { touches: [{ clientX: 100, clientY: 170 }] })).toBe(false);
    fireEvent.pointerCancel(handle, at(160));
    expect(opacity()).toEqual(["", "", ""]);
    expect(section.hasAttribute("data-dragging")).toBe(false);
    // The blur shows until the player has settled.
    expect(container.querySelector(".ta-np-focus")?.hasAttribute("data-moving")).toBe(true);
    rerender(player(false));
    expect(section.dataset.open).toBe("false");
  });

  it("recognises a flick on release and leaves cancelled drags and nested scrollers alone", () => {
    const back = vi.fn();
    const open = vi.fn();
    function Pane() {
      return (
        <section aria-label="Library" {...useSwipe({ right: back })}>
          <button onClick={open}>Album</button>
          <nav aria-label="Folder path" data-no-swipe />
        </section>
      );
    }
    render(<Pane />);
    const album = screen.getByRole("button", { name: "Album" });
    const path = screen.getByRole("navigation", { name: "Folder path" });
    const touch = { pointerId: 1, pointerType: "touch", isPrimary: true, button: 0 };
    const start = { ...touch, clientX: 20, clientY: 10 };
    const end = { ...touch, clientX: 95, clientY: 12 };
    fireEvent.pointerDown(album, start);
    fireEvent.pointerUp(album, end);
    fireEvent.click(album, { detail: 1 });
    expect(back).toHaveBeenCalledOnce();
    expect(open).not.toHaveBeenCalled();
    fireEvent.pointerDown(album, start);
    fireEvent.pointerCancel(album, end);
    fireEvent.pointerUp(album, end);
    fireEvent.pointerDown(path, start);
    fireEvent.pointerUp(path, end);
    expect(back).toHaveBeenCalledOnce();
    fireEvent.pointerDown(album, start);
    fireEvent.pointerUp(album, start);
    fireEvent.click(album, { detail: 1 });
    expect(open).toHaveBeenCalledOnce();
  });
});

describe("moveItem", () => {
  it("moves forwards and backwards", () => {
    expect(moveItem(["a", "b", "c", "d"], 0, 2)).toEqual(["b", "c", "a", "d"]);
    expect(moveItem(["a", "b", "c", "d"], 3, 1)).toEqual(["a", "d", "b", "c"]);
  });
});

describe("ReorderableList", () => {
  function Harness() {
    const [items, setItems] = useState(demoQueue().upNext);
    return (
      <ReorderableList
        items={items}
        label="Playing next"
        onMove={(f, t) => setItems((l) => moveItem(l, f, t))}
      />
    );
  }

  it("reorders with the keyboard and announces the move", async () => {
    render(<Harness />);
    const before = screen.getAllByRole("listitem").map((li) => li.textContent);
    await userEvent.click(screen.getByRole("button", { name: /^Move Carrier/ }));
    await userEvent.keyboard("{ArrowDown}");
    const after = screen.getAllByRole("listitem").map((li) => li.textContent);
    expect(after[1]).toBe(before[0]);
    expect(screen.getByText("Carrier moved to position 2 of 3")).toBeTruthy();
    // Focus stays on the moved item's handle so it can be moved again.
    expect(document.activeElement?.getAttribute("aria-label")).toMatch(/^Move Carrier/);
  });

  it("builds a long queue in steps as it is scrolled toward", () => {
    let reveal: (() => void) | undefined;
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(cb: (entries: { isIntersecting: boolean }[]) => void) {
          reveal = () => cb([{ isIntersecting: true }]);
        }
        observe() {}
        disconnect() {}
      },
    );
    const items = Array.from({ length: 100 }, (_, i) => ({
      id: `t${i}`,
      title: `Track ${i}`,
      artist: "Artist",
      durationSec: 60,
    }));
    try {
      render(<ReorderableList items={items} label="Queue" onMove={() => {}} />);
      const rows = () =>
        screen.getByRole("list", { name: "Queue" }).querySelectorAll(".ta-queue-row");
      expect(rows()).toHaveLength(30);
      act(() => reveal?.());
      expect(rows()).toHaveLength(90);
      act(() => reveal?.());
      expect(rows()).toHaveLength(100);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe("QueueView", () => {
  it("builds played tracks only when that section is opened", () => {
    const queue = demoQueue();
    const { container } = render(
      <QueueView
        queue={queue}
        onMoveUpNext={() => {}}
        onMoveContext={() => {}}
        onRemove={() => {}}
        onClear={() => {}}
      />,
    );
    const details = container.querySelector("details");
    if (!details) throw new Error("no played section");
    expect(screen.queryByRole("list", { name: "Played" })).toBeNull();
    details.open = true;
    fireEvent(details, new Event("toggle"));
    expect(screen.getByRole("list", { name: "Played" }).children).toHaveLength(
      queue.history.length,
    );
  });
});

describe("lyrics", () => {
  it("finds the line being sung", () => {
    expect(activeLine(demoLyrics, 0)).toBe(-1);
    expect(activeLine(demoLyrics, 12_000)).toBe(0);
    expect(activeLine(demoLyrics, 50_000)).toBe(5);
  });

  it("marks the current line and seeks on selection", async () => {
    const onSeek = vi.fn();
    render(<LyricsView lyrics={demoLyrics} positionMs={20_000} onSeek={onSeek} />);
    const current = screen.getByRole("button", { current: true });
    expect(current.textContent).toBe("Left a little light on in the hall");
    await userEvent.click(
      screen.getAllByRole("button", { name: "Nothing added, nothing lost" })[0] as HTMLElement,
    );
    expect(onSeek).toHaveBeenCalledWith(55_000);
  });

  it("explains how to add lyrics when there are none", () => {
    render(<LyricsView lyrics={null} positionMs={0} />);
    expect(screen.getByText(/\.lrc file/)).toBeTruthy();
  });
});

describe("Tabs", () => {
  it("moves between tabs with the arrow keys", async () => {
    function Harness() {
      const [v, setV] = useState<"a" | "b">("a");
      return (
        <Tabs
          label="Info"
          value={v}
          onChange={setV}
          tabs={[
            { id: "a", label: "Lyrics", content: "lyrics panel" },
            { id: "b", label: "Queue", content: "queue panel" },
          ]}
        />
      );
    }
    render(<Harness />);
    await userEvent.click(screen.getByRole("tab", { name: "Lyrics" }));
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Queue" }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getByRole("tabpanel").textContent).toBe("queue panel");
  });
});

describe("describeDelivery", () => {
  it("states original and transcoded streams plainly", () => {
    const [orig, trans] = demoSessions();
    expect(orig && describeDelivery(orig)).toBe("Original · FLAC 24-bit / 96 kHz · 2.9 Mbps");
    expect(trans && describeDelivery(trans)).toBe(
      "Transcoded · FLAC 24/192 → Opus 192 kbps · 192 kbps",
    );
  });
});

describe("Now Playing visualizer", () => {
  const track = { id: 1, title: "Opening", artist: "Field Unit", album: "Record", durationSec: 90 };
  const shared = {
    track,
    playing: true,
    position: 1,
    signalPath: demoBitPerfectPath,
    lyrics: null,
    details: demoDetails(track),
    queue: null,
    onSeek: () => {},
    onClose: () => {},
  };

  it("adds a Visualizer tab on desktop when the app has an engine", async () => {
    const user = userEvent.setup();
    function Host() {
      const [tab, setTab] = useState<NowPlayingTab>("queue");
      return <NowPlayingView {...shared} visualizer={null} tab={tab} onTabChange={setTab} />;
    }
    render(<Host />);
    await user.click(screen.getByRole("tab", { name: "Visualizer" }));
    expect(screen.getByText("Not available while casting")).toBeTruthy();
  });

  it("has no Visualizer tab without an engine, even if it was the last tab", () => {
    render(<NowPlayingView {...shared} tab="visualizer" onTabChange={() => {}} />);
    expect(screen.queryByRole("tab", { name: "Visualizer" })).toBeNull();
    expect(screen.getByRole("tab", { name: "Queue" }).getAttribute("aria-selected")).toBe("true");
  });

  it("shows the sleep timer slot on desktop and phone", () => {
    const slot = <button type="button">Sleep timer slot</button>;
    const { unmount } = render(
      <NowPlayingView {...shared} sleepTimer={slot} tab="queue" onTabChange={() => {}} />,
    );
    expect(screen.getByRole("button", { name: "Sleep timer slot" })).toBeTruthy();
    unmount();
    render(<MobileNowPlaying {...shared} sleepTimer={slot} onPlayPause={() => {}} />);
    expect(screen.getByRole("button", { name: "Sleep timer slot" })).toBeTruthy();
  });

  it("swaps the cover for the visualizer on phones, like lyrics", async () => {
    const user = userEvent.setup();
    const { container } = render(
      <MobileNowPlaying {...shared} visualizer={null} onPlayPause={() => {}} />,
    );
    const main = container.querySelector(".ta-np-mobile__main") as HTMLElement;
    const button = screen.getByRole("button", { name: "Visualizer" });
    await user.click(button);
    expect(button.getAttribute("aria-pressed")).toBe("true");
    expect(main.dataset.face).toBe("visualizer");
    expect(screen.getByText("Not available while casting")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Lyrics" }));
    expect(button.getAttribute("aria-pressed")).toBe("false");
    expect(main.dataset.face).toBe("lyrics");
    await user.click(screen.getByRole("button", { name: "Lyrics" }));
    expect(main.dataset.face).toBe("cover");
  });

  it("lights the background behind the phone cover outside the swipe strip when the glow is on", () => {
    localStorage.setItem("tonearm.materials", JSON.stringify({ glow: "subtle" }));
    initializeMaterials();
    const { container } = render(
      <MobileNowPlaying {...shared} visualizer={null} onPlayPause={() => {}} />,
    );
    const glow = container.querySelector(".ta-np-mobile__glow");
    expect(glow).not.toBeNull();
    expect(glow?.closest(".ta-track-strip")).toBeNull();
    expect(container.querySelector(".ta-track-strip .ta-artwork__glow")).toBeNull();
    localStorage.clear();
    initializeMaterials();
  });

  it("has no phone cover glow while the setting is off", () => {
    const { container } = render(
      <MobileNowPlaying {...shared} visualizer={null} onPlayPause={() => {}} />,
    );
    expect(container.querySelector(".ta-np-mobile__glow")).toBeNull();
  });

  it("has no Visualizer button on phones without an engine", () => {
    render(<MobileNowPlaying {...shared} onPlayPause={() => {}} />);
    expect(screen.queryByRole("button", { name: "Visualizer" })).toBeNull();
  });
});
