import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { demoLyrics, demoQueue, demoSessions } from "../demo";
import { activeLine, LyricsView } from "./Lyrics";
import { describeDelivery } from "./NowStreaming";
import { moveItem, ReorderableList } from "./Queue";
import { Tabs } from "./Tabs";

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
