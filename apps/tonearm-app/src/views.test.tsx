// @vitest-environment jsdom
import { useState } from "react";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), isTauri: () => false }));
const { ViewTitle, ViewTools, Views } = await import("./Views");

afterEach(cleanup);

function Page() {
  const [view, setView] = useState<"plays" | "stats">("plays");
  return (
    <Views
      title="History"
      value={view}
      onChange={setView}
      views={[
        { id: "plays", label: "Plays" },
        { id: "stats", label: "Stats" },
      ]}
    >
      {view === "plays" ? (
        <>
          <ViewTools>
            <button type="button">Clear history…</button>
          </ViewTools>
          <p>Your plays</p>
        </>
      ) : (
        <>
          <ViewTitle title="Stats" />
          <p>Your stats</p>
        </>
      )}
    </Views>
  );
}

describe("A page with views", () => {
  it("keeps one heading and the focused tab while the view and its buttons change", () => {
    render(<Page />);
    const plays = screen.getByRole("tab", { name: "Plays" });
    // Beside the heading, not inside the view.
    const clear = screen.getByRole("button", { name: "Clear history…" });
    expect(screen.getByRole("tabpanel").contains(clear)).toBe(false);
    plays.focus();
    fireEvent.keyDown(plays, { key: "ArrowRight" });
    expect(document.activeElement).toBe(screen.getByRole("tab", { name: "Stats" }));
    expect(screen.getByText("Your stats")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Clear history…" })).toBeNull();
    expect(screen.getAllByRole("heading").map((h) => h.textContent)).toEqual(["History"]);
  });

  it("shows a screen's own heading when it stands alone", () => {
    render(<ViewTitle title="Receivers" />);
    expect(screen.getByRole("heading", { name: "Receivers" })).toBeTruthy();
  });
});
