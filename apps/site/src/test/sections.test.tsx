import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { useDemoPlayer } from "@tonearm/design/demo";
import { Opening } from "../sections/Opening";

function WithPlayer({ section: Section }: { section: typeof Opening }) {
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
