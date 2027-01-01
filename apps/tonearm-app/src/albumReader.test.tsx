import { StrictMode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { AlbumMaterial, AlbumMaterials } from "./albumMaterials";

const { invoke, openPdf } = vi.hoisted(() => ({ invoke: vi.fn(), openPdf: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  convertFileSrc: (p: string, scheme: string) => `${scheme}://localhost/${p}`,
}));
vi.mock("./pdf", () => ({ openPdf }));

const { AlbumReader } = await import("./AlbumReader");
const { TvReader } = await import("./tv/TvReader");

const item = (id: string, patch: Partial<AlbumMaterial> = {}): AlbumMaterial => ({
  id,
  kind: "scan",
  label: `Scan ${id}`,
  mime: "image/jpeg",
  bytes: 10,
  source: "file",
  sourceUrl: null,
  ...patch,
});
const list = (
  items: AlbumMaterial[],
  archiveStatus: AlbumMaterials["archiveStatus"] = "local",
): AlbumMaterials => ({ albumId: 7, items, releaseId: null, archiveStatus });

const album = { id: 7, title: "Quiet", artist: "Lena", artworkId: 5 };
const LOCAL = "albums/7/materials";
const ONLINE = LOCAL + "?archive=true";
let lists: Record<string, () => Promise<AlbumMaterials>>;
let bytes: (id: string) => Promise<number[]>;
const revoke = vi.fn();

beforeEach(() => {
  let n = 0;
  vi.stubGlobal(
    "URL",
    Object.assign(URL, { createObjectURL: () => `blob:${++n}`, revokeObjectURL: revoke }),
  );
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
  bytes = async () => [1, 2, 3];
  invoke.mockImplementation((cmd: string, args: { path: string; id: string }) => {
    if (cmd === "album_material") return bytes(args.id);
    const answer = lists[args.path];
    return answer ? answer() : Promise.reject(new Error("Not found"));
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  invoke.mockReset();
  openPdf.mockReset();
  revoke.mockReset();
  delete window.__tonearmTVKey;
});

const next = () => fireEvent.click(screen.getByRole("button", { name: "Next page" }));

describe("Album reader", () => {
  it("shows the cover first, then replaces local pages with the full list", async () => {
    let finish: (l: AlbumMaterials) => void = () => {};
    lists = {
      [LOCAL]: async () => list([item("a")], "pending"),
      [ONLINE]: () => new Promise((r) => (finish = r)),
    };
    render(<AlbumReader album={album} onClose={() => {}} />);
    expect(screen.getByAltText("Front cover").getAttribute("src")).toBe("art://localhost/5/1024");
    await screen.findByText(/1 of 2/);
    next();
    await screen.findByAltText("Scan a");
    expect(screen.getByText(/From the album’s folder/)).toBeTruthy();
    // A new page lands before the open one, which stays open.
    await act(async () =>
      finish(list([item("b", { source: "coverArtArchive" }), item("a")], "available")),
    );
    expect(screen.getByText(/3 of 3/)).toBeTruthy();
    expect(screen.getByAltText("Scan a")).toBeTruthy();
    // Wherever focus is, such as nowhere after a button went away.
    fireEvent.keyDown(document.body, { key: "ArrowLeft" });
    await screen.findByAltText("Scan b");
    expect(screen.getByText(/Cover Art Archive/)).toBeTruthy();
  });

  it("keeps the cover when an older server has no materials, and can try again", async () => {
    lists = {};
    render(<AlbumReader album={album} onClose={() => {}} />);
    expect((await screen.findByRole("alert")).textContent).toContain("Not found");
    expect(screen.getByAltText("Front cover")).toBeTruthy();
    lists = { [LOCAL]: async () => list([item("a")]) };
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await screen.findByText(/1 of 2/);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("keeps cached pages and offers a retry when the archive didn't respond", async () => {
    lists = {
      [LOCAL]: async () => list([item("a")], "stale"),
      [ONLINE]: async () => list([item("a"), item("b")], "available"),
    };
    render(<AlbumReader album={album} onClose={() => {}} />);
    await screen.findByText(/didn’t respond/);
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await screen.findByText(/1 of 3/);
  });

  it("skips an unreadable page, after reading the list again once", async () => {
    lists = { [LOCAL]: vi.fn(async () => list([item("a"), item("b")])) };
    bytes = async (id) => {
      if (id === "a") throw new Error("The file changed.");
      return [1];
    };
    render(<AlbumReader album={album} onClose={() => {}} />);
    await screen.findByText(/1 of 3/);
    next();
    expect((await screen.findByRole("alert")).textContent).toContain("The file changed.");
    await waitFor(() => expect(lists[LOCAL]).toHaveBeenCalledTimes(2));
    fireEvent.click(screen.getByRole("button", { name: "Skip this page" }));
    await screen.findByAltText("Scan b");
    expect(lists[LOCAL]).toHaveBeenCalledTimes(2);
  });

  it("shows notes as plain text and releases pictures when they're turned", async () => {
    lists = {
      [LOCAL]: async () =>
        list([item("a"), item("n", { kind: "notes", label: "Notes", mime: "text/plain" })]),
    };
    bytes = async (id) => [...new TextEncoder().encode(id === "n" ? "<b>One</b>\nTwo" : "x")];
    const view = render(<AlbumReader album={album} onClose={() => {}} />);
    await screen.findByText(/1 of 3/);
    next();
    const url = (await screen.findByAltText("Scan a")).getAttribute("src");
    next();
    const notes = await waitFor(() => {
      const el = view.container.querySelector("pre");
      if (!el) throw new Error("no notes yet");
      return el;
    });
    expect(notes.textContent).toBe("<b>One</b>\nTwo");
    expect(notes.querySelector("b")).toBeNull();
    expect(revoke).toHaveBeenCalledWith(url);
  });

  it("turns through a PDF's pages like the others and closes it afterwards", async () => {
    const close = vi.fn();
    openPdf.mockResolvedValue({ pages: 2, draw: vi.fn(), close });
    lists = {
      [LOCAL]: async () =>
        list([item("p", { kind: "pdf", label: "Booklet", mime: "application/pdf" }), item("z")]),
    };
    render(
      <StrictMode>
        <AlbumReader album={album} onClose={() => {}} />
      </StrictMode>,
    );
    await screen.findByText(/1 of 3/);
    next();
    await screen.findByRole("img", { name: "Booklet, page 1 of 2" });
    next();
    await screen.findByRole("img", { name: "Booklet, page 2 of 2" });
    next();
    await screen.findByAltText("Scan z");
    expect(close).toHaveBeenCalledTimes(openPdf.mock.calls.length);
    fireEvent.click(screen.getByRole("button", { name: "Previous page" }));
    await screen.findByRole("img", { name: "Booklet, page 2 of 2" });
  });

  it("does not start a PDF worker for a file that arrives after the reader closed", async () => {
    let finish: (data: number[]) => void = () => {};
    const pending = new Promise<number[]>((resolve) => (finish = resolve));
    const read = vi.fn(() => pending);
    bytes = read;
    lists = { [LOCAL]: async () => list([item("p", { mime: "application/pdf" })]) };
    const view = render(<AlbumReader album={{ ...album, artworkId: null }} onClose={() => {}} />);
    await waitFor(() => expect(read).toHaveBeenCalledWith("p"));
    view.unmount();
    await act(async () => finish([1, 2, 3]));
    expect(openPdf).not.toHaveBeenCalled();
  });

  it("releases a page that arrives after the reader closed", async () => {
    const close = vi.fn();
    let opened: (b: unknown) => void = () => {};
    openPdf.mockReturnValue(new Promise((r) => (opened = r)));
    lists = { [LOCAL]: async () => list([item("p", { mime: "application/pdf" })]) };
    const view = render(<AlbumReader album={{ ...album, artworkId: null }} onClose={() => {}} />);
    await waitFor(() => expect(openPdf).toHaveBeenCalled());
    view.unmount();
    await act(async () => opened({ pages: 1, draw: vi.fn(), close }));
    expect(close).toHaveBeenCalledTimes(1);
  });
});

describe("TV reader", () => {
  it("asks the archive again with Down when it didn't respond", async () => {
    lists = {
      [LOCAL]: async () => list([], "unavailable"),
      [ONLINE]: async () => list([item("a")], "available"),
    };
    window.__tonearmTVKey = () => false;
    render(<TvReader album={album} onClose={() => {}} />);
    await screen.findByText(/looks for missing pages/);
    act(() => void window.__tonearmTVKey?.("ArrowDown"));
    await screen.findByText(/1 of 2/);
  });

  it("turns pages with the remote, pans while zoomed and gives the keys back", async () => {
    lists = { [LOCAL]: async () => list([item("a"), item("b")]) };
    const before = vi.fn(() => false);
    window.__tonearmTVKey = before;
    const view = render(<TvReader album={album} onClose={() => {}} />);
    const press = (key: "ArrowLeft" | "ArrowRight" | "Enter") =>
      act(() => void window.__tonearmTVKey?.(key));
    const dialog = within(screen.getByRole("dialog"));
    await dialog.findByText(/1 of 3/);
    const frame = dialog.getByRole("button");
    expect(document.activeElement).toBe(frame);
    const scrollBy = vi.fn();
    frame.scrollBy = scrollBy;
    press("ArrowRight");
    await dialog.findByAltText("Scan a");
    press("Enter");
    press("ArrowRight");
    expect(scrollBy).toHaveBeenCalled();
    expect(dialog.getByAltText("Scan a")).toBeTruthy();
    press("Enter");
    press("ArrowRight");
    await dialog.findByAltText("Scan b");
    press("ArrowLeft");
    await dialog.findByAltText("Scan a");
    expect(before).not.toHaveBeenCalled();
    view.unmount();
    expect(window.__tonearmTVKey).toBe(before);
  });
});
