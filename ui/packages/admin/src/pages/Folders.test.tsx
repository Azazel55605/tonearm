import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Folders } from "./Folders";
import { Library } from "./Library";
import type { FolderListing, Track } from "../api";

const track = (id: number, title: string): Track => ({
  id,
  title,
  artist: { id: 1, name: "Lena Osk" },
  album: { id: 1, name: "Quiet Machinery" },
  trackNumber: id,
  discNumber: null,
  durationMs: 194_000,
  format: { codec: "FLAC", sampleRate: 96_000, bitDepth: 24, channels: 2, lossless: true },
  fileName: `0${id}.flac`,
  path: null,
});

const top: FolderListing = {
  folder: null,
  parents: [],
  folders: [{ rootId: 1, path: "", name: "music", trackCount: 3, artworkId: null }],
  tracks: [],
};
const root: FolderListing = {
  folder: { rootId: 1, path: "", name: "music", trackCount: 3, artworkId: null },
  parents: [],
  folders: [
    { rootId: 1, path: "Lena Osk", name: "Lena Osk", trackCount: 2, artworkId: 4 },
    { rootId: 1, path: "Singles", name: "Singles", trackCount: 1, artworkId: null },
  ],
  tracks: [],
};
const album: FolderListing = {
  folder: { rootId: 1, path: "Lena Osk", name: "Lena Osk", trackCount: 2, artworkId: 4 },
  parents: [{ rootId: 1, path: "", name: "music" }],
  folders: [],
  tracks: [track(1, "Before the Needle Drops"), track(2, "Copper Wire")],
};

/** Answers folder requests by their query string and records writes. */
function fakeServer() {
  const writes: string[] = [];
  const f = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), "http://localhost");
    const method = init?.method ?? "GET";
    if (method !== "GET") {
      writes.push(`${method} ${url.pathname} ${String(init?.body)}`);
      return new Response(JSON.stringify({ id: 9, rootId: 1, path: "/music/Singles" }), {
        status: 201,
      });
    }
    if (url.pathname.endsWith("/roots")) return Response.json([{ id: 1, path: "/music" }]);
    if (url.pathname.endsWith("/albums")) return Response.json({ items: [], total: 0 });
    const path = url.searchParams.get("path");
    const body = url.searchParams.get("root") === null ? top : path ? album : root;
    if (body === root && writes.length)
      return Response.json({ ...root, folders: root.folders.filter((f) => f.name !== "Singles") });
    return Response.json(body);
  });
  vi.stubGlobal("fetch", f);
  return writes;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("Folders", () => {
  it("walks into folders and back out with the breadcrumbs", async () => {
    fakeServer();
    render(<Folders rootPaths={new Map([[1, "/music"]])} />);
    fireEvent.click(await screen.findByRole("button", { name: /^music/ }));
    fireEvent.click(await screen.findByRole("button", { name: /^Lena Osk/ }));
    expect(await screen.findByText("Copper Wire")).toBeTruthy();
    expect(screen.getAllByText("2 tracks").length).toBeGreaterThan(0);
    expect(screen.getByRole("navigation", { name: "Folder path" }).textContent).toContain(
      "Lena Osk",
    );
    fireEvent.click(screen.getByRole("button", { name: "music" }));
    expect(await screen.findByRole("button", { name: /^Singles/ })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "All folders" }));
    expect(await screen.findByText("3 tracks")).toBeTruthy();
  });

  it("lets a parent win while a slower child request is in flight", async () => {
    fakeServer();
    render(<Folders rootPaths={new Map()} />);
    const path = screen.getByRole("navigation", { name: "Folder path" });
    fireEvent.click(await screen.findByRole("button", { name: /^music/ }));
    const child = await screen.findByRole("button", { name: /^Lena Osk/ });
    let finish: ((response: Response) => void) | undefined;
    vi.mocked(fetch).mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          finish = resolve;
        }),
    );
    fireEvent.click(child);
    expect(screen.getByRole("status").textContent).toContain("Loading folder");
    expect(path.querySelector("[aria-current]")?.textContent).toBe("Lena Osk");
    fireEvent.click(screen.getByRole("button", { name: "music" }));
    await screen.findByRole("button", { name: /^Singles/ });
    await act(async () => finish?.(Response.json(album)));
    expect(screen.queryByText("Copper Wire")).toBeNull();
    expect(path.querySelector("[aria-current]")?.textContent).toBe("music");
    expect(screen.getByRole("navigation", { name: "Folder path" })).toBe(path);
  });

  it("refreshes the listing in place after confirming an exclusion", async () => {
    const writes = fakeServer();
    render(<Library onScan={() => {}} />);
    fireEvent.click(screen.getByRole("tab", { name: "Folders" }));
    const path = screen.getByRole("navigation", { name: "Folder path" });
    fireEvent.click(await screen.findByRole("button", { name: /^music/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Exclude Singles" }));
    expect(screen.getByText("/music/Singles")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Exclude folder", hidden: true }));
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Exclude Singles" })).toBeNull(),
    );
    expect(screen.getByRole("button", { name: /^Lena Osk/ })).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "Folder path" })).toBe(path);
    expect(path.querySelector("[aria-current]")?.textContent).toBe("music");
    expect(writes).toEqual(['POST /api/v1/library/roots/1/excludes {"path":"Singles"}']);
  });
});
