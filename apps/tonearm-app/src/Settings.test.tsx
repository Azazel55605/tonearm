import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Checkbox, Glass, SelectField } from "@tonearm/design";
import { findSettings, Settings, type SettingsCategory } from "./Settings";

afterEach(cleanup);
// jsdom has no layout.
Element.prototype.scrollIntoView = () => undefined;
const shown = (el: Element | null) => !!el && !el.closest("[hidden]");

const categories: SettingsCategory[] = [
  {
    id: "playback",
    label: "Playback",
    summary: "Crossfade and the queue",
    icon: null,
    keywords: "gapless",
    content: (
      <Glass as="section">
        <h2 className="ta-title">Playback</h2>
        <SelectField
          label="At the end of the queue"
          hint="When repeat is off."
          options={[{ value: "stop", label: "Stop" }]}
        />
      </Glass>
    ),
  },
  {
    id: "privacy",
    label: "Privacy",
    summary: "What this device records",
    icon: null,
    content: (
      <Glass as="section">
        <h2 className="ta-title">Listening history</h2>
        <Checkbox label="Pause history" hint="Stops recording plays on this device." />
      </Glass>
    ),
  },
];

describe("Settings", () => {
  it("shows the first category beside the list in wide windows", () => {
    render(<Settings categories={categories} onCategory={() => undefined} />);
    expect(screen.getByRole("button", { name: /Playback/ }).getAttribute("aria-current")).toBe(
      "page",
    );
    expect(shown(screen.getByLabelText("At the end of the queue"))).toBe(true);
    // The others aren't built until they're opened or searched.
    expect(screen.queryByLabelText(/Pause history/)).toBeNull();
  });

  it("keeps a category it has opened, so its cards keep what they loaded", () => {
    const { rerender } = render(<Settings categories={categories} onCategory={() => undefined} />);
    rerender(<Settings categories={categories} category="privacy" onCategory={() => undefined} />);
    expect(shown(screen.getByLabelText(/Pause history/))).toBe(true);
    expect(shown(screen.getByLabelText("At the end of the queue"))).toBe(false);
  });

  it("finds a setting by another name for it, when its own words find nothing", () => {
    render(<Settings categories={categories} onCategory={() => undefined} />);
    const search = screen.getByRole("searchbox", { name: "Search settings" });
    fireEvent.change(search, { target: { value: "nonsense" } });
    expect(screen.getByText(/No settings match/)).toBeTruthy();
    const root = document.createElement("div");
    root.innerHTML = `<div data-settings-category="a"><section><h2 class="ta-title">Look</h2>
      <div class="ta-field"><span class="ta-field__label">Theme</span></div>
      <div class="ta-field"><span class="ta-field__label">Storage limit</span></div>
      <div class="ta-field"><span class="ta-field__label">Night shift</span></div></section></div>`;
    const find = (query: string) =>
      findSettings(root, [{ id: "a", label: "A" }], query).map((m) => m.label);
    expect(find("dark")).toEqual(["Theme", "Night shift"]);
    expect(find("disk")).toEqual(["Storage limit"]);
    // Its own word wins over other names.
    expect(find("night")).toEqual(["Night shift"]);
    expect(find("dark disk")).toEqual([]);
  });

  it("finds settings in every category by label, hint, card or keyword", () => {
    render(<Settings categories={categories} onCategory={() => undefined} />);
    const search = screen.getByRole("searchbox", { name: "Search settings" });
    fireEvent.change(search, { target: { value: "record" } });
    const results = screen.getByRole("region", { name: "Search results" });
    expect(results.textContent).toContain("Pause history");
    expect(results.textContent).not.toContain("At the end of the queue");

    // Keywords find the category, not every setting in it.
    fireEvent.change(search, { target: { value: "gapless" } });
    expect(results.textContent).toContain("Playback");
    expect(results.textContent).not.toContain("At the end of the queue");

    fireEvent.change(search, { target: { value: "listening" } });
    expect(results.textContent).toContain("Pause history");
  });

  it("says when nothing matches", () => {
    render(<Settings categories={categories} onCategory={() => undefined} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "equaliser" } });
    screen.getByText(/No settings match/);
  });

  it("opens the category of a result and marks the setting", () => {
    const onCategory = vi.fn();
    render(<Settings categories={categories} onCategory={onCategory} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "pause" } });
    fireEvent.click(screen.getByRole("button", { name: /Pause history/ }));
    expect(onCategory).toHaveBeenCalledWith("privacy", "Pause history");
  });

  it("marks a setting it was sent to", () => {
    render(
      <Settings
        categories={categories}
        category="privacy"
        highlight="Pause history"
        onCategory={() => undefined}
      />,
    );
    expect(
      screen
        .getByLabelText(/Pause history/)
        .closest(".ta-check")
        ?.hasAttribute("data-found"),
    ).toBe(true);
  });

  it("lists categories first on phones and searches without opening them", () => {
    render(<Settings narrow categories={categories} onCategory={() => undefined} />);
    expect(screen.queryByLabelText("At the end of the queue")).toBeNull();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "queue" } });
    expect(screen.getByRole("region", { name: "Search results" }).textContent).toContain(
      "At the end of the queue",
    );
  });

  it("opens a category as its own screen on phones", () => {
    const onBack = vi.fn();
    render(
      <Settings
        narrow
        categories={categories}
        category="privacy"
        onCategory={() => undefined}
        onBack={onBack}
      />,
    );
    screen.getByRole("heading", { level: 1, name: "Privacy" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(onBack).toHaveBeenCalled();
  });
});
