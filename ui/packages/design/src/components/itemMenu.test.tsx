import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { AlbumCard, TrackRow } from "./Library";
import { ItemMenu, LONG_PRESS_MS, type MenuAction } from "./ItemMenu";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

function actions(): MenuAction[][] {
  return [
    [
      { label: "Play", onSelect: vi.fn() },
      { label: "Shuffle", onSelect: vi.fn() },
    ],
    [{ label: "Download", onSelect: vi.fn(), disabled: true, hint: "Coming later" }],
    [{ label: "Info", onSelect: vi.fn() }],
  ];
}

describe("item menu", () => {
  it("runs an action and closes", () => {
    const groups = actions();
    const onClose = vi.fn();
    render(
      <ItemMenu
        open
        onClose={onClose}
        title="Slow Signal"
        groups={groups}
        at={{ x: 10, y: 10, touch: false }}
      />,
    );
    fireEvent.click(screen.getByRole("menuitem", { name: "Shuffle", hidden: true }));
    expect(groups[0]?.[1]?.onSelect).toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
    expect(screen.getAllByRole("separator", { hidden: true })).toHaveLength(2);
  });

  it("moves between enabled items with the arrow keys", () => {
    render(
      <ItemMenu
        open
        onClose={() => {}}
        title="Slow Signal"
        groups={actions()}
        at={{ x: 10, y: 10, touch: false }}
      />,
    );
    // jsdom has no showModal, so open the dialog by hand to let items take focus.
    document.querySelector("dialog")?.setAttribute("open", "");
    screen.getByRole("menuitem", { name: "Play" }).focus();
    const list = screen.getByRole("menu", { hidden: true });
    fireEvent.keyDown(list, { key: "ArrowDown" });
    expect(document.activeElement?.textContent).toBe("Shuffle");
    // Download is disabled, so it's skipped.
    fireEvent.keyDown(list, { key: "ArrowDown" });
    expect(document.activeElement?.textContent).toBe("Info");
    fireEvent.keyDown(list, { key: "Home" });
    expect(document.activeElement?.textContent).toBe("Play");
  });

  describe("in the top layer", () => {
    const proto = HTMLElement.prototype as Partial<HTMLElement>;
    const modal = HTMLDialogElement.prototype.showModal;
    afterEach(() => {
      cleanup();
      delete proto.showPopover;
      delete proto.hidePopover;
      HTMLDialogElement.prototype.showModal = modal;
    });
    // jsdom has neither; `open` stands in for showing, so items can take focus.
    const support = () => {
      proto.showPopover = vi.fn(function (this: HTMLElement) {
        this.setAttribute("open", "");
      });
      proto.hidePopover = vi.fn(function (this: HTMLElement) {
        this.removeAttribute("open");
      });
      return (HTMLDialogElement.prototype.showModal = vi.fn());
    };
    const menu = (open: boolean, onClose = () => {}) => (
      <>
        <button type="button">Album</button>
        <ItemMenu
          open={open}
          onClose={onClose}
          title="Slow Signal"
          groups={actions()}
          at={{ x: 10, y: 10, touch: false }}
        />
      </>
    );

    it("never makes the page inert, and gives the focus back", () => {
      const showModal = support();
      const { rerender } = render(menu(false));
      const album = screen.getByRole("button", { name: "Album" });
      album.focus();
      rerender(menu(true));
      expect(proto.showPopover).toHaveBeenCalledOnce();
      expect(showModal).not.toHaveBeenCalled();
      expect(document.activeElement?.textContent).toBe("Play");
      rerender(menu(false));
      expect(proto.hidePopover).toHaveBeenCalledOnce();
      expect(document.activeElement).toBe(album);
    });

    it("keeps Tab inside and closes on Escape or a click outside", () => {
      support();
      const onClose = vi.fn();
      render(menu(true, onClose));
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Tab", shiftKey: true });
      expect(document.activeElement?.textContent).toBe("Info");
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Tab" });
      expect(document.activeElement?.textContent).toBe("Play");
      expect(onClose).not.toHaveBeenCalled();
      fireEvent.keyDown(document.body, { key: "Escape" });
      expect(onClose).toHaveBeenCalledTimes(1);
      fireEvent.click(screen.getByRole("dialog", { name: "Slow Signal" }));
      expect(onClose).toHaveBeenCalledTimes(2);
    });

    it("is modal over another open dialog, which would otherwise block it", () => {
      const showModal = support();
      render(
        <>
          <dialog open />
          {menu(true)}
        </>,
      );
      expect(showModal).toHaveBeenCalledOnce();
      expect(proto.showPopover).not.toHaveBeenCalled();
    });
  });

  it("opens as a sheet with the item's subtitle on touch", () => {
    render(
      <ItemMenu
        open
        onClose={() => {}}
        title="Slow Signal"
        subtitle="Kito & Rhee"
        seed="Kito & Rhee — Slow Signal"
        groups={actions()}
        at={{ x: 10, y: 10, touch: true }}
      />,
    );
    expect(document.querySelector(".ta-item-sheet")).toBeTruthy();
    expect(screen.getByText("Kito & Rhee")).toBeTruthy();
  });
});

describe("menu trigger", () => {
  it("opens on right-click", () => {
    const onMenu = vi.fn();
    render(<AlbumCard title="Slow Signal" artist="Kito & Rhee" onMenu={onMenu} />);
    const hit = screen.getByRole("button", { name: "Slow Signal" });
    fireEvent.contextMenu(hit, { clientX: 40, clientY: 50 });
    expect(onMenu).toHaveBeenCalledWith({ x: 40, y: 50, touch: false });
  });

  it("opens on long-press without also opening the item", () => {
    vi.useFakeTimers();
    const onMenu = vi.fn();
    const onOpen = vi.fn();
    render(<AlbumCard title="Slow Signal" artist="Kito & Rhee" onOpen={onOpen} onMenu={onMenu} />);
    const hit = screen.getByRole("button", { name: "Slow Signal" });
    fireEvent.pointerDown(hit, { pointerType: "touch", isPrimary: true, clientX: 5, clientY: 5 });
    act(() => vi.advanceTimersByTime(LONG_PRESS_MS));
    expect(onMenu).toHaveBeenCalledWith({ x: 5, y: 5, touch: true });
    fireEvent.pointerUp(hit);
    fireEvent.click(hit);
    expect(onOpen).not.toHaveBeenCalled();
    // The next tap opens it as usual.
    fireEvent.pointerDown(hit, { pointerType: "touch", isPrimary: true });
    fireEvent.pointerUp(hit);
    fireEvent.click(hit);
    expect(onOpen).toHaveBeenCalled();
  });

  it("doesn't open when the finger moves, so scrolling is safe", () => {
    vi.useFakeTimers();
    const onMenu = vi.fn();
    render(<AlbumCard title="Slow Signal" artist="Kito & Rhee" onMenu={onMenu} />);
    const hit = screen.getByRole("button", { name: "Slow Signal" });
    fireEvent.pointerDown(hit, { pointerType: "touch", isPrimary: true, clientX: 5, clientY: 5 });
    fireEvent.pointerMove(hit, { pointerType: "touch", clientX: 5, clientY: 40 });
    act(() => vi.advanceTimersByTime(LONG_PRESS_MS * 2));
    expect(onMenu).not.toHaveBeenCalled();
  });

  it("opens with the Menu key", () => {
    const onMenu = vi.fn();
    render(<AlbumCard title="Slow Signal" artist="Kito & Rhee" onMenu={onMenu} />);
    fireEvent.keyDown(screen.getByRole("button", { name: "Slow Signal" }), {
      key: "ContextMenu",
    });
    expect(onMenu).toHaveBeenCalled();
  });
});

describe("track row", () => {
  it("keeps the downloaded mark, format and duration in one cell", () => {
    const { container } = render(
      <ul>
        <TrackRow index={1} title="Song" durationSec={200} format="24/96" downloaded />
      </ul>,
    );
    const hit = container.querySelector(".ta-track-row__hit");
    const meta = container.querySelector(".ta-track-row__meta");
    // The hit area's grid has three columns: index, text and this cell.
    expect(hit?.children).toHaveLength(3);
    expect(meta?.textContent).toBe("Downloaded24/963:20");
  });
});
