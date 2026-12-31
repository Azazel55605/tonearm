import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Chip, ChipRow, LoopButtons, SeekBar, SmartRuleEditor, type SmartRules } from "../index";

afterEach(cleanup);

const loop = (markers: { a: number; b: number | null } | null) => ({
  markers,
  onSetA: vi.fn(),
  onSetB: vi.fn(),
  onClear: vi.fn(),
});

describe("loop a passage", () => {
  it("needs A first and offers Clear as soon as it's set", () => {
    const none = loop(null);
    const { rerender } = render(<LoopButtons loop={none} position={10} />);
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Set B" }).disabled).toBe(true);
    expect(screen.queryByRole("button", { name: "Clear loop" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Set A" }));
    expect(none.onSetA).toHaveBeenCalled();

    const waiting = loop({ a: 10, b: null });
    rerender(<LoopButtons loop={waiting} position={10.05} />);
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Set B" }).disabled).toBe(true);
    rerender(<LoopButtons loop={waiting} position={20} />);
    fireEvent.click(screen.getByRole("button", { name: "Set B" }));
    fireEvent.click(screen.getByRole("button", { name: "Clear loop" }));
    expect(waiting.onSetB).toHaveBeenCalled();
    expect(waiting.onClear).toHaveBeenCalled();
    expect(screen.getByRole("status").textContent).toContain("Set B where it ends");
  });

  it("marks A and B on the seek bar", () => {
    const { container, rerender } = render(
      <SeekBar position={0} duration={100} onSeek={vi.fn()} loop={{ a: 25, b: null }} />,
    );
    const flags = () => [...container.querySelectorAll(".ta-loop-range__flag")];
    expect(flags().map((f) => f.textContent)).toEqual(["A"]);
    rerender(<SeekBar position={0} duration={100} onSeek={vi.fn()} loop={{ a: 25, b: 75 }} />);
    expect(flags().map((f) => f.textContent)).toEqual(["A", "B"]);
    const range = container.querySelector<HTMLElement>(".ta-loop-range");
    expect(range?.style.getPropertyValue("--loop-a")).toBe("25%");
    expect(range?.style.getPropertyValue("--loop-b")).toBe("75%");
  });
});

describe("chips", () => {
  it("name what their remove button takes away", () => {
    const remove = vi.fn();
    render(
      <ChipRow label="Tags">
        <Chip onRemove={remove} removeLabel="Remove tag Late night">
          Late night
        </Chip>
      </ChipRow>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Remove tag Late night" }));
    expect(remove).toHaveBeenCalled();
  });
});

describe("tag rules", () => {
  it("choose a tag by name and keep its ID as text", () => {
    const seen = vi.fn();
    const id = "7".repeat(32);
    const rules = { match: "all", rules: [{ field: "tag", op: "is", value: "" }] };
    render(
      <SmartRuleEditor
        name="x"
        onName={vi.fn()}
        rules={rules as unknown as SmartRules}
        onRules={seen}
        codecs={[]}
        sampleRates={[]}
        tags={[{ id, name: "Late night" }]}
        count={null}
      />,
    );
    const select = screen.getByRole("combobox", { name: "Value for rule 1" });
    expect(select.textContent).toBe("Choose a tag");
    fireEvent.click(select);
    fireEvent.click(screen.getByRole("option", { name: "Late night" }));
    expect(seen.mock.lastCall?.[0].rules[0].value).toBe(id);
  });
});
