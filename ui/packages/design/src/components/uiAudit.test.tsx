import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ErrorBoundary } from "./ErrorBoundary";
import { LyricsView } from "./Lyrics";
import { Tabs } from "./Tabs";
import { TrackRow } from "./Library";
import { QueueView } from "./Queue";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("ErrorBoundary", () => {
  it("keeps the rest of the page, and tries again when asked or when the page changes", () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    let broken = true;
    const Page = () => {
      if (broken) throw new Error("secret detail");
      return <p>Page</p>;
    };
    const tree = (key: string) => (
      <>
        <p>Player</p>
        <ErrorBoundary resetKey={key}>
          <Page />
        </ErrorBoundary>
      </>
    );
    const { rerender, container } = render(tree("a"));
    expect(screen.getByText("Player")).toBeTruthy();
    expect(container.textContent).not.toContain("secret detail");
    broken = false;
    fireEvent.click(screen.getByRole("button", { name: /Try again/ }));
    expect(screen.getByText("Page")).toBeTruthy();

    broken = true;
    rerender(tree("b"));
    expect(screen.queryByText("Page")).toBeNull();
    broken = false;
    rerender(tree("c"));
    expect(screen.getByText("Page")).toBeTruthy();
  });
});

describe("TrackRow", () => {
  const row = (index?: number) => (
    <ul>
      <TrackRow
        title="Lantern"
        artist="Ada"
        durationSec={200}
        artwork={<img alt="" />}
        {...(index !== undefined && { index })}
        onPlay={() => undefined}
      />
    </ul>
  );
  it("puts the cover in the number's place only when there is no number", () => {
    const { container, rerender } = render(row());
    expect(container.querySelector(".ta-track-row__cover img")).toBeTruthy();
    expect(container.querySelector(".ta-track-row__index")).toBeNull();
    rerender(row(4));
    expect(container.querySelector(".ta-track-row__index")?.textContent).toBe("4");
  });
});

describe("LyricsView", () => {
  it("tells nothing playing from a track without lyrics", () => {
    const { rerender } = render(<LyricsView lyrics={null} positionMs={0} idle />);
    expect(screen.getByText("Nothing playing")).toBeTruthy();
    rerender(<LyricsView lyrics={null} positionMs={0} />);
    expect(screen.queryByText("Nothing playing")).toBeNull();
  });
});

describe("Tabs", () => {
  it("marks the sides where more tabs are hidden", () => {
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe() {}
        disconnect() {}
      },
    );
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(100);
    vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockReturnValue(300);
    render(
      <Tabs
        label="Views"
        value="a"
        onChange={() => undefined}
        tabs={[
          { id: "a", label: "A", content: "a" },
          { id: "b", label: "B", content: "b" },
        ]}
      />,
    );
    const list = screen.getByRole("tablist");
    const sides = () => [list.hasAttribute("data-before"), list.hasAttribute("data-after")];
    expect(sides()).toEqual([false, true]);
    act(() => {
      list.scrollLeft = 200;
      fireEvent.scroll(list);
    });
    expect(sides()).toEqual([true, false]);
    vi.unstubAllGlobals();
  });
});

describe("QueueView", () => {
  const item = (id: string, title: string) => ({ id, title, artist: "Ada", durationSec: 60 });
  it("shows the playing track above what comes next", () => {
    render(
      <QueueView
        queue={{
          history: [],
          current: item("1", "Lantern"),
          upNext: [],
          context: { label: "", items: [item("2", "Harbour")] },
        }}
        onMoveUpNext={() => undefined}
        onMoveContext={() => undefined}
        onRemove={() => undefined}
        onClear={() => undefined}
      />,
    );
    expect(screen.getByRole("region", { name: "Current track" }).textContent).toContain("Lantern");
    expect(screen.getByRole("region", { name: "Up next" }).textContent).toContain("Harbour");
  });
});
