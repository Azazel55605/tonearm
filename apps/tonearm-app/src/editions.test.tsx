import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (p: string, scheme: string) => `${scheme}://localhost/${p}`,
}));

const { loadEditions } = await import("./editions");
const { OtherEditions } = await import("./OtherEditions");

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

const edition = (id: number) => ({
  id,
  title: `Album ${id}`,
  artist: "Lena Osk",
  year: 1990 + id,
  manual: false,
  artworkId: null,
  loudnessLufs: null,
  truePeakDb: null,
  tracks: [],
});

function serve(albumIds: number[], suggested: number[]) {
  invoke.mockImplementation(async (_cmd: string, args: { path: string; body?: unknown }) => {
    if (args.path.startsWith("library/editions?"))
      return {
        groups: [{ id: 1, name: "Editions", preferredAlbumId: albumIds[1], albumIds }],
        suggestions: [{ albumIds: [1, ...suggested], reason: "artistTitle" }],
      };
    if (args.path === "library/editions/compare")
      return { albums: (args.body as { albumIds: number[] }).albumIds.map(edition) };
    if (args.path === "albums/2") return { id: 2, title: "Album 2" };
    throw new Error(`No ${args.path}`);
  });
}

describe("Other editions", () => {
  it("compares large groups in batches that all include the open album", async () => {
    serve(
      Array.from({ length: 15 }, (_, i) => i + 1),
      [],
    );
    const { others } = await loadEditions(1);
    expect(others).toHaveLength(14);
    expect(others.every((e) => e.current.id === 1)).toBe(true);
    const sent = invoke.mock.calls.flatMap(([, a]) => (a.body ? [a.body.albumIds.length] : []));
    expect(sent).toEqual([12, 4]);
  });

  it("marks the preferred and the possible editions and opens one", async () => {
    serve([1, 2], [3]);
    const open = vi.fn();
    render(<OtherEditions albumId={1} mobile={false} onOpen={open} />);
    fireEvent.click(await screen.findByRole("button", { name: /^Open Album 2.*Preferred/ }));
    expect(screen.getByRole("button", { name: /^Open Album 3.*Possible edition/ })).toBeTruthy();
    await vi.waitFor(() => expect(open).toHaveBeenCalledWith({ id: 2, title: "Album 2" }));
    fireEvent.click(screen.getByRole("button", { name: /^Compare with Album 3/ }));
    expect(screen.getByRole("table", { hidden: true })).toBeTruthy();
  });

  it("stays hidden on servers without editions", async () => {
    invoke.mockRejectedValue(new Error("Not found"));
    const { container } = render(<OtherEditions albumId={1} mobile={false} onOpen={() => {}} />);
    await vi.waitFor(() => expect(invoke).toHaveBeenCalled());
    await Promise.resolve();
    expect(container.childElementCount).toBe(0);
  });
});
