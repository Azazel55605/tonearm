import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { calmColour } from "../art/palette";
import type { SignalPath } from "../types/signalPath";
import example from "../../../../../fixtures/signal-path.example.json";
import { deviceKind } from "./DeviceDrawing";
import { FavouriteButton } from "./Favourite";
import { AlbumCard, AlbumGrid } from "./Library";
import { CountUp, ListeningBars, ListeningHours } from "./ListeningCharts";
import { SeekBar } from "./Player";
import { SignalTrace } from "./SignalPath";
import { CoverOrRecord } from "./Turntable";

const reduceMotion = (on: boolean) =>
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: on && query.includes("reduced-motion"),
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe("the record at rest", () => {
  const cover = <img alt="Cover" src="x" />;
  const arm = (c: HTMLElement) => c.querySelector<HTMLElement>(".ta-turntable")?.dataset.arm;

  it("parks the arm while idle and lowers it once before the cover", () => {
    reduceMotion(false);
    vi.useFakeTimers();
    const { container, rerender } = render(<CoverOrRecord idle>{cover}</CoverOrRecord>);
    expect(arm(container)).toBe("parked");
    rerender(<CoverOrRecord>{cover}</CoverOrRecord>);
    expect(arm(container)).toBe("down");
    act(() => void vi.advanceTimersByTime(1000));
    expect(screen.getByAltText("Cover")).toBeTruthy();
    expect(arm(container)).toBeUndefined();
  });

  it("goes straight to the cover with reduced motion, and when music was already playing", () => {
    reduceMotion(true);
    const { rerender, unmount } = render(<CoverOrRecord idle>{cover}</CoverOrRecord>);
    rerender(<CoverOrRecord>{cover}</CoverOrRecord>);
    expect(screen.getByAltText("Cover")).toBeTruthy();
    unmount();
    reduceMotion(false);
    render(<CoverOrRecord>{cover}</CoverOrRecord>);
    expect(screen.getByAltText("Cover")).toBeTruthy();
  });
});

describe("the trace", () => {
  const path = example as unknown as SignalPath;
  const lit = (c: HTMLElement) => c.querySelectorAll("[data-sweep]").length;

  it("runs light along the path on a new track only", () => {
    const { container, rerender } = render(<SignalTrace path={path} run={1} />);
    expect(lit(container)).toBe(0);
    rerender(<SignalTrace path={{ ...path }} run={1} />);
    expect(lit(container)).toBe(0);
    rerender(<SignalTrace path={path} run={2} />);
    expect(lit(container)).toBe(5);
  });
});

describe("covers", () => {
  it("play from a button of their own", () => {
    const onPlay = vi.fn();
    const onOpen = vi.fn();
    render(<AlbumCard title="Low Tide" artist="Lena Osk" onOpen={onOpen} onPlay={onPlay} />);
    fireEvent.click(screen.getByRole("button", { name: "Play Low Tide" }));
    expect(onPlay).toHaveBeenCalledOnce();
    expect(onOpen).not.toHaveBeenCalled();
  });

  it("arrive one after the other the first time a page opens, and not again", () => {
    const grid = (
      <AlbumGrid label="Albums" arrive="test">
        <span />
      </AlbumGrid>
    );
    const first = render(grid);
    expect(screen.getByRole("list").hasAttribute("data-arriving")).toBe(true);
    first.unmount();
    render(grid);
    expect(screen.getByRole("list").hasAttribute("data-arriving")).toBe(false);
  });
});

it("pops the heart when it is added, not when it is already there or removed", () => {
  const heart = (on: boolean) => <FavouriteButton on={on} onToggle={() => {}} />;
  const { rerender } = render(heart(true));
  const button = screen.getByRole("button");
  expect(button.hasAttribute("data-pop")).toBe(false);
  fireEvent.click(button);
  rerender(heart(false));
  expect(button.hasAttribute("data-pop")).toBe(false);
  fireEvent.click(button);
  rerender(heart(true));
  expect(button.hasAttribute("data-pop")).toBe(true);
});

it("marks chapters on the seek bar, but not the start of the track", () => {
  const { container } = render(
    <SeekBar position={0} duration={200} onSeek={() => {}} chapters={[0, 50, 150, 400]} />,
  );
  const marks = [...container.querySelectorAll<HTMLElement>(".ta-seek__marks > span")];
  expect(marks.map((m) => m.style.insetInlineStart)).toEqual(["25%", "75%"]);
});

describe("listening charts", () => {
  const hour = 3_600_000;

  it("name the busiest day, read out the one pointed at, and list all for screen readers", () => {
    render(
      <ListeningBars
        title="Listening by day"
        bars={[
          { key: "a", name: "Friday 1 January", ms: hour },
          { key: "b", name: "Saturday 2 January", ms: 2 * hour },
        ]}
      />,
    );
    expect(screen.getByText(/^Most on Saturday 2 January/)).toBeTruthy();
    fireEvent.pointerMove(document.querySelector('[data-at="0"]') as Element);
    expect(screen.getByText(/^Friday 1 January: 1 h/)).toBeTruthy();
    expect(screen.getAllByRole("row")).toHaveLength(2);
  });

  it("show the week's hours in five steps", () => {
    const week = Array.from({ length: 7 }, () => Array<number>(24).fill(0));
    (week[1] as number[])[20] = hour;
    (week[2] as number[])[8] = 1;
    render(<ListeningHours title="Hours of the week" week={week} />);
    expect(screen.getByText(/^Most on Tuesday, 20:00 to 21:00/)).toBeTruthy();
    const level = (at: number) =>
      document.querySelector<HTMLElement>(`[data-at="${at}"]`)?.dataset.level;
    expect([level(0), level(44), level(56)]).toEqual(["0", "5", "1"]);
  });

  it("give screen readers the total at once while it counts up", () => {
    render(<CountUp value={400} format={(n) => `${n} plays`} />);
    expect(screen.getByText("400 plays")).toBeTruthy();
  });
});

it("guesses a device's picture from its name", () => {
  expect(deviceKind("Living room TV")).toBe("tv");
  expect(deviceKind("USB DAC hw:usb")).toBe("dac");
  expect(deviceKind("Bluetooth headphones")).toBe("headphones");
  expect(deviceKind("Kitchen")).toBe("speaker");
});

it("keeps a cover's light calm enough for text in either theme", () => {
  const luminance = (c: string) => {
    const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) => {
      const v = parseInt(c.slice(i, i + 2), 16) / 255;
      return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  for (const c of ["#ffffff", "#ffd400", "#00ffcc", "#000000", "#ff3b30"]) {
    expect(luminance(calmColour(c, "dark"))).toBeLessThan(0.145);
    expect(luminance(calmColour(c, "light"))).toBeGreaterThan(0.185);
  }
  expect(calmColour("#4a2a20", "dark")).toBe("#4a2a20");
});
