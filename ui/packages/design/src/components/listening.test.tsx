import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { FavouriteButton } from "./Favourite";
import { TrackRow, TrackList } from "./Library";
import { RankedList } from "./RankedList";
import { ShortcutTile } from "./ShortcutTile";
import { SmartRuleEditor } from "./SmartRuleEditor";
import { emptyRules, type SmartRules } from "../listening/rules";

afterEach(cleanup);

describe("favourites", () => {
  it("say what pressing does and show the state", () => {
    const toggle = vi.fn();
    const { rerender } = render(<FavouriteButton on={false} onToggle={toggle} />);
    fireEvent.click(screen.getByRole("button", { name: "Add to favourites" }));
    expect(toggle).toHaveBeenCalled();
    rerender(<FavouriteButton on onToggle={toggle} />);
    expect(
      screen.getByRole("button", { name: "Remove from favourites" }).getAttribute("aria-pressed"),
    ).toBe("true");
  });

  it("explain why they're disabled", () => {
    render(<FavouriteButton on={false} onToggle={() => {}} disabled hint="Needs the server" />);
    const b = screen.getByRole("button", { name: "Add to favourites" });
    expect(b).toHaveProperty("disabled", true);
    expect(b.getAttribute("title")).toBe("Needs the server");
  });

  it("sit in track rows", () => {
    const toggle = vi.fn();
    render(
      <TrackList label="Tracks">
        <TrackRow title="Blue" durationSec={60} favourite={{ on: true, onToggle: toggle }} />
      </TrackList>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Remove from favourites" }));
    expect(toggle).toHaveBeenCalled();
  });
});

describe("You tab parts", () => {
  it("shortcut tiles open their page", () => {
    const open = vi.fn();
    render(<ShortcutTile icon={null} title="History" meta="2 h ago" onOpen={open} />);
    fireEvent.click(screen.getByRole("button", { name: /History/ }));
    expect(open).toHaveBeenCalled();
  });

  it("ranked lists show rank and count", () => {
    render(
      <RankedList
        label="Top tracks"
        items={[
          { key: "a", title: "Blue", subtitle: "Miles", count: "12 plays" },
          { key: "b", title: "Loud", count: "3 plays" },
        ]}
      />,
    );
    const items = screen.getAllByRole("listitem");
    expect(items[0]?.textContent).toContain("1");
    expect(items[0]?.textContent).toContain("12 plays");
    expect(items[1]?.textContent).toContain("Loud");
  });
});

function Editor({ onRules }: { onRules?: (r: SmartRules) => void }) {
  const [rules, setRules] = useState(emptyRules());
  const [name, setName] = useState("");
  return (
    <SmartRuleEditor
      name={name}
      onName={setName}
      rules={rules}
      onRules={(r) => {
        setRules(r);
        onRules?.(r);
      }}
      codecs={["flac", "mp3"]}
      sampleRates={[44_100, 96_000]}
      count={{ trackCount: 214, durationMs: 54_120_000 }}
    />
  );
}

describe("smart playlist editor", () => {
  it("edits rules and shows problems and the live count", () => {
    const seen = vi.fn();
    render(<Editor onRules={seen} />);
    expect(screen.getByText("214 tracks · 15 h 2 min")).toBeTruthy();
    expect(screen.getByText("Enter some text to match.")).toBeTruthy();
    fireEvent.change(screen.getByRole("textbox", { name: "Value for rule 1" }), {
      target: { value: "jazz" },
    });
    expect(screen.queryByText("Enter some text to match.")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Add rule" }));
    expect(screen.getByRole("button", { name: "Remove rule 2" })).toBeTruthy();
    fireEvent.click(screen.getByRole("radio", { name: "any" }));
    expect(seen.mock.lastCall?.[0].match).toBe("any");
    fireEvent.change(screen.getByRole("spinbutton", { name: "Limit" }), {
      target: { value: "50" },
    });
    expect(seen.mock.lastCall?.[0].limit).toBe(50);
    fireEvent.change(screen.getByRole("spinbutton", { name: "Limit" }), { target: { value: "" } });
    expect(seen.mock.lastCall?.[0].limit).toBeNull();
  });
});
