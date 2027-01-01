import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { AlbumCard } from "./Library";
import { AlbumWindow } from "./AlbumWindow";

// Four columns of 180 px cards with a 20 px gap, in a pane 600 px high.
const ROW = 200;
let view = 600;
beforeEach(() => {
  view = 600;
  const real = window.getComputedStyle.bind(window);
  vi.spyOn(window, "getComputedStyle").mockImplementation((el) => {
    const style = real(el);
    if (el.classList.contains("ta-album-grid"))
      for (const [name, value] of Object.entries({
        gridTemplateColumns: "180px 180px 180px 180px",
        rowGap: "20px",
      }))
        Object.defineProperty(style, name, { value });
    return style;
  });
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(() => view);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
    this: HTMLElement,
  ) {
    const top = this.classList.contains("ta-album-grid") ? -pane().scrollTop : 0;
    return new DOMRect(0, top, 180, ROW - 20);
  });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const pane = () => screen.getByTestId("pane");
const show = (count: number) =>
  render(
    <div data-testid="pane" style={{ overflowY: "auto" }}>
      <AlbumWindow items={Array.from({ length: count }, (_, i) => i)} label="Albums">
        {(i, position) => (
          <AlbumCard key={i} title={`Album ${i}`} artist="Kito" position={position} />
        )}
      </AlbumWindow>
    </div>,
  );
const mounted = () =>
  screen.getAllByRole("listitem").map((e) => Number(e.getAttribute("aria-posinset")) - 1);
const scrollTo = (top: number) => {
  pane().scrollTop = top;
  fireEvent.scroll(pane());
};
/** Rows and the spaces between them, as the height of the whole grid. */
const height = () => {
  const list = screen.getByRole("list");
  const spaces = [...list.children].filter((e) => e.ariaHidden === "true" || !e.role);
  const rows = Math.ceil(mounted().length / 4);
  const space = spaces.reduce((sum, e) => sum + parseFloat((e as HTMLElement).style.height), 0);
  return rows * (ROW - 20) + space + (rows + spaces.length - 1) * 20;
};

describe("album window", () => {
  it("shows a short list whole", () => {
    show(60);
    expect(mounted()).toHaveLength(60);
  });

  it("mounts only the rows near the visible ones, at their own height", () => {
    show(4000);
    const whole = 1000 * ROW - 20;
    expect(mounted().length).toBeLessThan(60);
    expect(height()).toBe(whole);
    scrollTo(500 * ROW);
    // Rows 500 to 502 are visible; a screen on either side is ready too.
    for (let i = 497 * 4; i < 506 * 4; i++) expect(mounted()).toContain(i);
    expect(mounted().length).toBeLessThan(80);
    expect(height()).toBe(whole);
    scrollTo(997 * ROW);
    expect(mounted()).toContain(3999);
    expect(height()).toBe(whole);
  });

  it("keeps the focused card however far the list is scrolled", () => {
    show(4000);
    scrollTo(100 * ROW);
    const card = screen.getByRole("button", { name: "Album 404" });
    card.focus();
    scrollTo(800 * ROW);
    expect(document.activeElement).toBe(card);
    expect(card.isConnected).toBe(true);
  });

  it("stays as it was while hidden under an open album", () => {
    show(4000);
    scrollTo(500 * ROW);
    const before = mounted();
    view = 0;
    scrollTo(0);
    expect(mounted()).toEqual(before);
  });
});
