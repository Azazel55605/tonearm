import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { useDemoPlayer } from "@tonearm/design/demo";
import { Opening } from "../sections/Opening";
import { BitPerfect } from "../sections/BitPerfect";
import { Apps } from "../sections/Apps";
import type { DemoPlayer } from "../Site";

function WithPlayer({
  section: Section,
}: {
  section: (props: { player: DemoPlayer }) => React.ReactNode;
}) {
  return <Section player={useDemoPlayer()} />;
}

describe("Opening", () => {
  it("says what Tonearm is and offers one primary action", () => {
    const { container } = render(<WithPlayer section={Opening} />);
    expect(screen.getByRole("heading", { level: 1, name: "Tonearm" })).toBeTruthy();
    expect(screen.getByText(/bit-perfect music player for your own library/i)).toBeTruthy();
    expect(screen.getByRole("link", { name: "Get Tonearm" }).getAttribute("href")).toBe("#get-it");
    expect(container.querySelectorAll('a[data-variant="primary"]')).toHaveLength(1);
    expect(screen.getAllByRole("button", { name: /pause|play/i }).length).toBeGreaterThan(0);
  });
});

describe("BitPerfect", () => {
  it("shows an untouched path beside one that changes the audio", () => {
    const { container } = render(<BitPerfect />);
    expect(
      screen.getByRole("heading", { level: 2, name: "Bit-perfect, and it shows" }),
    ).toBeTruthy();
    expect(container.querySelectorAll(".ta-signal-panel")).toHaveLength(2);
    expect(screen.getByText("Untouched")).toBeTruthy();
    expect(screen.getByText("Changed on the way")).toBeTruthy();
  });
});

describe("Apps", () => {
  it("shows the desktop and phone apps with the same library", () => {
    render(<WithPlayer section={Apps} />);
    expect(
      screen.getByRole("heading", { level: 2, name: "Your library, everywhere" }),
    ).toBeTruthy();
    expect(screen.getByRole("figure", { name: "The desktop app" })).toBeTruthy();
    expect(screen.getByRole("figure", { name: "The phone app" })).toBeTruthy();
    expect(screen.getAllByText("Quiet Machinery").length).toBeGreaterThanOrEqual(2);
  });
});
